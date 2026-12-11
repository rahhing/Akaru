use std::{future::Future, time::Duration};

use akaru_types::ServerItemId;
use tokio::{sync::oneshot, task::JoinHandle};
use url::Url;

use crate::{ServerError, ServerResult};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TvChannel {
    pub id: ServerItemId,
    pub identifier: Option<String>,
    pub name: String,
    pub number: Option<String>,
    pub logo: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuideRange {
    pub start: i64,
    pub end: i64,
}

impl GuideRange {
    pub fn contains(self, timestamp: i64) -> bool {
        self.start <= timestamp && timestamp < self.end
    }

    pub fn overlaps(self, range: Self) -> bool {
        self.start < range.end && range.start < self.end
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TvProgramme {
    pub id: ServerItemId,
    pub channel: ServerItemId,
    pub title: String,
    pub series: Option<String>,
    pub summary: Option<String>,
    pub airtime: GuideRange,
    pub can_record_series: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingMode {
    Airing,
    Series,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingState {
    Scheduled,
    Recording,
    Recorded,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TvRecording {
    pub id: ServerItemId,
    pub title: String,
    pub series: Option<String>,
    pub start: Option<i64>,
    pub state: RecordingState,
    pub playable: Option<ServerItemId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingChoice {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordingOptionValue {
    Toggle(bool),
    Number {
        value: i64,
        minimum: Option<i64>,
    },
    Choice {
        value: String,
        choices: Vec<RecordingChoice>,
    },
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingOption {
    pub id: String,
    pub label: String,
    pub value: RecordingOptionValue,
}

impl RecordingOption {
    pub fn set(&mut self, input: &str) -> ServerResult<()> {
        let invalid = || ServerError::InvalidRecordingOption {
            id: self.id.clone(),
        };

        match &mut self.value {
            RecordingOptionValue::Toggle(value) => {
                *value = input.parse().map_err(|_| invalid())?;
            }
            RecordingOptionValue::Number { value, minimum } => {
                let parsed = input.parse().map_err(|_| invalid())?;

                if minimum.is_some_and(|minimum| parsed < minimum) {
                    return Err(invalid());
                }

                *value = parsed;
            }
            RecordingOptionValue::Choice { value, choices } => {
                if !choices.iter().any(|choice| choice.value == input) {
                    return Err(invalid());
                }

                input.clone_into(value);
            }
            RecordingOptionValue::Text(value) => input.clone_into(value),
        }

        Ok(())
    }

    pub fn wire_value(&self) -> String {
        match &self.value {
            RecordingOptionValue::Toggle(value) => value.to_string(),
            RecordingOptionValue::Number { value, .. } => value.to_string(),
            RecordingOptionValue::Choice { value, .. } | RecordingOptionValue::Text(value) => {
                value.clone()
            }
        }
    }
}

pub type RecordingEdits = Vec<(String, String)>;

pub fn apply_recording_edits(
    options: &mut [RecordingOption],
    edits: &RecordingEdits,
) -> ServerResult<()> {
    for (id, value) in edits {
        let option = options
            .iter_mut()
            .find(|option| &option.id == id)
            .ok_or_else(|| ServerError::InvalidRecordingOption { id: id.clone() })?;

        option.set(value)?;
    }

    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingTemplate {
    pub mode: RecordingMode,
    pub options: Vec<RecordingOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingRule {
    pub id: ServerItemId,
    pub title: String,
    pub mode: RecordingMode,
    pub options: Vec<RecordingOption>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeshiftWindow {
    pub origin: f64,
    pub earliest: f64,
    pub latest: f64,
}

impl TimeshiftWindow {
    pub fn at_fraction(self, fraction: f64) -> f64 {
        self.earliest + (self.latest - self.earliest) * fraction.clamp(0.0, 1.0)
    }
}

pub struct LiveStream {
    pub url: Url,
    pub hls: bool,
    pub window: Option<tokio::sync::watch::Receiver<Option<TimeshiftWindow>>>,
    pub tuner: TunerLease,
}

pub struct TunerLease {
    signal: Option<oneshot::Sender<()>>,
    released: Option<JoinHandle<()>>,
    heartbeat: Option<JoinHandle<()>>,
}

impl TunerLease {
    pub fn new(release: impl Future<Output = ()> + Send + 'static) -> Self {
        let (signal, held) = oneshot::channel::<()>();
        let released = tokio::spawn(async move {
            let _ = held.await;

            release.await;
        });

        Self {
            signal: Some(signal),
            released: Some(released),
            heartbeat: None,
        }
    }

    pub fn heartbeat(&mut self, task: impl Future<Output = ()> + Send + 'static) {
        if let Some(previous) = self.heartbeat.replace(tokio::spawn(task)) {
            previous.abort();
        }
    }

    pub fn release(&mut self) -> Option<JoinHandle<()>> {
        if let Some(heartbeat) = self.heartbeat.take() {
            heartbeat.abort();
        }

        let _ = self.signal.take()?.send(());

        self.released.take()
    }
}

impl Drop for TunerLease {
    fn drop(&mut self) {
        drop(self.release());
    }
}

pub async fn detached_tune(
    tune: impl Future<Output = ServerResult<LiveStream>> + Send + 'static,
) -> ServerResult<LiveStream> {
    let tune = tokio::spawn(tune);

    tokio::time::timeout(Duration::from_secs(12), tune)
        .await
        .map_err(|_| ServerError::Timeout)?
        .map_err(ServerError::LiveTuneWorker)?
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use tokio::{runtime::Builder, time::sleep};

    use super::{
        GuideRange, RecordingChoice, RecordingEdits, RecordingOption, RecordingOptionValue,
        TunerLease, apply_recording_edits,
    };
    use crate::ServerError;

    fn runtime() -> tokio::runtime::Runtime {
        Builder::new_current_thread().enable_time().build().unwrap()
    }

    fn counting_lease(releases: &Arc<AtomicUsize>, beats: &Arc<AtomicUsize>) -> TunerLease {
        let released = releases.clone();
        let beating = beats.clone();
        let mut lease = TunerLease::new(async move {
            released.fetch_add(1, Ordering::SeqCst);
        });

        lease.heartbeat(async move {
            loop {
                beating.fetch_add(1, Ordering::SeqCst);
                sleep(Duration::from_millis(5)).await;
            }
        });

        lease
    }

    fn edit(id: &str, value: &str) -> RecordingEdits {
        vec![(id.to_owned(), value.to_owned())]
    }

    fn invalid(result: Result<(), ServerError>) -> Option<String> {
        match result {
            Err(ServerError::InvalidRecordingOption { id }) => Some(id),
            _ => None,
        }
    }

    #[test]
    fn dropping_a_lease_releases_the_tuner_once_and_stops_the_heartbeat() {
        runtime().block_on(async {
            let releases = Arc::default();
            let beats = Arc::default();

            let lease = counting_lease(&releases, &beats);

            sleep(Duration::from_millis(20)).await;
            drop(lease);
            sleep(Duration::from_millis(20)).await;

            let after_drop = beats.load(Ordering::SeqCst);

            sleep(Duration::from_millis(30)).await;

            assert_eq!(releases.load(Ordering::SeqCst), 1);
            assert!(after_drop > 0);
            assert_eq!(beats.load(Ordering::SeqCst), after_drop);
        });
    }

    #[test]
    fn an_explicit_release_can_be_awaited_and_never_repeats() {
        runtime().block_on(async {
            let releases = Arc::default();
            let beats = Arc::default();

            let mut lease = counting_lease(&releases, &beats);

            lease.release().unwrap().await.unwrap();

            let again = lease.release();

            drop(lease);
            sleep(Duration::from_millis(20)).await;

            assert!(again.is_none());
            assert_eq!(releases.load(Ordering::SeqCst), 1);
        });
    }

    #[test]
    fn a_lease_dropped_before_it_ever_ran_still_releases() {
        runtime().block_on(async {
            let releases = Arc::new(AtomicUsize::new(0));
            let released = releases.clone();

            drop(TunerLease::new(async move {
                released.fetch_add(1, Ordering::SeqCst);
            }));
            sleep(Duration::from_millis(10)).await;

            assert_eq!(releases.load(Ordering::SeqCst), 1);
        });
    }

    #[test]
    fn recording_edits_accept_only_offered_values() {
        let mut options = vec![
            RecordingOption {
                id: "padding".into(),
                label: "Start early".into(),
                value: RecordingOptionValue::Number {
                    value: 0,
                    minimum: Some(0),
                },
            },
            RecordingOption {
                id: "quality".into(),
                label: "Quality".into(),
                value: RecordingOptionValue::Choice {
                    value: "0".into(),
                    choices: vec![
                        RecordingChoice {
                            value: "0".into(),
                            label: "Any".into(),
                        },
                        RecordingChoice {
                            value: "720".into(),
                            label: "HD".into(),
                        },
                    ],
                },
            },
            RecordingOption {
                id: "new".into(),
                label: "New episodes only".into(),
                value: RecordingOptionValue::Toggle(false),
            },
        ];

        let unknown = invalid(apply_recording_edits(&mut options, &edit("missing", "1")));
        let negative = invalid(apply_recording_edits(&mut options, &edit("padding", "-1")));
        let unoffered = invalid(apply_recording_edits(&mut options, &edit("quality", "480")));
        let not_a_flag = invalid(apply_recording_edits(&mut options, &edit("new", "yes")));
        let edits = vec![
            ("padding".to_owned(), "90".to_owned()),
            ("quality".to_owned(), "720".to_owned()),
            ("new".to_owned(), "true".to_owned()),
        ];

        apply_recording_edits(&mut options, &edits).unwrap();

        assert_eq!(unknown.as_deref(), Some("missing"));
        assert_eq!(negative.as_deref(), Some("padding"));
        assert_eq!(unoffered.as_deref(), Some("quality"));
        assert_eq!(not_a_flag.as_deref(), Some("new"));
        assert_eq!(
            options
                .iter()
                .map(RecordingOption::wire_value)
                .collect::<Vec<_>>(),
            ["90", "720", "true"]
        );
    }

    #[test]
    fn guide_ranges_are_half_open() {
        let hour = GuideRange {
            start: 3_600,
            end: 7_200,
        };

        assert!(hour.contains(3_600));
        assert!(!hour.contains(7_200));
        assert!(hour.overlaps(GuideRange {
            start: 7_199,
            end: 9_000
        }));
        assert!(!hour.overlaps(GuideRange {
            start: 7_200,
            end: 9_000
        }));
        assert!(!hour.overlaps(GuideRange {
            start: 0,
            end: 3_600
        }));
    }
}
