use akaru_servers::{ServerError, Source};
use akaru_types::ServerItemId;
use url::Url;

pub struct SourceSample {
    pub libraries: usize,
    pub missing: ServerItemId,
    pub refused: ServerItemId,
}

pub async fn check_source(source: &dyn Source, sample: &SourceSample) {
    let browse = source.browse().expect("every media server can browse");
    let own = source
        .endpoint()
        .expect("a connected server has an address")
        .join("stream")
        .unwrap();
    let foreign = Url::parse("https://foreign.example.com/stream").unwrap();

    let libraries = browse.libraries().await.unwrap();
    let missing = browse.item(&sample.missing).await.unwrap();
    let refused = browse.item(&sample.refused).await;

    assert_eq!(libraries.len(), sample.libraries);
    assert!(missing.is_none(), "an absent item is not an error");
    assert!(
        matches!(refused, Err(ServerError::Status { code: 403 })),
        "a refused item is not an absent one"
    );
    assert!(!source.stream_headers(&own).unwrap().is_empty());
    assert!(
        source.stream_headers(&foreign).is_err(),
        "credentials must stay on the server's own address"
    );
}
