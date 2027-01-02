//! A server on this computer for tests to make private connections to.

use std::sync::Arc;

use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};

use crate::stream::cryptography;

/// How such a server takes private connections, with a certificate made for these tests, which no
/// system trusts.
pub(crate) fn private_server() -> Arc<ServerConfig> {
    let certificate = CertificateDer::from(&include_bytes!("testing/certificate.der")[..]);
    let key = PrivatePkcs8KeyDer::from(&include_bytes!("testing/key.der")[..]);
    let config = ServerConfig::builder_with_provider(cryptography())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key.into())
        .unwrap();
    Arc::new(config)
}
