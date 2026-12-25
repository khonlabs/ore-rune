//! Private connections, to a server on this computer whose certificate, made for these tests, is
//! taken as it is.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, Error, ServerConfig, ServerConnection, SignatureScheme,
    StreamOwned,
};

use super::local;
use crate::stream::{Plain, Secure, connect, cryptography};

/// Takes any server for the one it says it is.
#[derive(Debug)]
struct Trusting;

impl ServerCertVerifier for Trusting {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}

/// A private connection to a server on this computer that runs `serve` on it.
fn secured(serve: impl FnOnce(StreamOwned<ServerConnection, TcpStream>) + Send + 'static) -> Secure {
    let port = local(|tcp| {
        // What it says last isn't kept back until what it said before is heard.
        tcp.set_nodelay(true).unwrap();
        let certificate = CertificateDer::from(&include_bytes!("certificate.der")[..]);
        let key = PrivatePkcs8KeyDer::from(&include_bytes!("key.der")[..]);
        let config = ServerConfig::builder_with_provider(cryptography())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key.into())
            .unwrap();
        serve(StreamOwned::new(ServerConnection::new(Arc::new(config)).unwrap(), tcp));
    });
    let Plain { tcp, .. } = connect("127.0.0.1", port).unwrap();
    let config = ClientConfig::builder_with_provider(cryptography())
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Trusting))
        .with_no_client_auth();
    let name = ServerName::try_from("localhost").unwrap();
    let mut tls = StreamOwned::new(ClientConnection::new(Arc::new(config), name).unwrap(), tcp);
    while tls.conn.is_handshaking() {
        tls.conn.complete_io(&mut tls.sock).unwrap();
    }
    Secure { tls }
}

/// A server that won't take what it is being sent, as a mail server a message past its limit, says
/// so and hangs up, with more of it still on the way. (Windows forgets what it was told once the
/// connection is reset.)
#[cfg(unix)]
#[test]
fn what_a_server_said_before_it_hung_up_is_read_once_nothing_more_can_be_sent() {
    let mut secure = secured(|mut tls| {
        tls.read_exact(&mut [0; 1000]).unwrap();
        tls.write_all(b"552 5.3.4 Message too big\r\n").unwrap();
        tls.flush().unwrap();
    });
    let mut sent = 0;
    let failed = loop {
        if let Err(error) = secure.write_all(&[b'x'; 16_000]) {
            break error;
        }
        sent += 1;
        assert!(sent < 10_000, "a server that hung up takes no more");
    };
    let mut said = String::new();
    secure.read_to_string(&mut said).unwrap_or_default();
    assert_eq!(said, "552 5.3.4 Message too big\r\n", "after {sent} pieces: {failed}");
}
