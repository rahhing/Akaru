use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use axum::{
    body::{Body, Bytes, to_bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use futures_util::{Stream, stream};
use parking_lot::Mutex;
use serde_json::{Value, json};
use url::Url;

use crate::{
    Service, anilist, anilist::Lists, debrid, dubs, market, mediabrowser, novels, numbers, plex,
    popular, props::Props, seerr, swarm::Release, trackers, voices,
};

const LARGEST_BODY: usize = 1024 * 1024;
const PIECES: usize = 60;
const STRANGERS: &str = "strangers";
const PIECE_PAUSE: Duration = Duration::from_millis(500);
const PAGE_PAUSE: Duration = Duration::from_millis(1200);

#[derive(Clone, Debug)]
pub struct Heard {
    pub service: Option<Service>,
    pub method: String,
    pub host: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub body: Value,
    pub known: bool,
}

impl Heard {
    fn written(&self) -> Value {
        json!({
            "method": self.method, "host": self.host, "path": self.path,
            "query": self.query, "body": self.body, "known": self.known,
        })
    }
}

pub(crate) struct Asked {
    pub(crate) method: Method,
    pub(crate) host: String,
    pub(crate) path: String,
    pub(crate) query: BTreeMap<String, String>,
    pub(crate) headers: HeaderMap,
    body: Bytes,
}

impl Asked {
    async fn read(request: Request) -> Option<Self> {
        let (head, body) = request.into_parts();
        let (host, path) = match head.uri.path()[1..].split_once('/') {
            Some((host, path)) => (host.to_owned(), format!("/{path}")),
            None => (head.uri.path()[1..].to_owned(), "/".to_owned()),
        };
        let query = url::form_urlencoded::parse(head.uri.query().unwrap_or_default().as_bytes())
            .into_owned()
            .collect();

        Some(Self {
            method: head.method,
            host,
            path,
            query,
            headers: head.headers,
            body: to_bytes(body, LARGEST_BODY).await.ok()?,
        })
    }

    pub(crate) fn parts(&self) -> Vec<&str> {
        self.path.trim_matches('/').split('/').collect()
    }

    pub(crate) fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    pub(crate) fn said(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .or_else(|| self.query.get(name).map(String::as_str))
            .unwrap_or_default()
    }

    pub(crate) fn part_of(&self, bytes: &Bytes) -> Answer {
        self.sent(bytes, Body::from)
    }

    pub(crate) fn slow_part_of(&self, bytes: &Bytes, line: &Arc<Line>) -> Answer {
        let piece = bytes.len().div_ceil(PIECES);

        self.sent(bytes, |part| {
            Body::from_stream(trickle(part, piece, line.clone()))
        })
    }

    fn sent(&self, bytes: &Bytes, send: impl FnOnce(Bytes) -> Body) -> Answer {
        let last = bytes.len().saturating_sub(1);
        let range = self
            .said("range")
            .strip_prefix("bytes=")
            .and_then(|range| range.split_once('-'))
            .and_then(|(start, end)| {
                Some((
                    start.parse::<usize>().ok()?.min(last),
                    end.parse::<usize>().unwrap_or(last).min(last),
                ))
            });

        let (start, end) = range.unwrap_or((0, last));

        let part = bytes.slice(start..=end.max(start));
        let length = part.len();

        let body = if self.method == Method::HEAD {
            Body::empty()
        } else {
            send(part)
        };
        let mut response = Response::new(body);

        let headers = response.headers_mut();

        headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));

        if range.is_some() {
            let place = format!("bytes {start}-{end}/{}", bytes.len());

            if let Ok(place) = HeaderValue::from_str(&place) {
                headers.insert(header::CONTENT_RANGE, place);
            }
            *response.status_mut() = StatusCode::PARTIAL_CONTENT;
        }

        Answer::Sent(response)
    }

    fn heard(&self, service: Option<Service>, known: bool) -> Heard {
        Heard {
            service,
            method: self.method.to_string(),
            host: self.host.clone(),
            path: self.path.clone(),
            query: self.query.clone(),
            body: self.json(),
            known,
        }
    }
}

