mod contract;
mod failures;
mod providers;

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use akaru_net::{AddressPolicy, ClientProfile, ScopedClient, akaru_user_agent};
use akaru_secrets::{MemorySecretStore, SecretId, SecretStore, SecretValue};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};
use url::{Url, form_urlencoded};

use crate::{DebridProvider, FileId, InfoHash, ProviderKind, TorrentFile, connect_at};

const KEY: &str = "fixture-secret";
const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
const MISS: &str = "ffffffffffffffffffffffffffffffffffffffff";
const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Fixture+Pack";
const UPLOAD: &[u8] = b"d4:infod4:name11:fixture.mkvee";
const LINK: &str = "https://cdn.invalid/media/episode.mkv?signature=fixture";

struct Replay {
    provider: Box<dyn DebridProvider>,
    store: Arc<MemorySecretStore>,
    secret_id: SecretId,
    server: JoinHandle<()>,
}

impl Replay {
    async fn start(kind: ProviderKind, steps: Vec<Step>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = match kind {
            ProviderKind::TorBox => "/v1/api",
            ProviderKind::RealDebrid => "/rest/1.0",
            ProviderKind::AllDebrid => "",
            ProviderKind::Premiumize => "/api",
        };
        let url = Url::parse(&format!("http://{}{base}", listener.local_addr().unwrap())).unwrap();
        let client = ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            request_timeout: Duration::from_secs(3),
            ..ClientProfile::default()
        })
        .unwrap();
        let store = Arc::new(MemorySecretStore::default());
        let secret_id = SecretId::new("debrid/profile-fixture").unwrap();

        store
            .set(&secret_id, &SecretValue::new(KEY.into()))
            .unwrap();

        let provider = connect_at(kind, client, store.clone(), secret_id.clone(), url);

        let server = tokio::spawn(async move {
            for step in steps {
                let (mut socket, _) = listener.accept().await.unwrap();
                let request = Request::read(&mut socket).await;

                assert_eq!(request.method, step.method);
                assert_eq!(request.url.path(), format!("{base}{}", step.path));
                assert_eq!(request.headers["user-agent"], akaru_user_agent());

                let query = request.query();

                if kind == ProviderKind::TorBox && step.path == "/torrents/requestdl" {
                    assert_eq!(query["token"], step.key);
                    assert!(!request.headers.contains_key("authorization"));
                } else {
                    assert!(!query.contains_key("token"));
                    assert!(!query.contains_key("apikey"));
                    assert!(!request.url.as_str().contains(step.key));
                    assert_eq!(
                        request.headers["authorization"],
                        format!("Bearer {}", step.key)
                    );
                }

                for (key, value) in step.query {
                    assert_eq!(query[&key], value);
                }

                match step.body {
                    ExpectBody::Empty => assert!(request.body.is_empty()),
                    ExpectBody::Form(fields) => {
                        assert_eq!(
                            request.headers["content-type"],
                            "application/x-www-form-urlencoded"
                        );

                        let actual = form_urlencoded::parse(&request.body)
                            .into_owned()
                            .collect::<Vec<_>>();
                        let expected = fields
                            .into_iter()
                            .map(|(key, value)| (key.to_owned(), value))
                            .collect::<Vec<_>>();

                        assert_eq!(actual, expected);
                    }
                    ExpectBody::Multipart(fields) => {
                        let boundary = request.headers["content-type"]
                            .strip_prefix("multipart/form-data; boundary=")
                            .unwrap();
                        let mut expected = Vec::new();

                        for (name, value, file) in fields {
                            expected.extend_from_slice(format!(
                                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\""
                            ).as_bytes());

                            if file {
                                expected.extend_from_slice(b"; filename=\"upload.torrent\"\r\nContent-Type: application/x-bittorrent");
                            }

                            expected.extend_from_slice(b"\r\n\r\n");
                            expected.extend_from_slice(&value);
                            expected.extend_from_slice(b"\r\n");
                        }

                        expected.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

                        assert_eq!(request.body, expected);
                    }
                    ExpectBody::Json(expected) => {
                        let actual: Value = serde_json::from_slice(&request.body).unwrap();

                        assert_eq!(request.headers["content-type"], "application/json");
                        assert_eq!(actual, expected);
                    }
                    ExpectBody::Raw(content_type, bytes) => {
                        assert_eq!(request.headers["content-type"], content_type);
                        assert_eq!(request.body, bytes);
                    }
                }

                if let Some((status, body)) = step.response {
                    let mut headers = format!(
                        "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/json\r\n",
                        body.len(),
                    );

                    for (name, value) in step.headers {
                        headers.push_str(&format!("{name}: {value}\r\n"));
                    }

                    headers.push_str("\r\n");
                    socket.write_all(headers.as_bytes()).await.unwrap();
                    socket.write_all(&body).await.unwrap();
                }

                socket.shutdown().await.unwrap();
            }
        });

        Self {
            provider,
            store,
            secret_id,
            server,
        }
    }

    async fn finish(self) {
        tokio::time::timeout(Duration::from_secs(3), self.server)
            .await
            .unwrap()
            .unwrap();
    }
}

