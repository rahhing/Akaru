use std::{io, path::PathBuf, time::Duration};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    time,
};

const HEADER_LENGTH: usize = 8;
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_FRAME_LENGTH: u32 = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opcode {
    Handshake,
    Frame,
    Close,
    Ping,
    Pong,
}

impl Opcode {
    fn code(self) -> u32 {
        match self {
            Self::Handshake => 0,
            Self::Frame => 1,
            Self::Close => 2,
            Self::Ping => 3,
            Self::Pong => 4,
        }
    }

    fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            0 => Self::Handshake,
            1 => Self::Frame,
            2 => Self::Close,
            3 => Self::Ping,
            4 => Self::Pong,
            _ => return None,
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    #[error("the Discord connection failed")]
    Io(#[from] io::Error),
    #[error("Discord sent an unknown opcode {0}")]
    UnknownOpcode(u32),
    #[error("Discord sent a frame of {0} bytes")]
    FrameTooLarge(u32),
    #[error("Discord sent a frame that is not JSON")]
    Json(#[from] serde_json::Error),
    #[error("Discord closed the connection: {0}")]
    Closed(String),
    #[error("Discord rejected the activity: {0}")]
    Rejected(String),
    #[error("Discord did not answer within {0:?}")]
    TimedOut(Duration),
}

pub trait Transport: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> Transport for T {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Endpoint {
    Socket(PathBuf),
    Pipe(String),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(crate) enum EndpointId {
    #[cfg(unix)]
    Socket(u64, u64),
    #[cfg(windows)]
    Pipe(String),
}

impl Endpoint {
    pub(crate) fn identity(&self) -> Option<EndpointId> {
        match self {
            #[cfg(unix)]
            Self::Socket(path) => {
                use std::os::unix::fs::{FileTypeExt, MetadataExt};

                let metadata = path.metadata().ok()?;

                metadata
                    .file_type()
                    .is_socket()
                    .then(|| EndpointId::Socket(metadata.dev(), metadata.ino()))
            }
            #[cfg(windows)]
            Self::Pipe(name) => Some(EndpointId::Pipe(name.to_ascii_lowercase())),
            _ => None,
        }
    }

    pub fn discover() -> Vec<Self> {
        discovered()
    }

    async fn connect(&self) -> io::Result<Box<dyn Transport>> {
        match self {
            #[cfg(unix)]
            Self::Socket(path) => Ok(Box::new(tokio::net::UnixStream::connect(path).await?)),
            #[cfg(windows)]
            Self::Pipe(name) => Ok(Box::new(
                tokio::net::windows::named_pipe::ClientOptions::new().open(name)?,
            )),
            _ => Err(io::ErrorKind::Unsupported.into()),
        }
    }
}

#[cfg(unix)]
fn discovered() -> Vec<Endpoint> {
    let mut directories = Vec::new();

    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
        directories.extend([
            runtime.join("app/com.discordapp.Discord"),
            runtime.join("app/com.discordapp.DiscordCanary"),
            runtime.join("app/dev.vencord.Vesktop"),
            runtime.join("snap.discord"),
            runtime.join("snap.discord-canary"),
            runtime.join(".flatpak/com.discordapp.Discord/xdg-run"),
            runtime.join(".flatpak/dev.vencord.Vesktop/xdg-run"),
            runtime,
        ]);
    }

    for name in ["TMPDIR", "TMP", "TEMP"] {
        if let Some(directory) = std::env::var_os(name) {
            directories.push(PathBuf::from(directory));
        }
    }

    directories.push(PathBuf::from("/tmp"));

    directories
        .iter()
        .flat_map(|directory| {
            (0..10)
                .map(move |index| Endpoint::Socket(directory.join(format!("discord-ipc-{index}"))))
        })
        .collect()
}

#[cfg(windows)]
fn discovered() -> Vec<Endpoint> {
    (0..10)
        .map(|index| Endpoint::Pipe(format!(r"\\.\pipe\discord-ipc-{index}")))
        .collect()
}

#[cfg(not(any(unix, windows)))]
fn discovered() -> Vec<Endpoint> {
    Vec::new()
}

pub struct Connection {
    transport: BufReader<Box<dyn Transport>>,
    nonce: u64,
}

impl Connection {
    pub async fn open(endpoint: &Endpoint, client_id: &str) -> Result<Self, IpcError> {
        let mut connection = Self {
            transport: BufReader::new(endpoint.connect().await?),
            nonce: 0,
        };

        connection.handshake(client_id).await?;
        Ok(connection)
    }

    pub(crate) async fn readable(&mut self) -> io::Result<()> {
        self.transport.fill_buf().await.map(|_| ())
    }

    pub(crate) async fn handle_event(&mut self) -> Result<(), IpcError> {
        let (opcode, payload) = self.read().await?;

        match opcode {
            Opcode::Ping => self.write(Opcode::Pong, &payload).await,
            Opcode::Close => Err(IpcError::Closed(message(&payload))),
            _ => Ok(()),
        }
    }

    async fn handshake(&mut self, client_id: &str) -> Result<(), IpcError> {
        self.write(
            Opcode::Handshake,
            &json!({ "v": 1, "client_id": client_id }),
        )
        .await?;

        loop {
            let (opcode, payload) = self.read().await?;

            match opcode {
                Opcode::Frame if payload["evt"] == "READY" => return Ok(()),
                Opcode::Ping => self.write(Opcode::Pong, &payload).await?,
                Opcode::Close => return Err(IpcError::Closed(message(&payload))),
                _ => {}
            }
        }
    }

    pub async fn set_activity(&mut self, activity: Option<Value>) -> Result<(), IpcError> {
        self.set_activity_until(activity, std::future::pending())
            .await
    }

    pub(crate) async fn set_activity_until(
        &mut self,
        activity: Option<Value>,
        interrupt: impl Future<Output = ()>,
    ) -> Result<(), IpcError> {
        self.nonce += 1;

        let nonce = self.nonce.to_string();
        let command = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": activity },
            "nonce": nonce,
        });

        self.write(Opcode::Frame, &command).await?;

        let deadline = time::sleep(REPLY_TIMEOUT);

        tokio::pin!(interrupt, deadline);

        loop {
            tokio::select! {
                () = &mut interrupt => return Ok(()),
                () = &mut deadline => return Err(IpcError::TimedOut(REPLY_TIMEOUT)),
                ready = self.readable() => ready?,
            }

            let (opcode, payload) = self.read().await?;

            match opcode {
                Opcode::Frame if payload["nonce"] == nonce.as_str() => {
                    return if payload["evt"] == "ERROR" {
                        Err(IpcError::Rejected(message(&payload["data"])))
                    } else {
                        Ok(())
                    };
                }
                Opcode::Ping => self.write(Opcode::Pong, &payload).await?,
                Opcode::Close => return Err(IpcError::Closed(message(&payload))),
                _ => {}
            }
        }
    }

    async fn write(&mut self, opcode: Opcode, payload: &Value) -> Result<(), IpcError> {
        time::timeout(
            REPLY_TIMEOUT,
            write_frame(&mut self.transport, opcode, payload),
        )
        .await
        .map_err(|_| IpcError::TimedOut(REPLY_TIMEOUT))?
    }

    async fn read(&mut self) -> Result<(Opcode, Value), IpcError> {
        time::timeout(REPLY_TIMEOUT, read_frame(&mut self.transport))
            .await
            .map_err(|_| IpcError::TimedOut(REPLY_TIMEOUT))?
    }
}

pub async fn read_frame(
    reader: &mut (impl AsyncRead + Unpin),
) -> Result<(Opcode, Value), IpcError> {
    let mut header = [0; HEADER_LENGTH];

    reader.read_exact(&mut header).await?;

    let [a, b, c, d, e, f, g, h] = header;

    let code = u32::from_le_bytes([a, b, c, d]);
    let length = u32::from_le_bytes([e, f, g, h]);
    let opcode = Opcode::from_code(code).ok_or(IpcError::UnknownOpcode(code))?;

    if length > MAX_FRAME_LENGTH {
        return Err(IpcError::FrameTooLarge(length));
    }

    let mut body = vec![0; length as usize];

    reader.read_exact(&mut body).await?;

    Ok((opcode, serde_json::from_slice(&body)?))
}

pub async fn write_frame(
    writer: &mut (impl AsyncWrite + Unpin),
    opcode: Opcode,
    payload: &Value,
) -> Result<(), IpcError> {
    let body = serde_json::to_vec(payload)?;
    let length = u32::try_from(body.len()).map_err(|_| IpcError::FrameTooLarge(u32::MAX))?;
    let mut frame = Vec::with_capacity(HEADER_LENGTH + body.len());

    frame.extend_from_slice(&opcode.code().to_le_bytes());
    frame.extend_from_slice(&length.to_le_bytes());
    frame.extend_from_slice(&body);
    writer.write_all(&frame).await?;
    writer.flush().await?;

    Ok(())
}

fn message(payload: &Value) -> String {
    payload["message"]
        .as_str()
        .map_or_else(|| payload.to_string(), ToOwned::to_owned)
}
