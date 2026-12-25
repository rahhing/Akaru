use std::{
    pin::pin,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use akaru_link::{
    EndpointId, Link, LinkError, OfferedModel, OfferedVoice, PairedDevice, Pronunciation, Refusal,
    SpeechOrder, SpokenPart, SpokenWord, VoiceOffer,
};
use akaru_tts::{
    Correction, Fit, InstallState, ModelFamily, ModelId, ModelSpec, ModelStore, SPEECH_RATE,
    SpeechChunk, SpeechRequest, TtsError, Voice, WordTiming, catalog,
};
use futures_util::future::join_all;
use tokio::{
    sync::{mpsc, watch},
    time::{sleep, sleep_until, timeout},
};

use super::{
    CancelOnDrop, ReadAloud, TtsAdvanced, TtsModelView, TtsServiceError, TtsSettings, engine,
    haste::Haste, store,
};
use crate::{App, link::LinkAppError};

const LET_GO_AFTER: Duration = Duration::from_secs(5 * 60);
const OWN_MODEL_STAYS: Duration = Duration::from_secs(60);
const LISTENS_FOR: Duration = Duration::from_secs(120);
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(60);
const PATIENCE: Duration = Duration::from_secs(20);
const TIME_TO_OFFER: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TtsHost {
    pub id: EndpointId,
    pub name: String,
}

pub(super) struct Trouble {
    host: EndpointId,
    since: Instant,
    reason: String,
}

pub(super) struct OwnTurn<'a>(&'a watch::Sender<usize>);

impl Drop for OwnTurn<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|own| *own -= 1);
    }
}

fn installed(store: &ModelStore) -> impl Iterator<Item = &'static ModelSpec> {
    catalog()
        .iter()
        .filter(|spec| spec.family != ModelFamily::Device)
        .filter(|spec| store.state(spec) == InstallState::Installed)
}

fn model_named(slug: &str) -> Option<&'static ModelSpec> {
    catalog()
        .iter()
        .filter(|spec| spec.family != ModelFamily::Device)
        .find(|spec| spec.id.slug() == slug)
}

pub(crate) fn offer() -> Result<Vec<OfferedModel>, Refusal> {
    let store = store().map_err(|_| Refusal::Speech)?;

    Ok(installed(&store)
        .map(|spec| OfferedModel {
            id: spec.id.slug().to_owned(),
            voices: spec
                .voices
                .iter()
                .map(|voice| OfferedVoice {
                    id: voice.id.to_owned(),
                    name: voice.name.to_owned(),
                    language: voice.language.to_owned(),
                    accent: voice.accent.to_owned(),
                    gender: voice.gender.to_owned(),
                })
                .collect(),
        })
        .collect())
}

fn part(chunk: &SpeechChunk, sent: &mut usize) -> SpokenPart {
    let sound = chunk.samples.get(*sent..).unwrap_or_default();

    *sent = chunk.samples.len().max(*sent);

    SpokenPart {
        rate: chunk.sample_rate,
        sound: sound
            .iter()
            .map(|sample| (sample * 32768.0).round() as i16)
            .collect(),
        words: chunk
            .words
            .iter()
            .map(|word| SpokenWord {
                start: word.text.start as u32,
                end: word.text.end as u32,
                from_ms: word.start.as_millis() as u32,
                to_ms: word.end.as_millis() as u32,
            })
            .collect(),
    }
}

fn take(heard: &mut SpeechChunk, part: SpokenPart) {
    heard.sample_rate = part.rate;
    heard.samples.extend(
        part.sound
            .into_iter()
            .map(|sample| f32::from(sample) / 32768.0),
    );

    if !part.words.is_empty() {
        heard.words = part
            .words
            .into_iter()
            .map(|word| WordTiming {
                text: word.start as usize..word.end as usize,
                start: Duration::from_millis(word.from_ms.into()),
                end: Duration::from_millis(word.to_ms.into()),
            })
            .collect();
    }
}

fn length(chunk: &SpeechChunk) -> Duration {
    Duration::from_secs_f64(chunk.samples.len() as f64 / f64::from(SPEECH_RATE))
}

