use std::{
    collections::VecDeque,
    io,
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use futures_util::{StreamExt, stream::FuturesUnordered};
use tokio::{
    net::TcpStream,
    time::{Instant, sleep_until},
};

pub const RESOLUTION_DELAY: Duration = Duration::from_millis(50);
pub const CONNECTION_STAGGER: Duration = Duration::from_millis(250);

pub async fn connect(
    ipv6: impl Future<Output = io::Result<Vec<SocketAddr>>>,
    ipv4: impl Future<Output = io::Result<Vec<SocketAddr>>>,
) -> io::Result<TcpStream> {
    race(ipv6, ipv4, TcpStream::connect).await
}

async fn race<T, F: Future<Output = io::Result<T>>>(
    ipv6: impl Future<Output = io::Result<Vec<SocketAddr>>>,
    ipv4: impl Future<Output = io::Result<Vec<SocketAddr>>>,
    dial: impl Fn(SocketAddr) -> F,
) -> io::Result<T> {
    tokio::pin!(ipv6, ipv4);

    let mut v6 = VecDeque::new();
    let mut v4 = VecDeque::new();
    let mut v6_pending = true;
    let mut v4_pending = true;
    let mut prefer_v6 = true;
    let mut ipv4_grace = None;
    let mut first_dial_error = None;
    let mut dns_error = None;
    let mut attempts = FuturesUnordered::new();
    let mut next_launch = Instant::now();

    while v6_pending || v4_pending || !v6.is_empty() || !v4.is_empty() || !attempts.is_empty() {
        let v4_due = if v6_pending {
            ipv4_grace.unwrap_or(next_launch).max(next_launch)
        } else {
            next_launch
        };
        let launch = if v6.is_empty() { v4_due } else { next_launch };

        tokio::select! {
            biased;

            result = &mut ipv6, if v6_pending => {
                v6_pending = false;
                match result {
                    Ok(addresses) => v6.extend(addresses),
                    Err(error) => { dns_error.get_or_insert(error); }
                }
            },
            result = &mut ipv4, if v4_pending => {
                v4_pending = false;
                ipv4_grace = Some(Instant::now() + RESOLUTION_DELAY);

                match result {
                    Ok(addresses) => v4.extend(addresses),
                    Err(error) => { dns_error.get_or_insert(error); }
                }
            },
            result = attempts.next(), if !attempts.is_empty() => {
                match result {
                    Some(Ok(stream)) => return Ok(stream),
                    Some(Err(error)) => {
                        first_dial_error.get_or_insert(error);
                        next_launch = Instant::now();
                    },
                    None => {}
                }
            },
            () = sleep_until(launch), if !v6.is_empty() || !v4.is_empty() => {
                let address = if prefer_v6 {
                    v6.pop_front().or_else(|| v4.pop_front())
                } else {
                    v4.pop_front().or_else(|| v6.pop_front())
                };

                if let Some(address) = address {
                    prefer_v6 = address.is_ipv4();
                    next_launch = Instant::now() + CONNECTION_STAGGER;
                    attempts.push(dial(address));
                }
            }
        }
    }

    Err(first_dial_error
        .or(dns_error)
        .unwrap_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no resolved endpoint address")))
}

pub async fn connect_host(host: &str, port: u16) -> io::Result<TcpStream> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return TcpStream::connect(SocketAddr::new(ip, port)).await;
    }

    let (ipv6, ipv4): (Vec<_>, Vec<_>) = tokio::net::lookup_host((host, port))
        .await?
        .partition(SocketAddr::is_ipv6);

    connect(std::future::ready(Ok(ipv6)), std::future::ready(Ok(ipv4))).await
}

#[cfg(test)]
mod tests {
    use std::{
        future::{pending, ready},
        io,
        net::SocketAddr,
        time::Duration,
    };

    use tokio::time::{Instant, sleep};

    use super::{CONNECTION_STAGGER, RESOLUTION_DELAY, race};

    const V4: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 80);
    const V6: SocketAddr = SocketAddr::new(std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST), 80);

    #[tokio::test(start_paused = true)]
    async fn ipv4_waits_briefly_for_ipv6() {
        let now = Instant::now();
        let found = race(pending(), ready(Ok(vec![V4])), |address| ready(Ok(address)))
            .await
            .unwrap();

        assert_eq!(found, V4);
        assert_eq!(now.elapsed(), RESOLUTION_DELAY);
    }

    #[tokio::test(start_paused = true)]
    async fn ipv6_does_not_wait_for_ipv4_and_can_arrive_during_grace() {
        let now = Instant::now();
        let v6 = async {
            sleep(Duration::from_millis(20)).await;
            Ok(vec![V6])
        };
        let found = race(v6, ready(Ok(vec![V4])), |address| ready(Ok(address)))
            .await
            .unwrap();

        assert_eq!(found, V6);
        assert_eq!(now.elapsed(), Duration::from_millis(20));

        let found = race(ready(Ok(vec![V6])), pending(), |address| ready(Ok(address)))
            .await
            .unwrap();

        assert_eq!(found, V6);
    }

    #[tokio::test(start_paused = true)]
    async fn slow_attempt_is_staggered_and_immediate_failure_releases_next_attempt() {
        let start = Instant::now();
        let dial = async |address| {
            if address == V6 {
                pending::<()>().await;
            }

            Ok(address)
        };

        assert_eq!(
            race(ready(Ok(vec![V6])), ready(Ok(vec![V4])), dial)
                .await
                .unwrap(),
            V4
        );
        assert_eq!(start.elapsed(), CONNECTION_STAGGER);

        let start = Instant::now();
        let dial = |address| {
            ready(if address == V6 {
                Err(io::ErrorKind::ConnectionRefused.into())
            } else {
                Ok(address)
            })
        };

        assert_eq!(
            race(ready(Ok(vec![V6])), ready(Ok(vec![V4])), dial)
                .await
                .unwrap(),
            V4
        );
        assert_eq!(start.elapsed(), Duration::ZERO);
    }
}
