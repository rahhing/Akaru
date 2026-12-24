use rustls::pki_types::CertificateDer;

#[cfg(target_os = "android")]
const CERTIFICATE_FOLDERS: [&str; 2] = [
    "/apex/com.android.conscrypt/cacerts",
    "/system/etc/security/cacerts",
];

#[cfg(not(target_os = "android"))]
pub fn system_certificates() -> Vec<CertificateDer<'static>> {
    rustls_native_certs::load_native_certs().certs
}

#[cfg(target_os = "android")]
pub fn system_certificates() -> Vec<CertificateDer<'static>> {
    CERTIFICATE_FOLDERS
        .iter()
        .map(|folder| rustls_native_certs::load_certs_from_paths(None, Some(folder.as_ref())).certs)
        .find(|certificates| !certificates.is_empty())
        .unwrap_or_default()
}
