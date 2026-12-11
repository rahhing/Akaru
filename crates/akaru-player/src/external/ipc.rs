#[cfg(windows)]
use std::{
    fs::File as Connection,
    io,
    os::windows::io::AsRawHandle,
    path::Path,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
#[cfg(unix)]
use std::{net::Shutdown, os::unix::net::UnixStream as Connection};

use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};
#[cfg(windows)]
use windows_sys::Win32::System::Pipes::PeekNamedPipe;

use crate::external::{ExternalPlayerError, ExternalProgress};

const OBSERVED: [(u64, &str); 4] = [
    (1, "time-pos"),
    (2, "duration"),
    (3, "pause"),
    (4, "eof-reached"),
];
const CONNECT_RETRY: Duration = Duration::from_millis(50);

struct TrackerState {
    progress: ExternalProgress,
    closed: bool,
}

struct Shared {
    state: Mutex<TrackerState>,
    changed: Condvar,
}

pub struct MpvIpcTracker {
    shared: Arc<Shared>,
    writer: Mutex<Connection>,
    #[cfg(windows)]
    stop: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    socket: PathBuf,
}

fn seconds(value: &Value) -> Option<Duration> {
    value
        .as_f64()
        .filter(|seconds| seconds.is_finite())
        .map(|seconds| Duration::from_secs_f64(seconds.max(0.0)))
}

fn apply_message(progress: &mut ExternalProgress, message: &Value) {
    match message.get("event").and_then(Value::as_str) {
        Some("property-change") => {
            let data = message.get("data").unwrap_or(&Value::Null);
            match message.get("name").and_then(Value::as_str) {
                Some("time-pos") => {
                    if let Some(position) = seconds(data) {
                        progress.position = position;
                    }
                }
                Some("duration") => progress.duration = seconds(data),
                Some("pause") => progress.paused = data.as_bool().unwrap_or(false),
                Some("eof-reached") => progress.ended = data.as_bool().unwrap_or(false),
                _ => {}
            }
        }
        Some("end-file") if message.get("reason").and_then(Value::as_str) == Some("eof") => {
            progress.ended = true
        }
        _ => {}
    }
}

impl MpvIpcTracker {
    pub fn connect(socket: PathBuf, timeout: Duration) -> Result<Self, ExternalPlayerError> {
        let deadline = Instant::now() + timeout;
        let stream = loop {
            match connect(&socket) {
                Ok(stream) => break stream,
                Err(error) if Instant::now() >= deadline => {
                    return Err(ExternalPlayerError::IpcConnect(error));
                }
                Err(_) => thread::sleep(CONNECT_RETRY),
            }
        };
        let reader_stream = stream.try_clone().map_err(ExternalPlayerError::IpcIo)?;
        #[cfg(windows)]
        let stop = Arc::new(AtomicBool::new(false));

        #[cfg(windows)]
        let reader_stream = PipeReader {
            file: reader_stream,
            stop: stop.clone(),
        };

        let shared = Arc::new(Shared {
            state: Mutex::new(TrackerState {
                progress: ExternalProgress {
                    position: Duration::ZERO,
                    duration: None,
                    paused: false,
                    ended: false,
                },
                closed: false,
            }),
            changed: Condvar::new(),
        });
        let reader_shared = Arc::clone(&shared);
        let reader = thread::Builder::new()
            .name("akaru-mpv-ipc".into())
            .spawn(move || read_loop(reader_stream, &reader_shared))
            .map_err(ExternalPlayerError::IpcIo)?;

        let tracker = Self {
            shared,
            writer: Mutex::new(stream),
            #[cfg(windows)]
            stop,
            reader: Some(reader),
            socket,
        };

        for (id, name) in OBSERVED {
            tracker.send(&json!({ "command": ["observe_property", id, name] }))?;
        }
        Ok(tracker)
    }

    fn send(&self, message: &Value) -> Result<(), ExternalPlayerError> {
        let mut line = message.to_string();

        line.push('\n');
        self.writer
            .lock()
            .write_all(line.as_bytes())
            .map_err(ExternalPlayerError::IpcIo)
    }

    pub fn command(&self, args: &[&str]) -> Result<(), ExternalPlayerError> {
        self.send(&json!({ "command": args }))
    }

    pub fn progress(&self) -> ExternalProgress {
        self.shared.state.lock().progress
    }

    pub fn is_closed(&self) -> bool {
        self.shared.state.lock().closed
    }

    pub fn wait_until(
        &self,
        timeout: Duration,
        mut done: impl FnMut(&ExternalProgress, bool) -> bool,
    ) -> bool {
        let deadline = Instant::now() + timeout;
        let mut state = self.shared.state.lock();

        while !done(&state.progress, state.closed) {
            if self
                .shared
                .changed
                .wait_until(&mut state, deadline)
                .timed_out()
            {
                return done(&state.progress, state.closed);
            }
        }
        true
    }

    pub fn socket(&self) -> &PathBuf {
        &self.socket
    }
}

fn read_loop(stream: impl Read, shared: &Shared) {
    let reader = BufReader::new(stream);

    for line in reader.lines() {
        let Ok(line) = line else {
            break;
        };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };

        apply_message(&mut shared.state.lock().progress, &message);
        shared.changed.notify_all();
    }
    shared.state.lock().closed = true;
    shared.changed.notify_all();
}

impl Drop for MpvIpcTracker {
    fn drop(&mut self) {
        #[cfg(unix)]
        let _ = self.writer.lock().shutdown(Shutdown::Both);

        #[cfg(windows)]
        self.stop.store(true, Ordering::Release);

        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(unix)]
fn connect(path: &std::path::Path) -> std::io::Result<Connection> {
    Connection::connect(path)
}

#[cfg(windows)]
fn connect(path: &Path) -> io::Result<Connection> {
    Connection::options().read(true).write(true).open(path)
}

#[cfg(windows)]
struct PipeReader {
    file: Connection,
    stop: Arc<AtomicBool>,
}

#[cfg(windows)]
impl Read for PipeReader {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        while !data.is_empty() && !self.stop.load(Ordering::Acquire) {
            let mut available = 0;

            let peeked = unsafe {
                PeekNamedPipe(
                    self.file.as_raw_handle(),
                    ptr::null_mut(),
                    0,
                    ptr::null_mut(),
                    &raw mut available,
                    ptr::null_mut(),
                )
            };

            if peeked == 0 {
                return Err(io::Error::last_os_error());
            }
            if available > 0 {
                let read = data.len().min(available as usize);

                return self.file.read(&mut data[..read]);
            }

            thread::sleep(CONNECT_RETRY);
        }

        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_property_changes_and_eof() {
        let mut progress = ExternalProgress {
            position: Duration::ZERO,
            duration: None,
            paused: false,
            ended: false,
        };

        for line in [
            r#"{"event":"property-change","id":2,"name":"duration","data":1420.5}"#,
            r#"{"event":"property-change","id":1,"name":"time-pos","data":710.25}"#,
            r#"{"event":"property-change","id":3,"name":"pause","data":true}"#,
            r#"{"event":"property-change","id":1,"name":"time-pos"}"#,
            r#"{"event":"end-file","reason":"eof"}"#,
        ] {
            apply_message(&mut progress, &serde_json::from_str(line).unwrap());
        }

        assert_eq!(progress.duration, Some(Duration::from_secs_f64(1420.5)));
        assert_eq!(progress.position, Duration::from_secs_f64(710.25));
        assert!(progress.paused);
        assert!(progress.ended);
        assert!((progress.fraction().unwrap() - 0.5).abs() < 0.001);
    }
}