fn keep_whole_words(heard: &mut SpeechChunk, text: &str) -> usize {
    let end = length(heard);

    heard
        .words
        .retain(|word| word.end <= end && text.get(word.text.clone()).is_some());
    heard.words.last().map_or(0, |word| word.text.end)
}

fn joined(heard: &SpeechChunk, broken_off: usize, rest: &SpeechChunk) -> SpeechChunk {
    let end = length(heard);
    let words = rest.words.iter().map(|word| WordTiming {
        text: word.text.start + broken_off..word.text.end + broken_off,
        start: word.start + end,
        end: word.end + end,
    });

    SpeechChunk {
        samples: [heard.samples.as_slice(), rest.samples.as_slice()].concat(),
        sample_rate: rest.sample_rate,
        words: heard.words.iter().cloned().chain(words).collect(),
    }
}

impl ReadAloud {
    pub(super) fn takes_the_first_turn(&self, model: ModelId) -> OwnTurn<'_> {
        *self.own_model.lock() = Some((model, Instant::now()));
        self.own.send_modify(|own| *own += 1);

        OwnTurn(&self.own)
    }

    fn reads_with_another(&self, model: ModelId) -> bool {
        self.own_model
            .lock()
            .is_some_and(|(own, at)| own != model && at.elapsed() < OWN_MODEL_STAYS)
    }

    fn let_go_when_idle(self: &Arc<Self>) {
        if self.is_watched.swap(true, Ordering::AcqRel) {
            return;
        }

        let tts = Arc::clone(self);

        tokio::spawn(async move {
            loop {
                let idle = tts
                    .used
                    .lock()
                    .map_or(LET_GO_AFTER, |at: Instant| at.elapsed());

                if idle >= LET_GO_AFTER {
                    break;
                }

                sleep(LET_GO_AFTER - idle).await;
            }

            tts.is_watched.store(false, Ordering::Release);

            let _is_free = tokio::task::spawn_blocking(move || *tts.engine.lock() = None).await;
        });
    }

    pub(crate) async fn speak_for_a_device(
        self: Arc<Self>,
        advanced: TtsAdvanced,
        order: SpeechOrder,
        parts: mpsc::UnboundedSender<SpokenPart>,
    ) -> Result<(), Refusal> {
        let spec = model_named(&order.model)
            .filter(|spec| spec.voice(&order.voice).is_some())
            .ok_or(Refusal::VoiceUnavailable)?;

        if self.reads_with_another(spec.id) {
            return Err(Refusal::Busy);
        }

        let guard = CancelOnDrop::default();
        let cancelled = guard.0.clone();
        let is_only_a_knock = order.text.is_empty();
        let request = SpeechRequest {
            speed: order.speed,
            corrections: order
                .pronunciations
                .into_iter()
                .map(|entry| Correction {
                    written: entry.written,
                    spoken: entry.spoken,
                })
                .collect(),
            early: order.early,
            unhurried: order.unhurried,
            ..SpeechRequest::new(order.text, order.voice)
        };

        let _ = self.own.subscribe().wait_for(|own| *own == 0).await;

        *self.used.lock() = Some(Instant::now());
        *self.asked.lock() = Some(Instant::now());
        self.let_go_when_idle();

        self.with_engine(spec.id, &advanced, move |slot, wanted, load| {
            if cancelled.load(Ordering::Relaxed) {
                return Err(TtsError::Cancelled.into());
            }

            if is_only_a_knock {
                return engine::ready(slot, wanted, load).map(|_| ());
            }

            let mut sent = 0;

            let mut send = |chunk: &SpeechChunk| {
                let _ = parts.send(part(chunk, &mut sent));
            };

            let spoken = engine::synthesize(
                slot,
                engine::Wanted {
                    haste: Haste::of(request.unhurried),
                    ..wanted
                },
                |synth| synth.synthesize_with_progress(&request, &cancelled, &mut send),
                load,
            )?;

            send(&spoken);

            Ok(())
        })
        .await
        .map_err(|error| match error {
            TtsServiceError::Speech(TtsError::NotInstalled(_) | TtsError::UnknownVoice { .. }) => {
                Refusal::VoiceUnavailable
            }

            _ => Refusal::Speech,
        })
    }
}

