use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::Duration,
};

use serde_json::Value;

use crate::external::{ExternalPlayerError, ExternalProgress};

const HTTP_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_RESPONSE_BYTES: u64 = 1024 * 1024;
const USER_AGENT: &str = concat!("Akaru/", env!("CARGO_PKG_VERSION"));

fn base64(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    let mut output = String::with_capacity(input.len().div_ceil(3) * 4);

    for chunk in input.chunks(3) {
        let bytes = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let triple = u32::from(bytes[0]) << 16 | u32::from(bytes[1]) << 8 | u32::from(bytes[2]);
        for index in 0..4 {
            if index <= chunk.len() {
                output.push(char::from(
                    ALPHABET[(triple >> (18 - 6 * index) & 0x3f) as usize],
                ));
            } else {
                output.push('=');
            }
        }
    }
    output
}

pub(crate) fn local_get(
    port: u16,
    path: &str,
    basic_password: Option<&str>,
) -> Result<String, ExternalPlayerError> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream =
        TcpStream::connect_timeout(&address, HTTP_TIMEOUT).map_err(ExternalPlayerError::HttpIo)?;

    stream
        .set_read_timeout(Some(HTTP_TIMEOUT))
        .map_err(ExternalPlayerError::HttpIo)?;
    stream
        .set_write_timeout(Some(HTTP_TIMEOUT))
        .map_err(ExternalPlayerError::HttpIo)?;

    let mut request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUser-Agent: {USER_AGENT}\r\nConnection: close\r\n"
    );

    if let Some(password) = basic_password {
        request.push_str(&format!(
            "Authorization: Basic {}\r\n",
            base64(format!(":{password}").as_bytes())
        ));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(ExternalPlayerError::HttpIo)?;

    let mut response = Vec::new();

    stream
        .take(MAX_RESPONSE_BYTES)
        .read_to_end(&mut response)
        .map_err(ExternalPlayerError::HttpIo)?;

    let response = String::from_utf8_lossy(&response);
    let (head, body) = response
        .split_once("\r\n\r\n")
        .ok_or(ExternalPlayerError::HttpMalformed)?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or(ExternalPlayerError::HttpMalformed)?;

    if !(200..300).contains(&status) {
        return Err(ExternalPlayerError::HttpStatus(status));
    }

    let chunked = head.lines().any(|line| {
        line.to_ascii_lowercase().starts_with("transfer-encoding:")
            && line.to_ascii_lowercase().contains("chunked")
    });
    Ok(if chunked {
        decode_chunked(body)?
    } else {
        body.to_owned()
    })
}

fn decode_chunked(body: &str) -> Result<String, ExternalPlayerError> {
    let mut output = String::new();
    let mut rest = body;
    loop {
        let (size_line, after) = rest
            .split_once("\r\n")
            .ok_or(ExternalPlayerError::HttpMalformed)?;
        let size =
            usize::from_str_radix(size_line.split(';').next().unwrap_or_default().trim(), 16)
                .map_err(|_| ExternalPlayerError::HttpMalformed)?;

        if size == 0 {
            return Ok(output);
        }

        let chunk = after
            .get(..size)
            .ok_or(ExternalPlayerError::HttpMalformed)?;

        output.push_str(chunk);
        rest = after
            .get(size..)
            .and_then(|tail| tail.strip_prefix("\r\n"))
            .ok_or(ExternalPlayerError::HttpMalformed)?;
    }
}

pub fn parse_vlc_status(body: &str) -> Result<ExternalProgress, ExternalPlayerError> {
    let status: Value = serde_json::from_str(body).map_err(ExternalPlayerError::StatusJson)?;
    let position = status
        .get("time")
        .and_then(Value::as_f64)
        .ok_or(ExternalPlayerError::StatusMalformed)?;
    let length = status
        .get("length")
        .and_then(Value::as_f64)
        .filter(|length| *length > 0.0);
    let state = status
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Ok(ExternalProgress {
        position: Duration::from_secs_f64(position.max(0.0)),
        duration: length.map(Duration::from_secs_f64),
        paused: state == "paused",
        ended: state == "stopped",
    })
}

fn tag_value<'a>(html: &'a str, id: &str) -> Option<&'a str> {
    let marker = format!("id=\"{id}\">");
    let start = html.find(&marker)? + marker.len();
    let end = html[start..].find('<')? + start;
    Some(html[start..end].trim())
}

pub fn parse_mpc_variables(html: &str) -> Result<ExternalProgress, ExternalPlayerError> {
    let millis = |id: &str| tag_value(html, id).and_then(|value| value.parse::<u64>().ok());
    let position = millis("position").ok_or(ExternalPlayerError::StatusMalformed)?;
    let duration = millis("duration").filter(|duration| *duration > 0);
    let state = tag_value(html, "state")
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(-1);
    Ok(ExternalProgress {
        position: Duration::from_millis(position),
        duration: duration.map(Duration::from_millis),
        paused: state == 1,
        ended: state == 0,
    })
}

pub struct VlcProbe {
    port: u16,
    password: String,
}

impl VlcProbe {
    pub fn new(port: u16, password: String) -> Self {
        Self { port, password }
    }

    pub fn poll(&self) -> Result<ExternalProgress, ExternalPlayerError> {
        parse_vlc_status(&local_get(
            self.port,
            "/requests/status.json",
            Some(&self.password),
        )?)
    }
}

pub struct MpcHcProbe {
    port: u16,
}

impl MpcHcProbe {
    pub fn new(port: u16) -> Self {
        Self { port }
    }

    pub fn poll(&self) -> Result<ExternalProgress, ExternalPlayerError> {
        parse_mpc_variables(&local_get(self.port, "/variables.html", None)?)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };

    use super::*;

    #[test]
    fn base64_matches_rfc_4648_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn parses_vlc_status() {
        let progress =
            parse_vlc_status(r#"{"time":600,"length":1200,"state":"paused","position":0.5}"#)
                .unwrap();

        assert_eq!(progress.position, Duration::from_secs(600));
        assert_eq!(progress.duration, Some(Duration::from_secs(1200)));
        assert!(progress.paused);
        assert!(!progress.ended);
    }

    #[test]
    fn parses_mpc_variables() {
        let html = r#"<html><body><p id="state">2</p><p id="position">90500</p><p id="duration">1420000</p></body></html>"#;

        let progress = parse_mpc_variables(html).unwrap();

        assert_eq!(progress.position, Duration::from_millis(90_500));
        assert_eq!(progress.duration, Some(Duration::from_secs(1420)));
        assert!(!progress.paused);
    }

    #[test]
    fn vlc_probe_authenticates_and_decodes_chunked_bodies() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());

            loop {
                let mut line = String::new();

                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                request.push(line.trim_end().to_owned());
            }

            let body = r#"{"time":30,"length":60,"state":"playing"}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
                body.len()
            );

            stream.write_all(response.as_bytes()).unwrap();
            request
        });

        let progress = VlcProbe::new(port, "secret".into()).poll().unwrap();
        let request = server.join().unwrap();

        assert_eq!(request[0], "GET /requests/status.json HTTP/1.1");
        assert!(request.contains(&format!("Authorization: Basic {}", base64(b":secret"))));
        assert!(
            request
                .iter()
                .any(|line| line.starts_with("User-Agent: Akaru/"))
        );
        assert_eq!(progress.fraction(), Some(0.5));
    }
}
