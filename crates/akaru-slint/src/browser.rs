use std::process::{Command, ExitStatus};

#[derive(Debug, thiserror::Error)]
pub enum BrowserError {
    #[error("could not launch the system browser")]
    Open(#[source] std::io::Error),
    #[error("the system browser rejected the sign-in link")]
    Exit(ExitStatus),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    Browser,
    Copied,
}

impl Opened {
    pub fn notice(self, what: &str) -> Option<String> {
        match self {
            Self::Browser => None,
            Self::Copied => Some(format!(
                "Your browser didn't open, so the {what} was copied to your clipboard. Paste it into your browser to continue."
            )),
        }
    }
}

pub fn open(url: &str) -> Result<Opened, BrowserError> {
    match launch(url) {
        Ok(()) => Ok(Opened::Browser),
        Err(error) => match copy(url) {
            Ok(()) => Ok(Opened::Copied),
            Err(_) => Err(error),
        },
    }
}

fn launch(url: &str) -> Result<(), BrowserError> {
    let status = launcher(url).status().map_err(BrowserError::Open)?;

    if status.success() {
        Ok(())
    } else {
        Err(BrowserError::Exit(status))
    }
}

#[cfg(target_os = "macos")]
fn launcher(url: &str) -> Command {
    let mut command = Command::new("/usr/bin/open");

    command.arg(url);
    command
}

#[cfg(target_os = "windows")]
fn launcher(url: &str) -> Command {
    let mut command = Command::new("rundll32");

    command.arg("url.dll,FileProtocolHandler").arg(url);
    command
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn launcher(url: &str) -> Command {
    let mut command = Command::new("xdg-open");

    command.arg(url);
    command
}

fn copy(url: &str) -> Result<(), arboard::Error> {
    arboard::Clipboard::new()?.set_text(url)
}
