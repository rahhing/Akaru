use std::net::IpAddr;

use url::Url;

pub const fn is_closed_off() -> bool {
    false
}

pub const fn place_of(url: Url) -> Url {
    url
}

pub(crate) const fn outside(url: Url) -> Url {
    url
}

pub(crate) const fn permits(_address: IpAddr) -> Option<bool> {
    None
}