impl TtsModelView {
    pub fn of_host(host: TtsHost, spec: &'static ModelSpec, voices: Vec<Voice>) -> Self {
        Self {
            spec,
            state: InstallState::Installed,
            fit: Fit::Comfortable,
            checks: Vec::new(),
            familiar: voices.len(),
            voices,
            trouble: None,
            more_voices: "",
            host: Some(host),
        }
    }
}

fn views(device: &PairedDevice, offer: VoiceOffer) -> impl Iterator<Item = TtsModelView> {
    let host = TtsHost {
        id: device.id(),
        name: device.name.clone(),
    };

    offer.models.into_iter().filter_map(move |model| {
        let voices = model
            .voices
            .into_iter()
            .map(|voice| Voice {
                id: voice.id,
                name: voice.name,
                language: voice.language,
                accent: voice.accent,
                gender: voice.gender,
                tag: String::new(),
            })
            .collect::<Vec<_>>();

        (!voices.is_empty())
            .then(|| model_named(&model.id))
            .flatten()
            .map(|spec| TtsModelView::of_host(host.clone(), spec, voices))
    })
}

impl App {
    pub(super) fn chosen_host(&self) -> Option<TtsModelView> {
        let settings = self.tts_settings().ok()?;
        let host = settings.host?;
        let spec = akaru_tts::model(settings.model?);
        let device = self
            .paired_devices()
            .ok()?
            .into_iter()
            .find(|device| device.id() == host)?;

        let known = TtsHost {
            id: host,
            name: device.name,
        };

        Some(TtsModelView::of_host(
            known,
            spec,
            spec.voices.iter().map(Voice::from).collect(),
        ))
    }

    pub async fn tts_hosts(&self) -> Vec<TtsModelView> {
        let chosen = self.chosen_host();
        let link = self.link_to_a_host().await.ok();
        let devices = link.iter().flat_map(|link| link.devices());

        let offers = join_all(devices.map(async |device: PairedDevice| {
            let peer = link.as_ref()?.peer(device.id()).ok()?;
            let offer = timeout(TIME_TO_OFFER, peer.voices()).await.ok()?.ok()?;

            Some(views(&device, offer).collect::<Vec<_>>())
        }))
        .await;

        let mut hosts = offers.into_iter().flatten().flatten().collect::<Vec<_>>();

        if let Some(chosen) = chosen {
            let is_chosen =
                |view: &TtsModelView| view.host == chosen.host && view.spec.id == chosen.spec.id;

            if !hosts.iter().any(is_chosen) {
                hosts.push(chosen.clone());
            }

            hosts.sort_by_key(|view| !is_chosen(view));
        }

        hosts
    }

    pub fn reads_for_a_device(&self) -> bool {
        self.tts
            .asked
            .lock()
            .is_some_and(|at| at.elapsed() < LISTENS_FOR)
    }

    pub async fn has_voices_to_share(&self) -> bool {
        tokio::task::spawn_blocking(offer)
            .await
            .is_ok_and(|offer| offer.is_ok_and(|models| !models.is_empty()))
    }

    pub fn tts_host_trouble(&self) -> Option<String> {
        self.tts
            .trouble
            .lock()
            .as_ref()
            .map(|trouble| trouble.reason.clone())
    }

    pub fn ask_tts_host_again(&self) {
        *self.tts.trouble.lock() = None;
    }

    fn rests_from_asking(&self, host: EndpointId) -> bool {
        self.tts.trouble.lock().as_ref().is_some_and(|trouble| {
            trouble.host == host && trouble.since.elapsed() < ASK_AGAIN_AFTER
        })
    }

