mod http;
#[cfg(any(unix, windows))]
mod ipc;
mod template;

#[cfg(not(target_os = "ios"))]
use std::process::{Command, Stdio};
use std::{
    io,
    path::PathBuf,
    process::Child,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

#[cfg(any(unix, windows))]
pub use self::ipc::MpvIpcTracker;
pub use self::{
    http::{MpcHcProbe, VlcProbe, parse_mpc_variables, parse_vlc_status},
    template::{TemplateError, expand_template, split_command_line},
};
use crate::media::MediaSource;

pub const SYNC_PROMPT_THRESHOLD: f64 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExternalProgress {
    pub position: Duration,
    pub duration: Option<Duration>,
    pub paused: bool,
    pub ended: bool,
}

impl ExternalProgress {
    pub fn fraction(&self) -> Option<f64> {
        let duration = self.duration?.as_secs_f64();
        (duration > 0.0).then(|| (self.position.as_secs_f64() / duration).clamp(0.0, 1.0))
    }

    pub fn past_sync_threshold(&self) -> bool {
        self.fraction()
            .is_some_and(|fraction| fraction >= SYNC_PROMPT_THRESHOLD)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExternalPlayerError {
    #[error("starting {program} failed: {source}")]
    Spawn { program: PathBuf, source: io::Error },
    #[error("connecting to the player's IPC socket failed: {0}")]
    IpcConnect(io::Error),
    #[error("talking to the player's IPC socket failed: {0}")]
    IpcIo(io::Error),
    #[error("the player's status JSON is malformed: {0}")]
    StatusJson(serde_json::Error),
    #[error("talking to the player's web interface failed: {0}")]
    HttpIo(io::Error),
    #[error("the player's web interface answered with status {0}")]
    HttpStatus(u16),
    #[error("the player's web interface sent a malformed response")]
    HttpMalformed,
    #[error("the player's status could not be parsed")]
    StatusMalformed,
    #[error("the command template is invalid: {0}")]
    Template(#[from] TemplateError),
    #[error("{0} is not available on this platform")]
    Unsupported(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExternalPlayerKind {
    Mpv {
        program: PathBuf,
        extra_args: Vec<String>,
    },
    Iina {
        program: PathBuf,
    },
    Vlc {
        program: PathBuf,
        port: u16,
        password: String,
    },
    MpcHc {
        program: PathBuf,
        port: u16,
    },
    Template {
        command_line: String,
    },
}

pub enum ProgressSource {
    #[cfg(any(unix, windows))]
    MpvIpc(MpvIpcTracker),
    Vlc(VlcProbe),
    MpcHc(MpcHcProbe),
    None,
}

pub struct ExternalPlayback {
    pub child: Child,
    pub progress: ProgressSource,
}

static NEXT_SOCKET: AtomicU64 = AtomicU64::new(1);

pub fn ipc_socket_path() -> PathBuf {
    let identity = format!(
        "akaru-mpv-{}-{}",
        std::process::id(),
        NEXT_SOCKET.fetch_add(1, Ordering::Relaxed)
    );

    #[cfg(windows)]
    return PathBuf::from(format!(r"\\.\pipe\{identity}"));

    #[cfg(not(windows))]
    akaru_core::runtime_directory().join(format!("{identity}.sock"))
}

#[cfg(not(target_os = "ios"))]
fn start_seconds(media: &MediaSource) -> Option<String> {
    media
        .start
        .map(|start| format!("{:.3}", start.as_secs_f64()))
}

#[cfg(not(target_os = "ios"))]
fn spawn(program: &PathBuf, args: Vec<String>) -> Result<Child, ExternalPlayerError> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| ExternalPlayerError::Spawn {
            program: program.clone(),
            source,
        })
}

#[cfg(not(target_os = "ios"))]
fn mpv_style_args(media: &MediaSource, ipc_flag: &str, socket: &std::path::Path) -> Vec<String> {
    let mut args = vec![format!("{ipc_flag}={}", socket.display())];

    if let Some(start) = start_seconds(media) {
        args.push(format!("--start={start}"));
    }
    if let Some(title) = &media.title {
        args.push(format!("--force-media-title={title}"));
    }
    for (name, value) in &media.http_headers {
        args.push(format!("--http-header-fields-append={name}: {value}"));
    }
    args
}

#[cfg(target_os = "ios")]
pub fn launch(
    _kind: &ExternalPlayerKind,
    _media: &MediaSource,
) -> Result<ExternalPlayback, ExternalPlayerError> {
    Err(ExternalPlayerError::Unsupported("external players"))
}

#[cfg(not(target_os = "ios"))]
pub fn launch(
    kind: &ExternalPlayerKind,
    media: &MediaSource,
) -> Result<ExternalPlayback, ExternalPlayerError> {
    match kind {
        ExternalPlayerKind::Mpv {
            program,
            extra_args,
        } => {
            let socket = ipc_socket_path();
            let mut args = mpv_style_args(media, "--input-ipc-server", &socket);

            args.push("--hwdec=auto-safe".into());
            #[cfg(windows)]
            args.extend(["--gpu-api=d3d11".into(), "--gpu-context=d3d11".into()]);

            args.extend(extra_args.iter().cloned());
            args.push("--".into());
            args.push(media.uri.clone());

            start_mpv(program, args, socket)
        }
        ExternalPlayerKind::Iina { program } => {
            let socket = ipc_socket_path();
            let mut args = mpv_style_args(media, "--mpv-input-ipc-server", &socket);

            args.push("--no-stdin".into());
            args.push(media.uri.clone());

            start_mpv(program, args, socket)
        }
        ExternalPlayerKind::Vlc {
            program,
            port,
            password,
        } => {
            let mut args = vec![
                "--extraintf=http".to_owned(),
                "--http-host=127.0.0.1".to_owned(),
                format!("--http-port={port}"),
                format!("--http-password={password}"),
            ];

            if let Some(start) = start_seconds(media) {
                args.push(format!("--start-time={start}"));
            }
            args.push(media.uri.clone());

            let child = spawn(program, args)?;
            Ok(ExternalPlayback {
                child,
                progress: ProgressSource::Vlc(VlcProbe::new(*port, password.clone())),
            })
        }
        ExternalPlayerKind::MpcHc { program, port } => {
            let mut args = vec![media.uri.clone(), "/play".to_owned()];

            if let Some(start) = media.start {
                args.push("/start".into());
                args.push(start.as_millis().to_string());
            }

            let child = spawn(program, args)?;
            Ok(ExternalPlayback {
                child,
                progress: ProgressSource::MpcHc(MpcHcProbe::new(*port)),
            })
        }
        ExternalPlayerKind::Template { command_line } => {
            let argv = expand_template(command_line, media)?;
            let (program, args) = argv.split_first().ok_or(TemplateError::Empty)?;

            let child = spawn(&PathBuf::from(program), args.to_vec())?;
            Ok(ExternalPlayback {
                child,
                progress: ProgressSource::None,
            })
        }
    }
}

#[cfg(not(target_os = "ios"))]
fn start_mpv(
    program: &PathBuf,
    args: Vec<String>,
    socket: PathBuf,
) -> Result<ExternalPlayback, ExternalPlayerError> {
    let mut child = spawn(program, args)?;

    match ipc_progress(socket) {
        Ok(progress) => Ok(ExternalPlayback { child, progress }),
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();

            Err(error)
        }
    }
}

#[cfg(all(not(target_os = "ios"), any(unix, windows)))]
fn ipc_progress(socket: PathBuf) -> Result<ProgressSource, ExternalPlayerError> {
    Ok(ProgressSource::MpvIpc(MpvIpcTracker::connect(
        socket,
        Duration::from_secs(10),
    )?))
}

#[cfg(not(any(target_os = "ios", unix, windows)))]
fn ipc_progress(_socket: PathBuf) -> Result<ProgressSource, ExternalPlayerError> {
    Err(ExternalPlayerError::Unsupported("mpv JSON IPC"))
}
