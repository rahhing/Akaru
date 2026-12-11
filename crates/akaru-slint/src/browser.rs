use std::process::{Command, ExitStatus};

#[derive(Debug, thiserror::Error)]
pub enum BrowserError {
    #[error("could not launch the system browser")]
    Open(#[source] std::io::Error),
    #[error("the system browser rejected the sign-in link")]
    Exit(ExitStatus),
}

pub fn open(url: &str) -> Result<(), BrowserError> {
    let status = Command::new("xdg-open")
        .arg(url)
        .status()
        .map_err(BrowserError::Open)?;

    if status.success() {
        Ok(())
    } else {
        Err(BrowserError::Exit(status))
    }
}
