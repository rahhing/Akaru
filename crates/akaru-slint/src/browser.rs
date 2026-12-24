#[cfg(not(any(mobile, test)))]
use std::process::{Command, ExitStatus};

use url::Url;

#[derive(Debug, thiserror::Error)]
pub enum BrowserError {
    #[error("that link can’t be opened in a browser")]
    InvalidLink,
    #[cfg(not(any(mobile, test)))]
    #[error("your browser didn’t open")]
    Open(#[source] std::io::Error),
    #[cfg(not(any(mobile, test)))]
    #[error("your browser couldn’t open the link")]
    Exit(ExitStatus),
    #[cfg(mobile)]
    #[error("your browser didn’t open")]
    Platform(#[from] slint::PlatformError),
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
                "Your browser didn’t open, so Akaru copied the {what}. Paste it into your browser to continue."
            )),
        }
    }
}

type Launch = fn(&Url) -> Result<(), BrowserError>;

pub fn open(url: &str) -> Result<Opened, BrowserError> {
    open_through(launch, url)
}

pub fn open_sign_in(url: &str) -> Result<Opened, BrowserError> {
    open_through(launch_sign_in, url)
}

pub fn close_sign_in() {
    #[cfg(all(target_os = "ios", not(test)))]
    let _closed = crate::mobile::close_sign_in();
}

fn open_through(launch: Launch, url: &str) -> Result<Opened, BrowserError> {
    let url = web_link(url)?;

    match launch(&url) {
        Ok(()) => Ok(Opened::Browser),
        Err(error) => match copy(url.as_str()) {
            Ok(()) => Ok(Opened::Copied),
            Err(_) => Err(error),
        },
    }
}

fn web_link(address: &str) -> Result<Url, BrowserError> {
    if address.chars().any(char::is_control) {
        return Err(BrowserError::InvalidLink);
    }

    let url = Url::parse(address).map_err(|_| BrowserError::InvalidLink)?;

    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(BrowserError::InvalidLink);
    }
    Ok(url)
}

#[cfg(test)]
pub static OPENED: parking_lot::Mutex<Vec<String>> = parking_lot::Mutex::new(Vec::new());

#[cfg(test)]
fn launch(url: &Url) -> Result<(), BrowserError> {
    OPENED.lock().push(url.to_string());

    Ok(())
}

#[cfg(all(mobile, not(test)))]
fn launch(url: &Url) -> Result<(), BrowserError> {
    let place = akaru_net::place_of(url.clone());

    Ok(crate::mobile::open_link(place.as_str())?)
}

#[cfg(all(mobile, not(test)))]
fn launch_sign_in(url: &Url) -> Result<(), BrowserError> {
    let place = akaru_net::place_of(url.clone());

    Ok(crate::mobile::open_sign_in(place.as_str())?)
}

#[cfg(any(not(mobile), test))]
fn launch_sign_in(url: &Url) -> Result<(), BrowserError> {
    launch(url)
}

#[cfg(not(any(mobile, test)))]
fn launch(url: &Url) -> Result<(), BrowserError> {
    let status = launcher(url.as_str())
        .status()
        .map_err(BrowserError::Open)?;

    if status.success() {
        Ok(())
    } else {
        Err(BrowserError::Exit(status))
    }
}

#[cfg(all(target_os = "macos", not(test)))]
fn launcher(url: &str) -> Command {
    let mut command = Command::new("/usr/bin/open");

    command.arg(url);
    command
}

#[cfg(all(target_os = "windows", not(test)))]
fn launcher(url: &str) -> Command {
    let mut command = Command::new("rundll32");

    command.arg("url.dll,FileProtocolHandler").arg(url);
    command
}

#[cfg(not(any(mobile, test, target_os = "macos", target_os = "windows")))]
fn launcher(url: &str) -> Command {
    let mut command = Command::new("xdg-open");

    command.arg(url);
    command
}

#[cfg(not(mobile))]
fn copy(url: &str) -> Result<(), arboard::Error> {
    arboard::Clipboard::new()?.set_text(url)
}

#[cfg(mobile)]
fn copy(url: &str) -> Result<(), slint::PlatformError> {
    crate::mobile::copy(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_links_preserve_provider_auth_and_local_addresses() {
        let auth = "https://example.test/sign-in?flow=demo#account";

        assert_eq!(web_link(auth).unwrap().as_str(), auth);
        assert!(web_link("http://localhost:9000/sign-in").is_ok());
    }

    #[test]
    fn launcher_rejects_non_web_and_credential_links_without_exposing_input() {
        for address in [
            "mailto:example@example.test",
            "https://user:example@example.test/",
            "https://example.test/\n",
            "not a link",
        ] {
            let error = web_link(address).unwrap_err();

            assert!(matches!(error, BrowserError::InvalidLink));
            assert!(!error.to_string().contains(address));
        }
    }
}
