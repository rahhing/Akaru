use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

use crate::stage;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AddressPolicy {
    #[default]
    PublicOnly,
    AllowPrivate,
}

impl AddressPolicy {
    pub fn permits(self, address: IpAddr) -> bool {
        if let Some(near) = stage::permits(address) {
            return near;
        }

        match self {
            Self::PublicOnly => is_public_address(address),
            Self::AllowPrivate => true,
        }
    }
}

pub fn is_public_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();

    let shared_address_space = first == 100 && (64..=127).contains(&second);
    let benchmarking = first == 198 && (second == 18 || second == 19);
    let reserved = first >= 240;
    let protocol_assignments = first == 192 && second == 0 && address.octets()[2] == 0;

    !(address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_unspecified()
        || address.is_broadcast()
        || address.is_documentation()
        || address.is_multicast()
        || shared_address_space
        || benchmarking
        || reserved
        || protocol_assignments
        || first == 0)
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    if let Some(mapped) = address.to_ipv4_mapped() {
        return is_public_v4(mapped);
    }

    let [first, second, third, fourth, fifth, sixth, ..] = address.segments();

    // Preserve IPv6-only networks using the well-known NAT64 prefix, but only
    // for the same underlying IPv4 destinations allowed by the public policy.
    if [first, second, third, fourth, fifth, sixth] == [0x64, 0xff9b, 0, 0, 0, 0] {
        let [.., a, b, c, d] = address.octets();

        return is_public_v4(Ipv4Addr::new(a, b, c, d));
    }

    // IANA global unicast assignments live in 2000::/3. Within it, use a
    // conservative policy for protocol, transition, and documentation space.
    // https://www.iana.org/assignments/iana-ipv6-special-registry
    let global_unicast = first & 0xe000 == 0x2000;
    let protocol_assignments = first == 0x2001 && second & 0xfe00 == 0;
    let documentation =
        (first == 0x2001 && second == 0x0db8) || (first == 0x3fff && second & 0xf000 == 0);
    let transition_or_retired = matches!(first, 0x2002 | 0x3ffe);

    global_unicast && !(protocol_assignments || documentation || transition_or_retired)
}

#[derive(Clone, Debug)]
pub(crate) struct GuardedResolver {
    policy: AddressPolicy,
}

impl GuardedResolver {
    pub(crate) fn new(policy: AddressPolicy) -> Arc<Self> {
        Arc::new(Self { policy })
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ResolveError {
    #[error("lookup of {host} failed: {source}")]
    Lookup {
        host: String,
        source: std::io::Error,
    },
    #[error("{host} resolves only to addresses that extensions may not reach")]
    OnlyBlockedAddresses { host: String },
}

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let policy = self.policy;
        let host = name.as_str().to_owned();

        Box::pin(async move {
            let resolved = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|source| ResolveError::Lookup {
                    host: host.clone(),
                    source,
                })?;
            let permitted: Vec<SocketAddr> = resolved
                .filter(|address| policy.permits(address.ip()))
                .collect();

            if permitted.is_empty() {
                return Err(Box::new(ResolveError::OnlyBlockedAddresses { host }) as _);
            }

            let addresses: Addrs = Box::new(permitted.into_iter());
            Ok(addresses)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::is_public_address;

    fn public(text: &str) -> bool {
        is_public_address(text.parse::<IpAddr>().expect("valid address"))
    }

    #[test]
    fn private_and_special_ranges_are_blocked() {
        for blocked in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.10",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:192.168.0.1",
        ] {
            assert!(!public(blocked), "{blocked} should be blocked");
        }
    }

    #[test]
    fn public_ipv6_classification_handles_special_use_and_translation() {
        for address in [
            "fec0::1",
            "2001:db8::1",
            "3fff:123::1",
            "64:ff9b::192.168.0.1",
        ] {
            assert!(!public(address));
        }

        assert!(public("64:ff9b::1.1.1.1"));
        assert!(public("2606:4700::1111"));
    }

    #[test]
    fn public_addresses_are_allowed() {
        for allowed in ["1.1.1.1", "104.16.0.1", "2606:4700::1111", "::ffff:8.8.8.8"] {
            assert!(public(allowed), "{allowed} should be allowed");
        }
    }
}