    fn remember_the_trouble(&self, host: EndpointId, error: &LinkAppError) {
        let reason = match error {
            LinkAppError::Transport(LinkError::Refused(refusal)) => refusal.to_string(),
            error => error.to_string(),
        };

        *self.tts.trouble.lock() = Some(Trouble {
            host,
            since: Instant::now(),
            reason,
        });
    }

    async fn link_to_a_host(&self) -> Result<Arc<Link>, LinkAppError> {
        match self.active_link() {
            Some(link) => Ok(link),
            None => self.start_link().await,
        }
    }

    async fn ask_the_host(
        &self,
        host: EndpointId,
        order: SpeechOrder,
        mut heard: impl FnMut(SpokenPart) + Send,
    ) -> Result<(), LinkAppError> {
        let link = self.link_to_a_host().await?;
        let peer = link.peer(host)?;
        let (parts, mut ready) = mpsc::unbounded_channel::<SpokenPart>();

        let mut speaking = pin!(peer.speak(order, move |part| {
            let _ = parts.send(part);
        }));
        let mut deadline = tokio::time::Instant::now() + PATIENCE;
        let mut is_done = false;

        loop {
            tokio::select! {
                biased;
                part = ready.recv() => {
                    let Some(part) = part else { return Ok(()) };

                    if part.sound.is_empty() {
                        continue;
                    }

                    if part.rate != SPEECH_RATE {
                        return Err(LinkError::Unexpected.into());
                    }

                    heard(part);
                    deadline = tokio::time::Instant::now() + PATIENCE;
                }
                spoken = &mut speaking, if !is_done => {
                    spoken?;
                    is_done = true;
                }
                _ = sleep_until(deadline) => {
                    return Err(LinkError::Refused(Refusal::Speech).into());
                }
            }
        }
    }

    pub(super) async fn prepare_the_host(&self, host: EndpointId, settings: &TtsSettings) {
        let Some(model) = settings.model.filter(|_| !self.rests_from_asking(host)) else {
            return;
        };
        let knock = order(model, SpeechRequest::new("", settings.voice.clone()));

        match self.ask_the_host(host, knock, |_| {}).await {
            Ok(()) => self.ask_tts_host_again(),
            Err(error) => self.remember_the_trouble(host, &error),
        }
    }

    pub(super) async fn speak_through_the_host(
        &self,
        host: EndpointId,
        settings: TtsSettings,
        request: SpeechRequest,
        mut prefix: impl FnMut(&SpeechChunk) + Send + 'static,
    ) -> Result<SpeechChunk, TtsServiceError> {
        let model = settings.model.ok_or(TtsServiceError::NoModel)?;
        let mut heard = SpeechChunk::default();

        let trouble = if self.rests_from_asking(host) {
            None
        } else {
            let mut answer = Ok(());

            for _ in 0..2 {
                answer = self
                    .ask_the_host(host, order(model, request.clone()), |part| {
                        take(&mut heard, part);
                        prefix(&heard);
                    })
                    .await;

                if !heard.samples.is_empty() || !answer.as_ref().is_err_and(broke_an_old_connection)
                {
                    break;
                }
            }

            match answer {
                Ok(()) => {
                    self.ask_tts_host_again();

                    return Ok(heard);
                }

                Err(error) => {
                    self.remember_the_trouble(host, &error);

                    Some(error)
                }
            }
        };

        let broken_off = keep_whole_words(&mut heard, &request.text);
        let rest = request.text[broken_off..].to_owned();

        if rest.trim().is_empty() && !heard.samples.is_empty() {
            return Ok(heard);
        }

        let Some((model, stand_in)) = self.stand_in(
            model,
            SpeechRequest {
                text: rest,
                ..request
            },
        ) else {
            return Err(trouble.unwrap_or(LinkError::Timeout.into()).into());
        };
        let before = heard.clone();

        let spoken = self
            .speak_here(model, settings.advanced, stand_in, move |chunk| {
                prefix(&joined(&before, broken_off, chunk));
            })
            .await?;

        Ok(joined(&heard, broken_off, &spoken))
    }

