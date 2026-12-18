use std::{fs, time::Duration};

use akaru_net::{AddressPolicy, ClientProfile, ScopedClient, akaru_user_agent};
use akaru_tts::{InstallState, ModelFile, ModelSpec, ModelStore, TtsError, catalog};
use parking_lot::Mutex;
use tempfile::tempdir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
    time::timeout,
};

use super::{Download, Downloads, Error, redirect};

const MODEL: ModelFile = ModelFile {
    path: "model.bin",
    bytes: 6,
    sha256: "bef57ec7f53a6d40beb640a780a639c83bc29ac8a9816f1fc6c5c6dcd93c4721",
};
const VOICE: ModelFile = ModelFile {
    path: "voices/test.bin",
    bytes: 3,
    sha256: "a665a45920422f9d417e4867efdc4fb8a04a1f3fff1fa07e998e86f7f7a27ae3",
};

fn spec() -> ModelSpec {
    ModelSpec {
        revision: "0123456789abcdef0123456789abcdef01234567",
        files: &[MODEL],
        ..catalog()[0]
    }
}

async fn server(responses: Vec<&'static str>) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();

        for response in responses {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();

            while !request.ends_with(b"\r\n\r\n") {
                request.push(socket.read_u8().await.unwrap());
            }

            requests.push(String::from_utf8(request).unwrap());
            socket.write_all(response.as_bytes()).await.unwrap();
        }

        requests
    });

    (origin, task)
}

