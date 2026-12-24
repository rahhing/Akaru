use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    ops::Range,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

const CHUNK: usize = 16 * 1024;

#[derive(Default)]
pub struct Traffic {
    requests: AtomicUsize,
    sent: AtomicU64,
    stalls: AtomicUsize,
    closed: AtomicBool,
}

pub struct FilmServer {
    pub uri: String,
    traffic: Arc<Traffic>,
}

impl FilmServer {
    pub fn start(film: &Path, latency: Duration, bytes_per_second: u64) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let uri = format!("http://{}/film.mkv", listener.local_addr().unwrap());
        let film: Arc<[u8]> = std::fs::read(film).unwrap().into();
        let traffic = Arc::new(Traffic::default());
        let shared = Arc::clone(&traffic);

        thread::spawn(move || {
            for connection in listener.incoming().flatten() {
                if shared.closed.load(Ordering::Acquire) {
                    return;
                }

                let film = Arc::clone(&film);
                let traffic = Arc::clone(&shared);

                thread::spawn(move || {
                    serve(connection, &film, &traffic, latency, bytes_per_second);
                });
            }
        });

        Self { uri, traffic }
    }

    pub fn stall_next(&self, requests: usize) {
        self.traffic.stalls.store(requests, Ordering::Release);
    }

    pub fn stalls_left(&self) -> usize {
        self.traffic.stalls.load(Ordering::Acquire)
    }

    pub fn requests(&self) -> usize {
        self.traffic.requests.load(Ordering::Acquire)
    }

    pub fn sent(&self) -> u64 {
        self.traffic.sent.load(Ordering::Acquire)
    }
}

impl Drop for FilmServer {
    fn drop(&mut self) {
        self.traffic.closed.store(true, Ordering::Release);
    }
}

fn requested_range(connection: &TcpStream, size: usize) -> Option<Range<usize>> {
    let mut range = 0..size;
    let mut lines = 0;

    for line in BufReader::new(connection).lines() {
        let line = line.ok()?;

        if line.is_empty() {
            break;
        }

        lines += 1;
        if let Some(asked) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
            let (first, last) = asked.split_once('-')?;

            range.start = first.parse::<usize>().ok()?.min(size);
            range.end = last
                .parse::<usize>()
                .map_or(size, |last| (last + 1).min(size));
        }
    }

    (lines > 0).then_some(range)
}

fn serve(
    mut connection: TcpStream,
    film: &[u8],
    traffic: &Traffic,
    latency: Duration,
    bytes_per_second: u64,
) {
    let Some(range) = requested_range(&connection, film.len()) else {
        return;
    };

    traffic.requests.fetch_add(1, Ordering::AcqRel);

    let stalled = traffic
        .stalls
        .try_update(Ordering::AcqRel, Ordering::Acquire, |left| {
            left.checked_sub(1)
        })
        .is_ok();

    if stalled {
        while !traffic.closed.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(50));
        }
        return;
    }

    thread::sleep(latency);

    let head = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Type: video/x-matroska\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
        range.len(),
        range.start,
        range.end.saturating_sub(1),
        film.len()
    );

    if connection.write_all(head.as_bytes()).is_err() {
        return;
    }

    for chunk in film[range].chunks(CHUNK) {
        if traffic.closed.load(Ordering::Acquire) || connection.write_all(chunk).is_err() {
            return;
        }

        traffic.sent.fetch_add(chunk.len() as u64, Ordering::AcqRel);
        thread::sleep(Duration::from_secs_f64(
            chunk.len() as f64 / bytes_per_second as f64,
        ));
    }
}