    fn stand_in(
        &self,
        wanted: ModelId,
        request: SpeechRequest,
    ) -> Option<(ModelId, SpeechRequest)> {
        if self.tts.device.get().is_some()
            && let Some((voice, others)) = request.stand_ins.split_first()
        {
            return Some((
                ModelId::Device,
                SpeechRequest {
                    voice: voice.clone(),
                    stand_ins: others.into(),
                    ..request.clone()
                },
            ));
        }

        let store = store().ok()?;
        let spec = installed(&store)
            .find(|spec| spec.id == wanted)
            .or_else(|| installed(&store).next())?;
        let voice = spec
            .voice(&request.voice)
            .or_else(|| spec.voices.first())?
            .id
            .to_owned();

        Some((spec.id, SpeechRequest { voice, ..request }))
    }
}

fn broke_an_old_connection(error: &LinkAppError) -> bool {
    matches!(
        error,
        LinkAppError::Transport(
            LinkError::Stream(_)
                | LinkError::Read(_)
                | LinkError::Write(_)
                | LinkError::Finish
                | LinkError::Timeout
        )
    )
}

fn order(model: ModelId, request: SpeechRequest) -> SpeechOrder {
    SpeechOrder {
        model: model.slug().to_owned(),
        voice: request.voice,
        speed: request.speed,
        text: request.text,
        pronunciations: request
            .corrections
            .iter()
            .map(|entry| Pronunciation {
                written: entry.written.clone(),
                spoken: entry.spoken.clone(),
            })
            .collect(),
        early: request.early,
        unhurried: request.unhurried,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::{env, process::Command};

    const HOME_OF_ITS_OWN: &str = "AKARU_TEST_HOME";

    #[test]
    fn a_computer_reads_for_a_linked_device() {
        let home = tempfile::tempdir().unwrap();
        let tests = Command::new(env::current_exe().unwrap())
            .args(["--ignored", "tts::host::tests::at_home"])
            .env("HOME", home.path())
            .env(HOME_OF_ITS_OWN, home.path())
            .env_remove("XDG_DATA_HOME")
            .output()
            .unwrap();
        let told = String::from_utf8_lossy(&tests.stdout);

        assert!(tests.status.success(), "{told}");
        assert!(told.contains("4 passed"), "{told}");
    }

    mod at_home {
        use std::{
            env,
            fs::{self, File},
            net::{Ipv4Addr, SocketAddr},
            path::Path,
            sync::{
                Arc,
                atomic::{AtomicBool, AtomicUsize, Ordering},
            },
            thread,
            time::Duration,
        };

        use akaru_link::{Link, LinkOptions, PairStatus, Pairing, RelayMode};
        use akaru_tts::{
            DeviceError, DeviceMark, DeviceSpeech, DeviceVoice, DeviceVoices, ModelId, ModelSpec,
            ModelStore, SPEECH_RATE, SpeechChunk, SpeechRequest, Synthesizer, TtsError, WordTiming,
        };
        use parking_lot::Mutex;
        use tokio::{sync::mpsc, time::sleep};

        use super::{
            super::{super::models_folder, ASK_AGAIN_AFTER, TtsHost},
            HOME_OF_ITS_OWN,
        };
        use crate::{
            App, MemorySecretStore, StartConfig, TtsSettings, link::LinkPreferences,
            tts::engine::Engine,
        };

        const LINE: &str = "The captain looked at the station.";
        const LETTER: usize = 240;
        const COMPUTER: f32 = 0.25;
        const DEVICE: f32 = 0.5;
        const NEVER: usize = usize::MAX;

        fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
            text.split_inclusive(' ').scan(0, |at, word| {
                let start = *at;

                *at += word.len();

                Some((start, word))
            })
        }

        struct Reader {
            stops_after: Arc<AtomicUsize>,
            lines: Arc<Mutex<Vec<SpeechRequest>>>,
        }

        impl Synthesizer for Reader {
            fn model(&self) -> &'static ModelSpec {
                akaru_tts::model(ModelId::Kokoro82m)
            }

            fn synthesize(&self, request: &SpeechRequest) -> Result<SpeechChunk, TtsError> {
                self.synthesize_with_progress(request, &AtomicBool::new(false), &mut |_| {})
            }

            fn synthesize_with_progress(
                &self,
                request: &SpeechRequest,
                cancelled: &AtomicBool,
                prefix: &mut dyn FnMut(&SpeechChunk),
            ) -> Result<SpeechChunk, TtsError> {
                let mut chunk = SpeechChunk {
                    sample_rate: SPEECH_RATE,
                    ..SpeechChunk::default()
                };

                self.lines.lock().push(request.clone());

                for (index, (start, word)) in words(&request.text).enumerate() {
                    if index == self.stops_after.load(Ordering::SeqCst) {
                        while !cancelled.load(Ordering::SeqCst) {
                            thread::sleep(Duration::from_millis(2));
                        }

                        return Err(TtsError::Cancelled);
                    }

                    let time = |letters: usize| {
                        Duration::from_secs_f64((letters * LETTER) as f64 / f64::from(SPEECH_RATE))
                    };
                    let end = start + word.len();

                    chunk.samples.resize(end * LETTER, COMPUTER);
                    chunk.words.push(WordTiming {
                        text: start..start + word.trim_end().len(),
                        start: time(start),
                        end: time(end),
                    });
                    prefix(&chunk);
                }

                Ok(chunk)
            }
        }

        struct Phone;

        impl DeviceVoices for Phone {
            fn voices(&self) -> Result<Vec<DeviceVoice>, DeviceError> {
                Ok(vec![DeviceVoice {
                    id: "own".to_owned(),
                    name: Some("Own".to_owned()),
                    tag: "en-US".to_owned(),
                    language: "English".to_owned(),
                    installed: true,
                    ..DeviceVoice::default()
                }])
            }

            fn languages(&self) -> Vec<String> {
                vec!["en-US".to_owned()]
            }

            fn speak(
                &self,
                text: &str,
                _voice: &str,
                _cancelled: &AtomicBool,
            ) -> Result<DeviceSpeech, DeviceError> {
                Ok(DeviceSpeech {
                    samples: vec![DEVICE; text.len() * LETTER],
                    sample_rate: SPEECH_RATE,
                    marks: words(text)
                        .map(|(start, word)| DeviceMark {
                            text: start..start + word.trim_end().len(),
                            sample: start * LETTER,
                        })
                        .collect(),
                })
            }
        }

        fn install_a_model() {
            let home = env::var_os(HOME_OF_ITS_OWN).unwrap();
            let models = models_folder().unwrap();

            assert!(models.starts_with(home));

            let spec = akaru_tts::model(ModelId::Kokoro82m);
            let folder = ModelStore::new(models).directory(spec.id);

            for file in spec.files {
                let path = folder.join(file.path);

                fs::create_dir_all(path.parent().unwrap()).unwrap();
                File::create(path).unwrap().set_len(file.bytes).unwrap();
            }

            fs::write(folder.join(".verified"), spec.revision).unwrap();
        }

        async fn start(folder: &Path) -> App {
            fs::create_dir_all(folder).unwrap();

            App::start(
                StartConfig {
                    database_path: folder.join("app.redb"),
                    synthetic_catalog: false,
                },
                Arc::new(MemorySecretStore::default()),
            )
            .await
            .unwrap()
        }

        async fn link(app: &App, name: &str) -> Arc<Link> {
            app.start_link_with(LinkOptions {
                relay: RelayMode::Disabled,
                bind: Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
                discovery: false,
                ..LinkOptions::new(name.to_owned())
            })
            .await
            .unwrap()
        }

        async fn asks(pairing: &Pairing) {
            while !matches!(pairing.status(), PairStatus::Confirm { .. }) {
                sleep(Duration::from_millis(5)).await;
            }
        }

        struct Two {
            _folder: tempfile::TempDir,
            computer: App,
            phone: App,
            stops_after: Arc<AtomicUsize>,
            lines: Arc<Mutex<Vec<SpeechRequest>>>,
        }

        impl Two {
            async fn linked() -> Self {
                install_a_model();

                let folder = tempfile::tempdir().unwrap();
                let computer = start(&folder.path().join("computer")).await;
                let phone = start(&folder.path().join("phone")).await;
                let stops_after = Arc::new(AtomicUsize::new(NEVER));
                let lines = Arc::default();

                let reader = Reader {
                    stops_after: Arc::clone(&stops_after),
                    lines: Arc::clone(&lines),
                };

                *computer.tts.engine.lock() = Some(Engine::around(Box::new(reader)).unwrap());
                phone.offer_device_voices(Arc::new(Phone));

                let two = Self {
                    _folder: folder,
                    computer,
                    phone,
                    stops_after,
                    lines,
                };

                two.host(true).await;
                two.phone
                    .set_link_preferences(
                        two.phone.active_profile().unwrap().id,
                        LinkPreferences {
                            enabled: true,
                            ..LinkPreferences::default()
                        },
                    )
                    .await
                    .unwrap();

                let host = link(&two.computer, "Study").await;
                let guest = link(&two.phone, "Phone").await;
                let invite = host.invite().unwrap();

                let (progress, task) = guest.join_invite(&invite.address, &invite.code).unwrap();

                tokio::join!(asks(&progress), asks(&invite.pairing));
                progress.confirm(true).unwrap();
                invite.pairing.confirm(true).unwrap();
                task.await.unwrap().unwrap();

                let settings = TtsSettings {
                    model: Some(ModelId::Kokoro82m),
                    voice: "af_heart".to_owned(),
                    host: Some(host.address().id),
                    ..TtsSettings::default()
                };

                two.phone
                    .set_tts_settings(two.phone.active_profile().unwrap().id, settings)
                    .await
                    .unwrap();

                two
            }

            async fn host(&self, host: bool) {
                self.computer
                    .set_link_preferences(
                        self.computer.active_profile().unwrap().id,
                        LinkPreferences {
                            enabled: true,
                            host,
                            ..LinkPreferences::default()
                        },
                    )
                    .await
                    .unwrap();
            }

            async fn read(&self) -> SpeechChunk {
                let request = SpeechRequest {
                    stand_ins: Arc::new(["own".to_owned()]),
                    ..SpeechRequest::new(LINE, "af_heart")
                };

                self.phone.speak(request).await.unwrap()
            }

            fn a_minute_later(&self) {
                self.phone.tts.trouble.lock().as_mut().unwrap().since -= ASK_AGAIN_AFTER;
            }

            fn trouble(&self) -> String {
                self.phone.tts_host_trouble().unwrap()
            }
        }

        fn is_by(voice: f32, samples: &[f32]) -> bool {
            !samples.is_empty() && samples.iter().all(|sample| (sample - voice).abs() < 0.01)
        }

        fn spoken_words(chunk: &SpeechChunk) -> Vec<&str> {
            chunk
                .words
                .iter()
                .map(|word| &LINE[word.text.clone()])
                .collect()
        }

        #[tokio::test]
        #[ignore = "runs in a home of its own"]
        async fn a_computer_offers_its_voices_and_reads_a_line_word_by_word() {
            let two = Two::linked().await;
            let hosts = two.phone.tts_hosts().await;
            let host = hosts[0].host.clone().unwrap();

            assert_eq!(hosts.len(), 1);
            assert_eq!(host.name, "Study");
            assert_eq!(hosts[0].spec.id, ModelId::Kokoro82m);
            assert_eq!(hosts[0].voices.len(), hosts[0].spec.voices.len());
            assert!(!two.computer.reads_for_a_device());

            two.phone.prepare_tts().await.unwrap();

            assert!(two.lines.lock().is_empty());

            let (heard, mut parts) = mpsc::unbounded_channel();
            let spoken = two
                .phone
                .speak_with_progress(SpeechRequest::new(LINE, "af_heart"), move |chunk| {
                    heard.send(chunk.samples.len()).unwrap();
                })
                .await
                .unwrap();
            let mut lengths = Vec::new();

            while let Some(length) = parts.recv().await {
                lengths.push(length);
            }

            assert!(is_by(COMPUTER, &spoken.samples));
            assert_eq!(spoken.samples.len(), LINE.len() * LETTER);
            assert_eq!(spoken_words(&spoken).join(" "), LINE);
            assert_eq!(lengths.len(), 6);
            assert!(lengths.is_sorted());
            assert_eq!(two.phone.tts_host_trouble(), None);
            assert!(two.computer.reads_for_a_device());
            assert!(!two.phone.reads_for_a_device());

            two.computer.shutdown().await;
            two.phone.shutdown().await;
        }

        #[tokio::test]
        #[ignore = "runs in a home of its own"]
        async fn the_device_reads_while_the_switch_is_off_and_asks_again_after_a_minute() {
            let two = Two::linked().await;

            two.host(false).await;

            let hosts = two.phone.tts_hosts().await;

            assert_eq!(hosts.len(), 1);
            assert_eq!(
                hosts[0]
                    .host
                    .as_ref()
                    .map(|TtsHost { name, .. }| name.as_str()),
                Some("Study")
            );
            assert!(is_by(DEVICE, &two.read().await.samples));
            assert_eq!(two.trouble(), "Akaru Host is off on the other device");

            two.host(true).await;

            assert!(is_by(DEVICE, &two.read().await.samples));
            assert!(two.lines.lock().is_empty());

            two.a_minute_later();

            assert!(is_by(COMPUTER, &two.read().await.samples));
            assert_eq!(two.phone.tts_host_trouble(), None);

            two.computer.shutdown().await;
            two.phone.shutdown().await;
        }

        #[tokio::test]
        #[ignore = "runs in a home of its own"]
        async fn a_line_that_breaks_off_goes_on_at_the_next_word_and_the_computer_comes_back() {
            let two = Two::linked().await;

            two.stops_after.store(3, Ordering::SeqCst);

            let request = SpeechRequest {
                stand_ins: Arc::new(["own".to_owned()]),
                ..SpeechRequest::new(LINE, "af_heart")
            };
            let (heard, mut parts) = mpsc::unbounded_channel();

            let reading = two.phone.speak_with_progress(request, move |chunk| {
                heard.send(chunk.words.len()).unwrap();
            });
            let leaving = async {
                while parts.recv().await.unwrap() < 3 {}

                two.computer.link.stop().await;
            };

            let (spoken, ()) = tokio::join!(reading, leaving);
            let spoken = spoken.unwrap();
            let heard = "The captain looked ".len() * LETTER;

            assert!(is_by(COMPUTER, &spoken.samples[..heard]));
            assert!(is_by(DEVICE, &spoken.samples[heard..]));
            assert_eq!(spoken_words(&spoken).join(" "), LINE.trim_end_matches('.'));
            assert!(spoken.words.is_sorted_by_key(|word| word.start));

            link(&two.computer, "Study").await;
            two.stops_after.store(NEVER, Ordering::SeqCst);
            two.a_minute_later();

            assert!(is_by(COMPUTER, &two.read().await.samples));

            two.computer.shutdown().await;
            two.phone.shutdown().await;
        }

        #[tokio::test]
        #[ignore = "runs in a home of its own"]
        async fn nobody_is_asked_offline_and_the_computer_reads_its_own_book_first() {
            let two = Two::linked().await;

            {
                let _turn = two.computer.tts.takes_the_first_turn(ModelId::Qwen3Tts06b);

                assert!(is_by(DEVICE, &two.read().await.samples));
                assert_eq!(two.trouble(), "the other device is busy. Try again");
            }

            two.phone.set_offline_mode(true).unwrap();
            two.a_minute_later();

            assert!(is_by(DEVICE, &two.read().await.samples));
            assert_eq!(
                two.trouble(),
                "you’re offline. Akaru Link needs a connection"
            );
            assert_eq!(two.phone.tts_hosts().await.len(), 1);
            assert!(two.lines.lock().is_empty());

            two.computer.shutdown().await;
            two.phone.shutdown().await;
        }
    }
}