#[derive(Default)]
pub(crate) struct Line {
    slow: AtomicBool,
    dead: AtomicBool,
}

impl Line {
    pub(crate) fn is_slow(&self) -> bool {
        self.slow.load(Ordering::Relaxed)
    }

    fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Relaxed)
    }
}

fn trickle(
    bytes: Bytes,
    size: usize,
    line: Arc<Line>,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> {
    stream::unfold((bytes, line), move |(mut rest, line)| async move {
        if rest.is_empty() {
            return None;
        }

        if line.is_slow() {
            tokio::time::sleep(PIECE_PAUSE).await;
        }

        let piece = if line.is_dead() {
            Err(std::io::ErrorKind::ConnectionAborted.into())
        } else {
            Ok(rest.split_to(size.min(rest.len())))
        };

        Some((piece, (rest, line)))
    })
}

fn hang_up() -> Response {
    let nothing = std::io::Error::from(std::io::ErrorKind::ConnectionAborted);

    Body::from_stream(stream::iter([Err::<Bytes, _>(nothing)])).into_response()
}

pub(crate) enum Answer {
    Json(Value),
    Text(String),
    Sent(Response),
    Absent,
    Refused,
    Later { seconds: u32 },
    Unknown,
}

impl Answer {
    pub(crate) fn picture(bytes: Bytes) -> Self {
        Self::Sent(([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response())
    }

    pub(crate) fn page(name: &str, words: &str) -> Self {
        Self::Sent(
            Html(format!(
                "<!doctype html><html lang=\"en\"><meta name=\"viewport\" \
                 content=\"width=device-width, initial-scale=1\"><title>{name}</title>\
                 <h1>{name}</h1><p>{words}</p></html>"
            ))
            .into_response(),
        )
    }

    fn into_response(self) -> Response {
        match self {
            Self::Json(value) => (
                [(header::CONTENT_TYPE, "application/json")],
                value.to_string(),
            )
                .into_response(),
            Self::Text(text) => text.into_response(),
            Self::Sent(response) => response,
            Self::Refused => StatusCode::UNAUTHORIZED.into_response(),
            Self::Later { seconds } => (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER, seconds.to_string())],
            )
                .into_response(),
            Self::Absent | Self::Unknown => StatusCode::NOT_FOUND.into_response(),
        }
    }
}

pub(crate) struct Hall {
    pub(crate) base: Url,
    pub(crate) props: Props,
    pub(crate) pages: Vec<Bytes>,
    pub(crate) voices: Option<PathBuf>,
    pub(crate) lists: Mutex<Lists>,
    pub(crate) release: OnceLock<Release>,
    pub(crate) transfer_chosen: AtomicBool,
    pub(crate) sign_in_checks: AtomicU32,
    #[cfg(feature = "link")]
    pub(crate) computer: tokio::sync::Mutex<Option<crate::peer::Computer>>,
    pub(crate) line: Arc<Line>,
    busy: AtomicU32,
    continued: AtomicBool,
    open: Mutex<BTreeSet<Service>>,
    heard: Mutex<Vec<Heard>>,
}

impl Hall {
    pub(crate) fn new(base: Url, props: Props, pages: Vec<Bytes>, voices: Option<PathBuf>) -> Self {
        Self {
            base,
            props,
            pages,
            voices,
            lists: Mutex::new(Lists::new()),
            release: OnceLock::new(),
            transfer_chosen: AtomicBool::new(false),
            sign_in_checks: AtomicU32::new(0),
            #[cfg(feature = "link")]
            computer: tokio::sync::Mutex::default(),
            continued: AtomicBool::new(false),
            line: Arc::default(),
            busy: AtomicU32::new(0),
            open: Mutex::default(),
            heard: Mutex::default(),
        }
    }

    pub(crate) fn open(&self, service: Service) {
        self.open.lock().insert(service);
    }

    pub(crate) fn close(&self, service: Service) {
        self.open.lock().remove(&service);
    }

    pub(crate) fn send_slowly(&self, slow: bool) {
        self.line.slow.store(slow, Ordering::Relaxed);
    }

    pub(crate) fn cut_the_line(&self, dead: bool) {
        self.line.dead.store(dead, Ordering::Relaxed);
    }

    pub(crate) fn film(&self, asked: &Asked) -> Answer {
        match self.busy.load(Ordering::Relaxed) {
            0 => asked.slow_part_of(&self.props.clip.bytes, &self.line),
            seconds => Answer::Later { seconds },
        }
    }

    pub(crate) fn add_a_season(&self) {
        self.continued.store(true, Ordering::Relaxed);
    }

    pub(crate) fn is_continued(&self) -> bool {
        self.continued.load(Ordering::Relaxed)
    }

    pub(crate) fn forget(&self) {
        self.heard.lock().clear();
    }

    pub(crate) fn heard(&self) -> Vec<Heard> {
        self.heard.lock().clone()
    }

    fn start_again(&self) {
        *self.lists.lock() = Lists::new();
        self.transfer_chosen.store(false, Ordering::Relaxed);
        self.sign_in_checks.store(0, Ordering::Relaxed);
        self.continued.store(false, Ordering::Relaxed);
        self.send_slowly(false);
        self.cut_the_line(false);
        self.busy.store(0, Ordering::Relaxed);
        self.open.lock().extend(Service::ALL);
        self.forget();
    }

    #[cfg(feature = "link")]
    pub(crate) async fn invite(&self) -> Option<Result<crate::Invite, crate::PeerError>> {
        let computer = self.computer.lock().await;

        Some(computer.as_ref()?.invite())
    }

    #[cfg(feature = "link")]
    async fn show_invite(&self) -> Answer {
        match self.invite().await {
            Some(Ok(invite)) => Answer::Json(json!({
                "address": invite.address,
                "code": invite.code,
                "scanned": invite.scanned,
            })),
            _ => Answer::Absent,
        }
    }

    #[cfg(not(feature = "link"))]
    async fn show_invite(&self) -> Answer {
        Answer::Absent
    }

    #[cfg(feature = "link")]
    pub(crate) async fn host_a_party(&self) -> Option<Result<(), crate::PeerError>> {
        let begins = Duration::from_secs(self.props.clip.seconds) / 4;
        let computer = self.computer.lock().await;

        Some(computer.as_ref()?.host_a_party(begins))
    }

    #[cfg(feature = "link")]
    pub(crate) async fn play_for_the_party(&self, plays: bool) {
        if let Some(computer) = self.computer.lock().await.as_ref() {
            computer.play(plays);
        }
    }

    #[cfg(feature = "link")]
    pub(crate) async fn party(&self) -> Option<akaru_app::link::PartySnapshot> {
        self.computer.lock().await.as_ref()?.party()
    }

    #[cfg(feature = "link")]
    async fn end_the_party(&self) {
        if let Some(computer) = self.computer.lock().await.as_ref() {
            computer.end_the_party();
        }
    }

    #[cfg(feature = "link")]
    async fn show_the_party(&self) -> Answer {
        let Some(party) = self.party().await else {
            return Answer::Absent;
        };
        let chat: Vec<_> = party
            .chat
            .iter()
            .map(|said| json!({"sender": said.sender, "text": said.text}))
            .collect();
        let length = Duration::from_secs(self.props.clip.seconds).as_millis();

        Answer::Json(json!({
            "people": party.participant_count,
            "playing": party.playback.playing,
            "place": party.playback.position_ms as f64 / length as f64,
            "chat": chat,
        }))
    }

    #[cfg(feature = "link")]
    async fn lead_the_party(&self, wish: &str) -> Answer {
        match wish {
            "begin" if !matches!(self.host_a_party().await, Some(Ok(()))) => return Answer::Absent,
            "begin" => {}
            "hold" => self.play_for_the_party(false).await,
            "go-on" => self.play_for_the_party(true).await,
            _ => return Answer::Unknown,
        }

        self.show_the_party().await
    }

    #[cfg(not(feature = "link"))]
    async fn end_the_party(&self) {}

    #[cfg(not(feature = "link"))]
    async fn show_the_party(&self) -> Answer {
        Answer::Absent
    }

    #[cfg(not(feature = "link"))]
    async fn lead_the_party(&self, _wish: &str) -> Answer {
        Answer::Absent
    }

    async fn command(&self, asked: &Asked) -> Answer {
        let done = Answer::Json(json!({}));
        let service = |name: &str| Service::ALL.into_iter().find(|one| one.name() == name);

        match (asked.method.as_str(), asked.parts().as_slice()) {
            ("GET", ["heard", name]) => {
                let wanted = service(name);

                if wanted.is_none() && *name != STRANGERS {
                    return Answer::Unknown;
                }

                let heard: Vec<_> = self
                    .heard()
                    .iter()
                    .filter(|heard| heard.service == wanted)
                    .map(Heard::written)
                    .collect();

                return Answer::Json(json!(heard));
            }
            ("POST", ["open", name]) => match service(name) {
                Some(service) => self.open(service),
                None => return Answer::Unknown,
            },
            ("POST", ["close", name]) => match service(name) {
                Some(service) => self.close(service),
                None => return Answer::Unknown,
            },
            ("POST", ["slow", state]) => self.send_slowly(*state == "on"),
            ("POST", ["dead", state]) => self.cut_the_line(*state == "on"),
            ("POST", ["busy", seconds]) => match seconds.parse() {
                Ok(seconds) => self.busy.store(seconds, Ordering::Relaxed),
                Err(_) => return Answer::Unknown,
            },
            ("POST", ["invite"]) => return self.show_invite().await,
            ("GET", ["party"]) => return self.show_the_party().await,
            ("POST", ["party", wish]) => return self.lead_the_party(wish).await,
            ("POST", ["season"]) => self.add_a_season(),
            ("POST", ["forget"]) => self.forget(),
            ("POST", ["again"]) => {
                self.start_again();
                self.end_the_party().await;
            }
            _ => return Answer::Unknown,
        }

        done
    }

    async fn answer(&self, service: Service, asked: &Asked) -> Answer {
        match service {
            Service::AniList => anilist::answer(self, asked),
            Service::Debrid => debrid::answer(self, asked),
            Service::Dubs => dubs::answer(asked),
            Service::Emby | Service::Jellyfin => mediabrowser::answer(self, service, asked),
            Service::Files => asked.part_of(&self.props.clip.bytes),
            Service::Market => market::answer(self, asked),
            Service::Novels => novels::answer(self, asked),
            Service::Numbers => numbers::answer(asked),
            Service::Pages => {
                if self.line.is_slow() {
                    tokio::time::sleep(PAGE_PAUSE).await;
                }
                market::page(self, asked)
            }
            Service::Plex => plex::answer(self, asked),
            Service::Popular => popular::answer(self, asked),
            Service::Seerr => seerr::answer(asked),
            Service::Swarm => self
                .release
                .get()
                .map_or(Answer::Unknown, |release| release.peers()),
            Service::Trackers => trackers::answer(asked),
            Service::Voices => voices::answer(self, asked),
        }
    }
}

pub(crate) async fn receive(State(hall): State<Arc<Hall>>, request: Request) -> Response {
    let Some(asked) = Asked::read(request).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };

    if asked.host == "stage" {
        return hall.command(&asked).await.into_response();
    }

    if hall.line.is_dead() {
        return hang_up();
    }

    let service = Service::of(&asked.host, &asked.path);
    let answer = match service {
        Some(service) if hall.open.lock().contains(&service) => Some(service),
        _ => None,
    };
    let answer = match answer {
        Some(service) => Some(hall.answer(service, &asked).await),
        None => None,
    };
    let known = !matches!(answer, None | Some(Answer::Unknown | Answer::Refused));

    hall.heard.lock().push(asked.heard(service, known));

    match answer {
        Some(answer) => answer.into_response(),
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
