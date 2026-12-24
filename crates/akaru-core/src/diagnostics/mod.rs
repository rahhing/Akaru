mod bundle;
mod redact;
mod rolling;

use std::{
    collections::{BTreeMap, VecDeque},
    fmt, io,
    num::{NonZeroU64, NonZeroUsize},
    path::Path,
    sync::Arc,
};

use akaru_types::Timestamp;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
pub use tracing::level_filters::LevelFilter;
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id, Record},
    subscriber::{SetGlobalDefaultError, set_global_default},
};
use tracing_subscriber::{
    Layer, Registry,
    filter::Targets,
    layer::{Context, SubscriberExt},
    registry::LookupSpan,
};

pub use crate::diagnostics::{
    bundle::{DiagnosticServer, ExportError, ExportOptions, export},
    redact::redact,
};
use crate::diagnostics::{redact::Redaction, rolling::RollingFile};

const MAX_FIELD_BYTES: usize = 4096;
const MAX_RECORD_BYTES: usize = 32 * 1024;
const MAX_SPANS: usize = 12;
const LOUD: &str = "winit::platform_impl::ios";

#[derive(Clone, Debug)]
pub struct LogConfig {
    pub level: LevelFilter,
    pub redact_file_paths: bool,
    pub ring_capacity: NonZeroUsize,
    pub file_bytes: NonZeroU64,
    pub retained_files: NonZeroUsize,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            level: LevelFilter::INFO,
            redact_file_paths: true,
            ring_capacity: NonZeroUsize::new(512).expect("positive ring capacity"),
            file_bytes: NonZeroU64::new(1024 * 1024).expect("positive file size"),
            retained_files: NonZeroUsize::new(4).expect("positive file count"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum InitError {
    #[error("could not open the rolling log under the application data directory")]
    OpenLog(#[source] io::Error),
    #[error("could not install the application tracing subscriber")]
    Subscriber(#[from] SetGlobalDefaultError),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct LogEntry {
    pub timestamp: Timestamp,
    pub level: String,
    pub target: String,
    pub fields: BTreeMap<String, String>,
    pub spans: Vec<LogSpan>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct LogSpan {
    pub name: String,
    pub fields: BTreeMap<String, String>,
}

#[derive(Clone)]
pub struct Diagnostics {
    sink: Arc<Mutex<Sink>>,
}

impl Diagnostics {
    pub fn recent_logs(&self) -> Vec<LogEntry> {
        self.sink.lock().ring.iter().cloned().collect()
    }

    pub fn last_file_error(&self) -> Option<io::ErrorKind> {
        self.sink.lock().last_file_error
    }
}

pub fn init(data_directory: &Path, config: LogConfig) -> Result<Diagnostics, InitError> {
    let (diagnostics, subscriber) = setup(data_directory, config)?;

    set_global_default(subscriber)?;

    Ok(diagnostics)
}

fn setup(
    data_directory: &Path,
    config: LogConfig,
) -> Result<(Diagnostics, impl Subscriber + Send + Sync + 'static), InitError> {
    let file = RollingFile::open(
        data_directory.join("logs"),
        config.file_bytes,
        config.retained_files,
    )
    .map_err(InitError::OpenLog)?;
    let sink = Arc::new(Mutex::new(Sink {
        ring: VecDeque::new(),
        capacity: config.ring_capacity,
        file,
        last_file_error: None,
    }));
    let diagnostics = Diagnostics { sink: sink.clone() };
    let layer = Capture {
        sink,
        redact_file_paths: config.redact_file_paths,
    };
    let filter = Targets::new()
        .with_default(config.level)
        .with_target(LOUD, config.level.min(LevelFilter::ERROR));

    let subscriber = Registry::default().with(layer.with_filter(filter));

    Ok((diagnostics, subscriber))
}

struct Sink {
    ring: VecDeque<LogEntry>,
    capacity: NonZeroUsize,
    file: RollingFile,
    last_file_error: Option<io::ErrorKind>,
}

impl Sink {
    fn publish(&mut self, mut entry: LogEntry) {
        let mut line = serde_json::to_vec(&entry).expect("log entry fields are serializable");

        if line.len() > MAX_RECORD_BYTES {
            entry.fields.retain(|key, _| key == "message");
            entry.spans.clear();
            entry.truncated = true;
            line = serde_json::to_vec(&entry).expect("log entry fields are serializable");
        }

        if let Err(error) = self.file.append(&line) {
            self.last_file_error = Some(error.kind());
        }

        if self.ring.len() == self.capacity.get() {
            self.ring.pop_front();
        }

        self.ring.push_back(entry);
    }
}

struct Capture {
    sink: Arc<Mutex<Sink>>,
    redact_file_paths: bool,
}

impl Capture {
    fn redaction(&self) -> Redaction<'static> {
        Redaction {
            file_paths: self.redact_file_paths,
            hide_addresses: false,
            hosts: None,
        }
    }

    fn visitor(&self) -> Fields<'static> {
        Fields {
            redaction: self.redaction(),
            values: BTreeMap::new(),
        }
    }
}

fn private_torrent_target(target: &str) -> bool {
    target.starts_with("librqbit") || target.starts_with("tracker_comms")
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Capture {
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        if private_torrent_target(attributes.metadata().target()) {
            return;
        }

        if let Some(span) = ctx.span(id) {
            let mut fields = self.visitor();

            attributes.record(&mut fields);
            span.extensions_mut().insert(LogSpan {
                name: bounded(self.redaction().text(attributes.metadata().name())),
                fields: fields.values,
            });
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id) {
            let mut fields = self.visitor();

            values.record(&mut fields);

            if let Some(stored) = span.extensions_mut().get_mut::<LogSpan>() {
                stored.fields.extend(fields.values);
            }
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        if private_torrent_target(event.metadata().target()) {
            return;
        }

        let mut fields = self.visitor();

        event.record(&mut fields);

        let spans = ctx.event_scope(event).map_or_else(Vec::new, |scope| {
            let mut spans = scope
                .take(MAX_SPANS)
                .filter_map(|span| span.extensions().get::<LogSpan>().cloned())
                .collect::<Vec<_>>();

            spans.reverse();

            spans
        });
        let metadata = event.metadata();
        let target = bounded(self.redaction().text(metadata.target()));
        let mut sink = self.sink.lock();

        let entry = LogEntry {
            timestamp: Timestamp::now(),
            level: metadata.level().to_string(),
            target,
            fields: fields.values,
            spans,
            truncated: false,
        };

        sink.publish(entry);
    }
}

struct Fields<'a> {
    redaction: Redaction<'a>,
    values: BTreeMap<String, String>,
}

impl Visit for Fields<'_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        let key = field.name();

        self.values.insert(
            bounded(self.redaction.text(key)),
            bounded(self.redaction.field(key, value)),
        );
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.record_str(field, &format!("{value:?}"));
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        let mut message = value.to_string();
        let mut source = value.source();

        for _ in 0..8 {
            let Some(cause) = source else {
                break;
            };

            message.push_str(": ");
            message.push_str(&cause.to_string());
            source = cause.source();
        }

        self.record_str(field, &message);
    }
}

fn bounded(mut text: String) -> String {
    if text.len() > MAX_FIELD_BYTES {
        text.truncate(text.floor_char_boundary(MAX_FIELD_BYTES));
    }

    text
}

#[cfg(test)]
mod tests;