async fn install(
    store: &ModelStore,
    spec: &ModelSpec,
    downloads: &Downloads,
    origin: String,
    available: u64,
    progress: impl Fn(u64, u64) + Sync,
) -> Result<(), Error> {
    let mut lease = downloads.reserve(spec.id)?;
    let client = ScopedClient::new(ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..ClientProfile::default()
    })?;

    timeout(
        Duration::from_secs(5),
        Download {
            store,
            spec,
            client,
            progress: &progress,
            cancellation: &mut lease.cancellation,
            origin: Some(origin),
        }
        .run(available),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn resumes_rehashes_and_reports_aggregate_progress() {
    let root = tempdir().unwrap();
    let store = ModelStore::new(root.path());
    let spec = ModelSpec {
        files: &[MODEL, VOICE],
        ..spec()
    };

    let dir = store.directory(spec.id);
    let events = Mutex::new(Vec::new());
    let (origin, task) = server(vec![
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nConnection: close\r\n\r\ndef",
        "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n123",
    ]).await;

    fs::create_dir(&dir).unwrap();
    fs::write(store.partial(spec.id, &MODEL), b"abc").unwrap();
    install(
        &store,
        &spec,
        &Downloads::default(),
        origin,
        6,
        |done, total| {
            assert!(!dir.join(".verified").exists());

            events.lock().push((done, total));
        },
    )
    .await
    .unwrap();

    let requests = task.await.unwrap();
    let first = requests[0].to_ascii_lowercase();

    assert!(requests[0].starts_with(&format!(
        "GET /{}/resolve/{}/model.bin ",
        spec.repository, spec.revision
    )));
    assert!(first.contains("range: bytes=3-"));
    assert!(first.contains(&format!(
        "user-agent: {}",
        akaru_user_agent().to_ascii_lowercase()
    )));
    assert!(!first.contains("cookie:"));
    assert!(!first.contains("authorization:"));
    assert_eq!(events.lock().first(), Some(&(3, 9)));
    assert_eq!(events.lock().last(), Some(&(9, 9)));
    assert_eq!(fs::read(dir.join(MODEL.path)).unwrap(), b"abcdef");
    assert_eq!(fs::read(dir.join(VOICE.path)).unwrap(), b"123");
    assert_eq!(store.state(&spec), InstallState::Installed);
    assert!(!store.partial(spec.id, &MODEL).exists());
}

#[tokio::test]
async fn rejected_checksum_deletes_corrupt_partial() {
    let root = tempdir().unwrap();
    let store = ModelStore::new(root.path());
    let spec = spec();
    let (origin, task) = server(vec!["HTTP/1.1 200 OK\r\n\r\nabcdeg"]).await;

    let result = install(&store, &spec, &Downloads::default(), origin, 6, |_, _| {}).await;

    task.await.unwrap();

    assert!(matches!(
        result,
        Err(Error::Speech(TtsError::Checksum { .. }))
    ));
    assert_eq!(store.state(&spec), InstallState::Missing);
    assert!(!store.partial(spec.id, &MODEL).exists());
    assert!(!store.directory(spec.id).join(".verified").exists());
}

#[tokio::test]
async fn cancellation_preserves_partial_and_releases_model_for_retry() {
    let root = tempdir().unwrap();
    let store = ModelStore::new(root.path());
    let spec = spec();
    let downloads = Downloads::default();
    let (origin, task) = server(vec!["HTTP/1.1 200 OK\r\n\r\nabc"]).await;

    let result = install(&store, &spec, &downloads, origin, 6, |done, _| {
        if done > 0 {
            downloads.cancel(spec.id);
        }
    })
    .await;

    task.await.unwrap();

    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!(
        store.state(&spec),
        InstallState::Partial {
            downloaded: 3,
            total: 6
        }
    );

    let (origin, task) = server(vec!["HTTP/1.1 200 OK\r\n\r\nabcdef"]).await;

    install(&store, &spec, &downloads, origin, 3, |_, _| {})
        .await
        .unwrap();
    task.await.unwrap();

    assert_eq!(store.state(&spec), InstallState::Installed);
    assert_eq!(
        fs::read(store.directory(spec.id).join(MODEL.path)).unwrap(),
        b"abcdef"
    );
}

#[tokio::test]
async fn malformed_range_never_appends_to_partial() {
    let root = tempdir().unwrap();
    let store = ModelStore::new(root.path());
    let spec = spec();
    let (origin, task) = server(vec![
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 2-5/6\r\n\r\ncdef",
    ])
    .await;

    fs::create_dir(store.directory(spec.id)).unwrap();
    fs::write(store.partial(spec.id, &MODEL), b"abc").unwrap();

    let result = install(&store, &spec, &Downloads::default(), origin, 3, |_, _| {}).await;

    task.await.unwrap();

    assert!(matches!(result, Err(Error::Range { offset: 3, .. })));
    assert_eq!(fs::read(store.partial(spec.id, &MODEL)).unwrap(), b"abc");
}

#[tokio::test]
async fn insufficient_disk_space_refuses_before_creating_files() {
    let root = tempdir().unwrap();
    let store = ModelStore::new(root.path());
    let spec = spec();

    let result = install(
        &store,
        &spec,
        &Downloads::default(),
        "http://127.0.0.1:1".into(),
        5,
        |_, _| {},
    )
    .await;

    assert!(matches!(
        result,
        Err(Error::InsufficientSpace {
            needed: 6,
            available: 5
        })
    ));
    assert!(!store.directory(spec.id).exists());
}

#[test]
fn allows_only_credential_free_https_redirects_to_the_host_or_cdn() {
    let url = spec().file_url(&MODEL);

    assert!(redirect(&url, "/api/resolve-cache/model").is_ok());
    assert!(redirect(&url, "https://cas-bridge.xethub.hf.co/file").is_ok());

    for target in [
        "http://huggingface.co/path",
        "https://user@huggingface.co/path",
        "https://fakehuggingface.co/path",
        "https://hf.co.example.com/file",
    ] {
        assert!(matches!(redirect(&url, target), Err(Error::Redirect)));
    }
}

#[tokio::test]
async fn interrupted_response_keeps_the_prefix_without_installing() {
    let root = tempdir().unwrap();
    let store = ModelStore::new(root.path());
    let spec = spec();
    let (origin, task) = server(vec!["HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nabc"]).await;

    let result = install(&store, &spec, &Downloads::default(), origin, 6, |_, _| {}).await;

    task.await.unwrap();

    assert!(matches!(result, Err(Error::Network(_))));
    assert_eq!(fs::read(store.partial(spec.id, &MODEL)).unwrap(), b"abc");
    assert!(!store.directory(spec.id).join(".verified").exists());
}

#[tokio::test]
async fn cancellation_interrupts_a_stalled_request_and_excludes_concurrent_writers() {
    let root = tempdir().unwrap();
    let store = ModelStore::new(root.path());
    let spec = spec();
    let downloads = Downloads::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());

    let request = install(&store, &spec, &downloads, origin, 6, |_, _| {});
    let cancel = async {
        let (_socket, _) = listener.accept().await.unwrap();

        assert!(matches!(downloads.reserve(spec.id), Err(Error::Busy(_))));

        downloads.cancel(spec.id);
    };

    let (result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(request, cancel)
    })
    .await
    .unwrap();

    assert!(matches!(result, Err(Error::Cancelled)));
    assert!(downloads.reserve(spec.id).is_ok());
}

#[tokio::test]
async fn rechecks_completed_files_and_full_parts_before_publishing_a_new_revision() {
    let root = tempdir().unwrap();
    let store = ModelStore::new(root.path());
    let spec = ModelSpec {
        files: &[MODEL, VOICE],
        ..spec()
    };

    let dir = store.directory(spec.id);
    let downloads = Downloads::default();
    let origin = "http://127.0.0.1:1";

    fs::create_dir_all(dir.join("voices")).unwrap();
    fs::write(dir.join(".verified"), "previous").unwrap();
    fs::write(dir.join(MODEL.path), b"abcdef").unwrap();
    fs::write(store.partial(spec.id, &VOICE), b"123").unwrap();
    install(&store, &spec, &downloads, origin.into(), 0, |_, _| {})
        .await
        .unwrap();

    assert_eq!(store.state(&spec), InstallState::Installed);
    assert_eq!(fs::read(dir.join(VOICE.path)).unwrap(), b"123");

    fs::write(dir.join(".verified"), "previous").unwrap();
    fs::write(dir.join(MODEL.path), b"badpin").unwrap();

    let result = install(&store, &spec, &downloads, origin.into(), 0, |_, _| {}).await;

    assert!(matches!(
        result,
        Err(Error::Speech(TtsError::Checksum { .. }))
    ));
    assert!(!dir.join(MODEL.path).exists());
    assert!(!dir.join(".verified").exists());
}
