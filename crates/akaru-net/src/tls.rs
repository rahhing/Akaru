use std::sync::Once;

static INSTALL_PROVIDER: Once = Once::new();

#[expect(deprecated)]
pub(crate) fn ensure_crypto_provider() {
    INSTALL_PROVIDER.call_once(|| {
        let _already_installed = rustls::crypto::ring::default_provider().install_default();
    });
}