struct Request {
    url: Url,
    method: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

impl Request {
    async fn read(socket: &mut TcpStream) -> Self {
        let mut bytes = Vec::new();

        let header_end = loop {
            let read = socket.read_buf(&mut bytes).await.unwrap();

            assert!(read > 0);

            if let Some(index) = bytes.windows(4).position(|chunk| chunk == b"\r\n\r\n") {
                break index + 4;
            }
        };

        let mut lines = str::from_utf8(&bytes[..header_end]).unwrap().lines();

        let mut request_line = lines.next().unwrap().split_whitespace();

        let method = request_line.next().unwrap().to_owned();
        let url = Url::parse(&format!(
            "http://fixture.invalid{}",
            request_line.next().unwrap()
        ))
        .unwrap();
        let headers: BTreeMap<_, _> = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_owned()))
            .collect();
        let length = headers
            .get("content-length")
            .map_or(0, |value| value.parse::<usize>().unwrap());
        let mut body = bytes.split_off(header_end);

        while body.len() < length {
            assert_ne!(socket.read_buf(&mut body).await.unwrap(), 0);
        }

        assert_eq!(body.len(), length);

        Self {
            method,
            url,
            headers,
            body,
        }
    }

    fn query(&self) -> BTreeMap<String, String> {
        self.url.query_pairs().into_owned().collect()
    }
}

struct Step {
    method: &'static str,
    path: &'static str,
    response: Option<(u16, Vec<u8>)>,
    headers: Vec<(&'static str, &'static str)>,
    query: Vec<(String, String)>,
    body: ExpectBody,
    key: &'static str,
}

impl Step {
    fn json(method: &'static str, path: &'static str, status: u16, body: Value) -> Self {
        let mut step = Self::empty(method, path, status);

        step.response = Some((status, serde_json::to_vec(&body).unwrap()));
        step
    }

    fn empty(method: &'static str, path: &'static str, status: u16) -> Self {
        Self {
            method,
            path,
            response: Some((status, Vec::new())),
            headers: Vec::new(),
            query: Vec::new(),
            body: ExpectBody::Empty,
            key: KEY,
        }
    }

    fn with_query(mut self, query: &[(&str, &str)]) -> Self {
        self.query = query
            .iter()
            .map(|&(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
        self
    }

    fn with_form(mut self, fields: &[(&'static str, &str)]) -> Self {
        self.body = ExpectBody::Form(
            fields
                .iter()
                .map(|&(key, value)| (key, value.to_owned()))
                .collect(),
        );
        self
    }

    fn with_fields(mut self, fields: &[(&'static str, &str)]) -> Self {
        self.body = ExpectBody::Multipart(
            fields
                .iter()
                .map(|&(key, value)| (key, value.as_bytes().to_vec(), false))
                .collect(),
        );
        self
    }

    fn with_upload(mut self, name: &'static str) -> Self {
        self.body = ExpectBody::Multipart(vec![(name, UPLOAD.to_vec(), true)]);
        self
    }
}

enum ExpectBody {
    Empty,
    Form(Vec<(&'static str, String)>),
    Multipart(Vec<(&'static str, Vec<u8>, bool)>),
    Json(Value),
    Raw(&'static str, Vec<u8>),
}

fn tor(data: Value) -> Value {
    json!({ "success": true, "error": null, "data": data })
}

fn all(data: Value) -> Value {
    json!({ "status": "success", "data": data })
}

fn hits() -> [InfoHash; 2] {
    [InfoHash::new(HASH).unwrap(), InfoHash::new(MISS).unwrap()]
}

fn torrent_file(id: &str, path: &str, size: u64) -> TorrentFile {
    TorrentFile {
        id: FileId::new(id),
        path: path.into(),
        size,
        selected: None,
    }
}
