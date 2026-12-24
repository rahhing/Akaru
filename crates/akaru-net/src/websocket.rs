use std::{sync::Arc, time::Duration};

use rustls::{ClientConfig, RootCertStore, pki_types::CertificateDer};
use tokio::net::TcpStream;
pub use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, client_async_tls_with_config,
    tungstenite::{
        client::IntoClientRequest,
        http::{HeaderName, HeaderValue},
        protocol::WebSocketConfig,
    },
};
use url::Url;

use crate::{
    happy_eyeballs::connect_host,
    roots::system_certificates,
    server::{EndpointError, VerifiedEndpoint},
    stage,
    tls::ensure_crypto_provider,
};

pub type ServerSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Debug, thiserror::Error)]
pub enum SocketError {
    #[error(transparent)]
    Endpoint(#[from] EndpointError),
    #[error("could not resolve or connect to media server socket")]
    Connect,
    #[error("invalid socket trust root")]
    InvalidCertificate,
    #[error("invalid socket header")]
    Header,
    #[error("media server socket handshake failed")]
    Handshake,
    #[error("media server socket disconnected")]
    Disconnected,
}

pub async fn open(
    endpoint: &VerifiedEndpoint,
    target: &Url,
    headers: &[(String, String)],
    extra_root: Option<&[u8]>,
) -> Result<ServerSocket, SocketError> {
    endpoint.check_target(target)?;
    ensure_crypto_provider();

    let mut target = stage::place_of(target.clone());

    let scheme = if target.scheme() == "https" {
        "wss"
    } else {
        "ws"
    };

    target
        .set_scheme(scheme)
        .map_err(|()| EndpointError::InvalidUrl)?;

    let mut request = target
        .as_str()
        .into_client_request()
        .map_err(|_| SocketError::Handshake)?;

    for (name, value) in headers {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| SocketError::Header)?;
        let mut value = HeaderValue::from_str(value).map_err(|_| SocketError::Header)?;

        value.set_sensitive(true);
        request.headers_mut().insert(name, value);
    }

    let host = target
        .host_str()
        .ok_or(EndpointError::InvalidUrl)?
        .trim_matches(['[', ']']);
    let port = target
        .port_or_known_default()
        .ok_or(EndpointError::InvalidUrl)?;
    let config = WebSocketConfig::default().max_message_size(Some(2 * 1024 * 1024));
    let own_connector = extra_root.is_some() || cfg!(target_os = "android");
    let connector = own_connector
        .then(|| socket_connector(extra_root))
        .transpose()?;

    tokio::time::timeout(Duration::from_secs(8), async {
        let stream = connect_host(host, port)
            .await
            .map_err(|_| SocketError::Connect)?;
        let (socket, _) = client_async_tls_with_config(request, stream, Some(config), connector)
            .await
            .map_err(|_| SocketError::Handshake)?;

        Ok(socket)
    })
    .await
    .map_err(|_| SocketError::Connect)?
}

fn socket_connector(extra_root: Option<&[u8]>) -> Result<Connector, SocketError> {
    let mut store = RootCertStore::empty();

    store.add_parsable_certificates(system_certificates());

    if let Some(der) = extra_root {
        store
            .add(CertificateDer::from(der))
            .map_err(|_| SocketError::InvalidCertificate)?;
    }

    let config = ClientConfig::builder()
        .with_root_certificates(store)
        .with_no_client_auth();

    Ok(Connector::Rustls(Arc::new(config)))
}
