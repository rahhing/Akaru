use std::{net::IpAddr, sync::OnceLock};

use url::{Host, Url};

static STAGE: OnceLock<Stage> = OnceLock::new();

struct Stage {
    base: Url,
    address: IpAddr,
}

#[derive(Debug, thiserror::Error)]
pub enum StageError {
    #[error("the made-up services need an http address with a number, not {0}")]
    Address(Url),
    #[error("the made-up services were chosen before")]
    Chosen,
}

pub fn send_everything_to(base: Url) -> Result<(), StageError> {
    let address = match base.host() {
        Some(Host::Ipv4(address)) if base.scheme() == "http" => IpAddr::V4(address),
        Some(Host::Ipv6(address)) if base.scheme() == "http" => IpAddr::V6(address),
        _ => return Err(StageError::Address(base)),
    };

    STAGE
        .set(Stage { base, address })
        .map_err(|_| StageError::Chosen)
}

pub fn is_closed_off() -> bool {
    STAGE.get().is_some()
}

pub fn place_of(url: Url) -> Url {
    match STAGE.get() {
        Some(stage) => stage.place_of(url),
        None => url,
    }
}

pub fn address_of(url: Url) -> Url {
    match STAGE.get() {
        Some(stage) => stage.address_of(url),
        None => url,
    }
}

pub(crate) fn permits(address: IpAddr) -> Option<bool> {
    STAGE.get().map(|stage| stage.permits(address))
}

impl Stage {
    fn permits(&self, address: IpAddr) -> bool {
        address.is_loopback() || address == self.address
    }

    fn prefix(&self) -> &str {
        self.base.as_str().trim_end_matches('/')
    }

    fn place_of(&self, url: Url) -> Url {
        let near = match url.host() {
            Some(Host::Ipv4(address)) => self.permits(address.into()),
            Some(Host::Ipv6(address)) => self.permits(address.into()),
            Some(Host::Domain(_)) => false,
            None => true,
        };
        let Some((_, place)) = url.as_str().split_once("://") else {
            return url;
        };

        if near {
            return url;
        }

        Url::parse(&format!("{}/{place}", self.prefix())).unwrap_or(url)
    }

    fn address_of(&self, url: Url) -> Url {
        let place = url
            .as_str()
            .strip_prefix(self.prefix())
            .and_then(|rest| rest.strip_prefix('/'))
            .filter(|rest| {
                rest.split(['/', '?', '#'])
                    .next()
                    .is_some_and(|host| host.contains('.'))
            });

        place
            .and_then(|place| Url::parse(&format!("https://{place}")).ok())
            .unwrap_or(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage() -> Stage {
        Stage {
            base: Url::parse("http://192.168.1.20:4700").unwrap(),
            address: "192.168.1.20".parse().unwrap(),
        }
    }

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn every_outside_address_becomes_a_place_on_the_stage() {
        let stage = stage();

        for (outside, place) in [
            (
                "https://graphql.anilist.co/",
                "http://192.168.1.20:4700/graphql.anilist.co/",
            ),
            (
                "https://plex.tv/api/v2/pins?strong=true",
                "http://192.168.1.20:4700/plex.tv/api/v2/pins?strong=true",
            ),
            (
                "https://app.plex.tv/auth#?code=ABCD",
                "http://192.168.1.20:4700/app.plex.tv/auth#?code=ABCD",
            ),
        ] {
            assert_eq!(stage.place_of(url(outside)).as_str(), place);
            assert_eq!(stage.address_of(url(place)).as_str(), outside);
        }
    }

    #[test]
    fn the_stage_and_this_computer_keep_their_addresses() {
        let stage = stage();

        for near in [
            "http://192.168.1.20:4700/tracker/announce",
            "http://127.0.0.1:9000/file.mkv",
        ] {
            assert_eq!(stage.place_of(url(near)).as_str(), near);
            assert_eq!(stage.address_of(url(near)).as_str(), near);
        }
    }

    #[test]
    fn nothing_else_may_be_reached() {
        let stage = stage();

        for (address, allowed) in [
            ("127.0.0.1", true),
            ("192.168.1.20", true),
            ("192.168.1.21", false),
            ("1.1.1.1", false),
        ] {
            assert_eq!(stage.permits(address.parse().unwrap()), allowed);
        }
    }
}
