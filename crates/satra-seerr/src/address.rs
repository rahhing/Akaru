use std::net::IpAddr;

use url::{Host, Url};

use crate::SeerrError;

const DEFAULT_PORT: u16 = 5055;
const LOCAL_SUFFIXES: [&str; 4] = [".local", ".lan", ".home.arpa", ".internal"];

pub fn candidates(input: &str) -> Result<Vec<Url>, SeerrError> {
    let trimmed = input.trim().trim_end_matches('/');

    if trimmed.is_empty() {
        return Err(SeerrError::InvalidAddress {
            input: input.to_owned(),
        });
    }

    let urls = if trimmed.contains("://") {
        vec![parse(trimmed, input)?]
    } else {
        let mut urls = vec![
            parse(&format!("https://{trimmed}"), input)?,
            parse(&format!("http://{trimmed}"), input)?,
        ];

        let explicit_port = urls[0].port().is_some();

        if !explicit_port {
            let mut on_default = urls[1].clone();

            let _ = on_default.set_port(Some(DEFAULT_PORT));

            urls.push(on_default);
        }

        urls
    };

    let refusal = urls.iter().find_map(|url| permits(url).err());
    let permitted = urls
        .into_iter()
        .filter(|url| permits(url).is_ok())
        .collect::<Vec<_>>();

    match refusal {
        Some(refusal) if permitted.is_empty() => Err(refusal),
        _ => Ok(permitted),
    }
}

pub fn permits(url: &Url) -> Result<(), SeerrError> {
    match url.scheme() {
        "https" => Ok(()),
        "http" if is_local(url) => Ok(()),
        "http" => Err(SeerrError::CleartextToPublicHost {
            host: url.host_str().unwrap_or_default().to_owned(),
        }),
        scheme => Err(SeerrError::UnsupportedScheme {
            scheme: scheme.to_owned(),
        }),
    }
}

pub fn api(base: &Url, path: &str) -> Url {
    let mut url = base.clone();
    let prefix = base.path().trim_end_matches('/');

    url.set_path(&format!("{prefix}/api/v1/{}", path.trim_start_matches('/')));
    url.set_query(None);
    url
}

fn parse(text: &str, input: &str) -> Result<Url, SeerrError> {
    let mut url = Url::parse(text).map_err(|_| SeerrError::InvalidAddress {
        input: input.to_owned(),
    })?;

    if url.host_str().is_none_or(str::is_empty) || !url.username().is_empty() {
        return Err(SeerrError::InvalidAddress {
            input: input.to_owned(),
        });
    }

    let path = url.path().trim_end_matches('/').to_owned();

    url.set_path(&path);
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

fn is_local(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(address)) => is_private(IpAddr::V4(address)),
        Some(Host::Ipv6(address)) => is_private(IpAddr::V6(address)),
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();

            name == "localhost"
                || !name.contains('.')
                || LOCAL_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
        }
        None => false,
    }
}

fn is_private(address: IpAddr) -> bool {
    !satra_net::is_public_address(address)
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::{api, candidates, permits};
    use crate::SeerrError;

    #[test]
    fn a_bare_host_tries_https_then_http_then_the_default_port() {
        let urls = candidates(" seerr.lan/ ").unwrap();

        assert_eq!(
            urls.iter().map(Url::as_str).collect::<Vec<_>>(),
            [
                "https://seerr.lan/",
                "http://seerr.lan/",
                "http://seerr.lan:5055/"
            ]
        );
    }

    #[test]
    fn a_public_host_is_only_tried_over_https() {
        let urls = candidates("requests.example.com").unwrap();

        assert_eq!(
            urls.iter().map(Url::as_str).collect::<Vec<_>>(),
            ["https://requests.example.com/"]
        );
        assert!(matches!(
            candidates("http://requests.example.com"),
            Err(SeerrError::CleartextToPublicHost { .. })
        ));
    }

    #[test]
    fn private_addresses_may_use_http() {
        assert!(permits(&Url::parse("http://192.168.1.20:5055").unwrap()).is_ok());
        assert!(permits(&Url::parse("http://[::1]:5055").unwrap()).is_ok());
        assert!(permits(&Url::parse("http://nas:5055").unwrap()).is_ok());
        assert!(permits(&Url::parse("http://8.8.8.8").unwrap()).is_err());
    }

    #[test]
    fn credentials_in_the_address_are_refused() {
        assert!(matches!(
            candidates("https://user:pass@seerr.lan"),
            Err(SeerrError::InvalidAddress { .. })
        ));
    }

    #[test]
    fn api_paths_keep_a_sub_path() {
        let base = Url::parse("https://example.com/seerr").unwrap();

        assert_eq!(
            api(&base, "auth/me").as_str(),
            "https://example.com/seerr/api/v1/auth/me"
        );
    }
}
