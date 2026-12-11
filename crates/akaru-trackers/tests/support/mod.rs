use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use akaru_secrets::MemorySecretStore;
use akaru_trackers::{ClientConfig, OAuthTokens, TrackerAccount, TrackerClient, TrackerService};
use akaru_types::ProfileId;
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    task::JoinHandle,
};
use url::Url;

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub target: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    pub fn form(&self) -> BTreeMap<String, String> {
        url::form_urlencoded::parse(&self.body)
            .into_owned()
            .collect()
    }
}

pub struct Response {
    status: u16,
    body: String,
    headers: Vec<(&'static str, String)>,
}

impl Response {
    pub fn new(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            body: body.into(),
            headers: Vec::new(),
        }
    }

    pub fn with_header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));

        self
    }
}

pub struct Server {
    pub base: String,
    log: Arc<Mutex<Vec<Request>>>,
    task: JoinHandle<()>,
}

impl Server {
    pub async fn start(mut handler: impl FnMut(&Request) -> Response + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let requests = Arc::clone(&log);

        let task = tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut reader = BufReader::new(&mut socket);
                let mut line = String::new();

                if reader.read_line(&mut line).await.unwrap() == 0 {
                    continue;
                }

                let mut first = line.split_ascii_whitespace();

                let method = first.next().unwrap().to_owned();
                let target = first.next().unwrap().to_owned();
                let mut headers = BTreeMap::new();

                loop {
                    line.clear();
                    if reader.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                        break;
                    }

                    let (key, value) = line.trim_end().split_once(':').unwrap();

                    headers.insert(key.to_ascii_lowercase(), value.trim().to_owned());
                }

                let length = headers
                    .get("content-length")
                    .map(|value| value.parse::<usize>().unwrap())
                    .unwrap_or_default();
                let mut body = vec![0; length];

                reader.read_exact(&mut body).await.unwrap();

                let request = Request {
                    method,
                    target,
                    headers,
                    body,
                };
                let response = handler(&request);

                requests.lock().unwrap().push(request);

                let mut head = format!(
                    "HTTP/1.1 {} fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                    response.status,
                    response.body.len(),
                );

                for (name, value) in response.headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                head.push_str("\r\n");
                socket.write_all(head.as_bytes()).await.unwrap();
                socket.write_all(response.body.as_bytes()).await.unwrap();
            }
        });

        Self { base, task, log }
    }

    pub fn requests(&self) -> Vec<Request> {
        self.log.lock().unwrap().clone()
    }

    pub fn endpoint(&self, path: &str) -> Url {
        Url::parse(&self.base).unwrap().join(path).unwrap()
    }

    pub fn config(&self, service: TrackerService) -> ClientConfig {
        let mut config = ClientConfig::new(service);

        config.api_base = self.endpoint("api/").to_string();
        config.oauth_base = self.endpoint("oauth/").to_string();
        config.client_id = "fixture-v2".to_owned();
        config.simkl_v1_client_id = "fixture-v1".to_owned();
        config.trakt_relay_url = self.endpoint("relay").to_string();

        config
    }

    pub fn client(&self, service: TrackerService, account: TrackerAccount) -> TrackerClient {
        TrackerClient::new(
            self.config(service),
            account,
            http(),
            Arc::new(MemorySecretStore::default()),
        )
        .unwrap()
    }

    pub fn connected(&self, service: TrackerService) -> TrackerClient {
        let client = self.client(service, account("primary"));
        let access = if service == TrackerService::Simkl {
            "simkl_at_fixture"
        } else {
            "fixture-access"
        };

        client
            .install_tokens(OAuthTokens::new(access.to_owned(), None, None).unwrap())
            .unwrap();

        client
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub fn account(profile: &str) -> TrackerAccount {
    TrackerAccount::new(ProfileId::new(profile), "fixture-account")
}

pub fn http() -> ScopedClient {
    ScopedClient::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..ClientProfile::default()
    })
    .unwrap()
}
