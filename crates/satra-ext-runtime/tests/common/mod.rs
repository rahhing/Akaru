use std::{collections::BTreeMap, sync::Arc};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

#[derive(Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn ok(content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type".to_owned(), content_type.to_owned())],
            body: body.into(),
        }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }
}

pub struct TestServer {
    pub base: String,
}

pub async fn serve(routes: BTreeMap<String, Reply>) -> TestServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let routes = Arc::new(routes);

    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let routes = Arc::clone(&routes);

            tokio::spawn(async move { answer(stream, &routes).await });
        }
    });

    TestServer {
        base: format!("http://{address}"),
    }
}

async fn answer(mut stream: TcpStream, routes: &BTreeMap<String, Reply>) {
    let mut received = Vec::new();
    let mut buffer = [0_u8; 4096];

    let header_end = loop {
        let Ok(count) = stream.read(&mut buffer).await else {
            return;
        };

        if count == 0 {
            return;
        }
        received.extend_from_slice(&buffer[..count]);
        if let Some(at) = received.windows(4).position(|window| window == b"\r\n\r\n") {
            break at + 4;
        }
    };

    let head = String::from_utf8_lossy(&received[..header_end]).into_owned();
    let mut lines = head.lines();

    let request_line = lines.next().unwrap_or_default().to_owned();
    let mut parts = request_line.split_whitespace();

    let method = parts.next().unwrap_or_default().to_owned();
    let path = parts.next().unwrap_or_default().to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let content_length: usize = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(0);

    let mut body = received[header_end..].to_vec();

    while body.len() < content_length {
        let Ok(count) = stream.read(&mut buffer).await else {
            return;
        };

        if count == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..count]);
    }

    let route = path.split('?').next().unwrap_or_default().to_owned();
    let reply = if route == "/echo" {
        let echoed = serde_json::json!({
            "method": method,
            "path": path,
            "headers": headers.iter().map(|(name, value)| (name.clone(), value.clone())).collect::<BTreeMap<_, _>>(),
            "body": String::from_utf8_lossy(&body),
        });
        Reply::ok("application/json", echoed.to_string())
    } else {
        routes.get(&route).cloned().unwrap_or(Reply {
            status: 404,
            headers: Vec::new(),
            body: b"missing".to_vec(),
        })
    };

    let mut response = format!(
        "HTTP/1.1 {} Status\r\nConnection: close\r\nContent-Length: {}\r\n",
        reply.status,
        reply.body.len()
    );

    for (name, value) in &reply.headers {
        response.push_str(&format!("{name}: {value}\r\n"));
    }
    response.push_str("\r\n");

    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.write_all(&reply.body).await;
    let _ = stream.shutdown().await;
}
