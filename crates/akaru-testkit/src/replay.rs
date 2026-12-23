use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc::{self, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde_json::Value;
use tungstenite::{
    Message, accept_hdr,
    handshake::server::{Request, Response},
};
use url::Url;

pub struct Replay {
    pub base: Url,
    worker: JoinHandle<()>,
    done: Sender<()>,
}

impl Replay {
    pub fn start(recording: &str) -> Self {
        Self::listen(recording, "http", |socket| socket)
    }

    pub fn listen<T: Read + Write>(
        recording: &str,
        scheme: &str,
        upgrade: impl Fn(TcpStream) -> T + Send + 'static,
    ) -> Self {
        let steps: Vec<Value> = serde_json::from_str(recording).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = Url::parse(&format!("{scheme}://{}", listener.local_addr().unwrap())).unwrap();

        listener.set_nonblocking(true).unwrap();

        let (done, shutdown) = mpsc::channel();
        let worker = thread::spawn(move || {
            for step in steps {
                let deadline = Instant::now() + Duration::from_secs(8);
                let stream = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline, "missing request {step}");

                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(err) => panic!("{err}"),
                    }
                };

                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                replay(&mut upgrade(stream), &step);
            }

            loop {
                match listener.accept() {
                    Ok((socket, _)) => {
                        socket
                            .set_read_timeout(Some(Duration::from_millis(100)))
                            .unwrap();

                        let mut line = String::new();
                        if BufReader::new(socket).read_line(&mut line).is_ok() && !line.is_empty() {
                            panic!("unexpected extra request");
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(err) => panic!("{err}"),
                }
                if !matches!(shutdown.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                    break;
                }
                thread::sleep(Duration::from_millis(2));
            }
        });

        Self { base, worker, done }
    }

    pub fn finish(self) {
        let _ = self.done.send(());

        self.worker.join().unwrap();
    }
}

fn replay(stream: &mut (impl Read + Write), step: &Value) {
    if step["socket"].is_array() {
        replay_socket(stream, step);
        return;
    }

    let mut input = BufReader::new(&mut *stream);
    let mut line = String::new();

    input.read_line(&mut line).unwrap();

    let mut words = line.split_whitespace();

    let method = words.next().unwrap().to_owned();
    let target = Url::parse(&format!("https://example.com{}", words.next().unwrap())).unwrap();
    let mut headers = std::collections::BTreeMap::new();

    loop {
        line.clear();
        input.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }

        let (key, value) = line.split_once(':').unwrap();

        headers.insert(key.to_ascii_lowercase(), value.trim().to_owned());
    }

    assert_eq!(method, step["method"].as_str().unwrap(), "{step}");
    assert_eq!(target.path(), step["path"].as_str().unwrap(), "{step}");

    if let Some(expected) = step["query"].as_object() {
        for (key, value) in expected {
            assert!(
                target.query_pairs().any(|(actual_key, actual_value)| {
                    actual_key == key.as_str() && actual_value == value.as_str().unwrap()
                }),
                "missing query pair {key}={value} in {target}"
            );
        }
    }

    for key in step["query_absent"].as_array().into_iter().flatten() {
        assert!(
            !target
                .query_pairs()
                .any(|(actual, _)| Some(actual.as_ref()) == key.as_str())
        );
    }

    for (field, must_contain) in [("query_contains", true), ("query_excludes", false)] {
        if let Some(expected) = step[field].as_object() {
            for (key, fragments) in expected {
                let actual = target
                    .query_pairs()
                    .find(|(actual, _)| actual == key.as_str())
                    .unwrap()
                    .1;

                for fragment in fragments.as_array().unwrap() {
                    assert_eq!(
                        actual.contains(fragment.as_str().unwrap()),
                        must_contain,
                        "{key}"
                    );
                }
            }
        }
    }

    if let Some(expected) = step["headers"].as_object() {
        for (key, value) in expected {
            assert_eq!(
                headers.get(key).map(String::as_str),
                value.as_str(),
                "{key}"
            );
        }
    }

    let size = headers
        .get("content-length")
        .map_or(0, |value| value.parse::<usize>().unwrap());
    let mut body = vec![0; size];

    input.read_exact(&mut body).unwrap();

    if let Some(expected) = step["body"].as_object() {
        let parsed: Value = serde_json::from_slice(&body).unwrap();

        for (key, value) in expected {
            assert_eq!(&parsed[key], value, "{key}");
        }
    }

    for excluded in step["body_excludes"].as_array().into_iter().flatten() {
        assert!(!String::from_utf8_lossy(&body).contains(excluded.as_str().unwrap()));
    }

    if step["drop"] == true {
        return;
    }

    if let Some(delay) = step["delay_ms"].as_u64() {
        thread::sleep(Duration::from_millis(delay));
    }

    let status = step["status"].as_u64().unwrap_or(200);
    let response = if let Some(bytes) = step["bytes"].as_array() {
        bytes
            .iter()
            .map(|value| u8::try_from(value.as_u64().unwrap()).unwrap())
            .collect()
    } else if let Some(raw) = step["raw"].as_str() {
        raw.as_bytes().to_vec()
    } else {
        step.get("response")
            .map_or_else(Vec::new, |value| value.to_string().into_bytes())
    };

    let content_type = if step["bytes"].is_array() {
        "application/octet-stream"
    } else {
        "application/json"
    };

    write!(stream, "HTTP/1.1 {status} Fixture\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n", response.len()).unwrap();

    if let Some(extra) = step["response_headers"].as_object() {
        for (key, value) in extra {
            write!(stream, "{key}: {}\r\n", value.as_str().unwrap()).unwrap();
        }
    }

    stream.write_all(b"\r\n").unwrap();
    stream.write_all(&response).unwrap();
}

fn replay_socket(stream: &mut (impl Read + Write), step: &Value) {
    let mut socket = accept_hdr(stream, |request: &Request, response: Response| {
        assert_eq!(request.uri().path(), step["path"].as_str().unwrap());

        let query = request.uri().query().unwrap_or_default();

        if let Some(expected) = step["query"].as_object() {
            for (key, value) in expected {
                assert!(
                    url::form_urlencoded::parse(query.as_bytes())
                        .any(|(actual_key, actual_value)| actual_key == key.as_str()
                            && actual_value == value.as_str().unwrap())
                );
            }
        }

        if let Some(expected) = step["headers"].as_object() {
            for (key, value) in expected {
                assert_eq!(
                    request
                        .headers()
                        .get(key)
                        .and_then(|value| value.to_str().ok()),
                    value.as_str()
                );
            }
        }

        Ok(response)
    })
    .unwrap();

    for frame in step["socket"].as_array().unwrap() {
        socket
            .send(Message::Text(frame.to_string().into()))
            .unwrap();
    }

    if let Some(expected) = step.get("client_frame") {
        let reply = socket.read().unwrap();
        let reply: Value = serde_json::from_str(reply.to_text().unwrap()).unwrap();

        assert_eq!(&reply, expected);
    }

    socket.close(None).unwrap();
}
