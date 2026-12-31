// SPDX-License-Identifier: GPL-3.0-only
//! TLS as KDE Connect does it: every device has a self-signed certificate whose common name is its
//! device ID. There is no CA: an unpaired device is trusted for nothing, and once paired its
//! certificate is pinned, so later connections must show exactly that certificate (and hold its key,
//! which the handshake proves). Both sides always show their certificate.
//!
//! The roles are reversed on the main connection: the device that opened the TCP connection is the
//! TLS server, the one that accepted it the TLS client. Payload connections are the usual way round.

use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme};
use sha2::Digest;

/// This device's ID, certificate and key.
#[derive(Clone)]
pub struct Identity {
    pub device_id: String,
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
}

impl Identity {
    /// A new device ID (32 hex digits, like KDE Connect's), a P-256 key and a self-signed
    /// certificate for it (CN = the ID, O = KDE, OU = KDE Connect), valid from a year ago for 10 years.
    pub fn generate() -> anyhow::Result<Self> {
        let device_id = uuid::Uuid::new_v4().simple().to_string();
        Self::generate_for(&device_id)
    }

    pub fn generate_for(device_id: &str) -> anyhow::Result<Self> {
        let key = rcgen::KeyPair::generate()?;
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new())?;
        params.distinguished_name = rcgen::DistinguishedName::new();
        params.distinguished_name.push(rcgen::DnType::CommonName, device_id);
        params.distinguished_name.push(rcgen::DnType::OrganizationName, "KDE");
        params.distinguished_name.push(rcgen::DnType::OrganizationalUnitName, "KDE Connect");
        let mut serial = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut serial);
        serial[0] &= 0x7f;
        params.serial_number = Some(rcgen::SerialNumber::from_slice(&serial));
        let year = 1970 + (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) / 31_556_952) as i32;
        params.not_before = rcgen::date_time_ymd(year - 1, 1, 1);
        params.not_after = rcgen::date_time_ymd(year + 10, 1, 1);
        let cert = params.self_signed(&key)?;
        Ok(Self { device_id: device_id.to_string(), cert_der: cert.der().to_vec(), key_der: key.serialize_der() })
    }

    fn key(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key_der.clone()))
    }

    fn cert(&self) -> CertificateDer<'static> {
        CertificateDer::from(self.cert_der.clone())
    }
}

/// SHA-256 of a certificate as KDE Connect's "Encryption info" shows it (aa:bb:…).
pub fn fingerprint(cert_der: &[u8]) -> String {
    // (Compared by eye: in groups of four, so that a line never ends inside one.)
    sha2::Sha256::digest(cert_der).chunks(4).map(|c| c.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":")).collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------- a little DER

/// (tag, header length, content length) of the element at the start of `b`.
fn der_head(b: &[u8]) -> Option<(u8, usize, usize)> {
    let tag = *b.first()?;
    let l0 = *b.get(1)? as usize;
    if l0 < 0x80 {
        return Some((tag, 2, l0));
    }
    let n = l0 & 0x7f;
    if n == 0 || n > 4 {
        return None;
    }
    let mut len = 0usize;
    for i in 0..n {
        len = (len << 8) | *b.get(2 + i)? as usize;
    }
    Some((tag, 2 + n, len))
}

/// The element at the start of `b`: (tag, its whole encoding, its content, what follows).
fn der_take(b: &[u8]) -> Option<(u8, &[u8], &[u8], &[u8])> {
    let (tag, h, n) = der_head(b)?;
    if b.len() < h + n {
        return None;
    }
    Some((tag, &b[..h + n], &b[h..h + n], &b[h + n..]))
}

/// The certificate's tbsCertificate fields: (subject, subjectPublicKeyInfo) as whole encodings.
fn tbs_fields(cert: &[u8]) -> Option<(&[u8], &[u8])> {
    let (_, _, c, _) = der_take(cert)?;
    let (_, _, tbs, _) = der_take(c)?;
    let mut rest = tbs;
    let (tag, _, _, r) = der_take(rest)?;
    if tag == 0xA0 {
        rest = r; // version
        let (_, _, _, r) = der_take(rest)?; // serial
        rest = r;
    } else {
        rest = r; // that was the serial
    }
    let (_, _, _, r) = der_take(rest)?; // signature algorithm
    let (_, _, _, r) = der_take(r)?; // issuer
    let (_, _, _, r) = der_take(r)?; // validity
    let (_, subject, _, r) = der_take(r)?;
    let (_, spki, _, _) = der_take(r)?;
    Some((subject, spki))
}

/// The DER SubjectPublicKeyInfo (what Java's PublicKey.getEncoded() and Qt's publicKey().toDer() give).
pub fn public_key(cert: &[u8]) -> Option<Vec<u8>> {
    tbs_fields(cert).map(|(_, k)| k.to_vec())
}

/// The certificate's common name (KDE Connect puts the device ID there).
pub fn common_name(cert: &[u8]) -> Option<String> {
    let (subject, _) = tbs_fields(cert)?;
    let (_, _, mut sets, _) = der_take(subject)?;
    while !sets.is_empty() {
        let (_, _, set, r) = der_take(sets)?;
        sets = r;
        let (_, _, atv, _) = der_take(set)?;
        let (_, _, oid, r) = der_take(atv)?;
        if oid == [0x55, 0x04, 0x03] {
            let (_, _, v, _) = der_take(r)?;
            return String::from_utf8(v.to_vec()).ok();
        }
    }
    None
}

/// The 8-character code both screens show while pairing: SHA-256 over the two public keys (the
/// larger first) and the request's timestamp, as KDE Connect 1.x+ (protocol 8) computes it.
pub fn verification_key(mine: &[u8], theirs: &[u8], timestamp: i64) -> String {
    let (Some(mut a), Some(mut b)) = (public_key(mine), public_key(theirs)) else { return "--------".into() };
    if a < b {
        std::mem::swap(&mut a, &mut b);
    }
    let mut h = sha2::Sha256::new();
    h.update(&a);
    h.update(&b);
    h.update(timestamp.to_string().as_bytes());
    hex::encode_upper(&h.finalize()[..4])
}


fn ssh_string(out: &mut Vec<u8>, b: &[u8]) {
    out.extend((b.len() as u32).to_be_bytes());
    out.extend(b);
}

fn ssh_mpint(out: &mut Vec<u8>, b: &[u8]) {
    let b = {
        let mut i = 0;
        while i + 1 < b.len() && b[i] == 0 {
            i += 1;
        }
        &b[i..]
    };
    if b.first().is_some_and(|x| x & 0x80 != 0) {
        let mut v = vec![0u8];
        v.extend(b);
        ssh_string(out, &v);
    } else {
        ssh_string(out, b);
    }
}

/// The certificate's public key as an OpenSSH authorized_keys key ("ecdsa-sha2-nistp256 AAAA…",
/// "ssh-rsa AAAA…"), for letting a paired computer log in to the phone's SSH server with its
/// KDE Connect key (what KDE Connect's SFTP browsing does).
pub fn openssh_key(cert: &[u8]) -> Option<String> {
    use base64::Engine;
    let spki = public_key(cert)?;
    let (_, _, c, _) = der_take(&spki)?;
    let (_, _, alg, rest) = der_take(c)?;
    let (_, _, bits, _) = der_take(rest)?;
    let key = bits.get(1..)?; // skip the unused-bits byte
    let (_, _, oid, params) = der_take(alg)?;
    let mut blob = vec![];
    let name = match oid {
        // id-ecPublicKey: the curve is the parameter
        [0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01] => {
            let (_, _, curve, _) = der_take(params)?;
            let (kind, short) = match curve {
                [0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07] => ("ecdsa-sha2-nistp256", "nistp256"),
                [0x2b, 0x81, 0x04, 0x00, 0x22] => ("ecdsa-sha2-nistp384", "nistp384"),
                [0x2b, 0x81, 0x04, 0x00, 0x23] => ("ecdsa-sha2-nistp521", "nistp521"),
                _ => return None,
            };
            ssh_string(&mut blob, kind.as_bytes());
            ssh_string(&mut blob, short.as_bytes());
            ssh_string(&mut blob, key);
            kind
        }
        // rsaEncryption: SEQUENCE { n, e }
        [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01] => {
            let (_, _, seq, _) = der_take(key)?;
            let (_, _, n, rest) = der_take(seq)?;
            let (_, _, e, _) = der_take(rest)?;
            ssh_string(&mut blob, b"ssh-rsa");
            ssh_mpint(&mut blob, e);
            ssh_mpint(&mut blob, n);
            "ssh-rsa"
        }
        // Ed25519
        [0x2b, 0x65, 0x70] => {
            ssh_string(&mut blob, b"ssh-ed25519");
            ssh_string(&mut blob, key);
            "ssh-ed25519"
        }
        _ => return None,
    };
    Some(format!("{name} {}", base64::engine::general_purpose::STANDARD.encode(blob)))
}

// ---------------------------------------------------------------- rustls

#[allow(deprecated)]
pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Takes any certificate: who the peer is gets checked after the handshake (its certificate
/// against the device ID it claims, and against the pinned one once paired).
#[derive(Debug)]
struct AnyCert {
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for AnyCert {
    fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

impl ClientCertVerifier for AnyCert {
    fn offer_client_auth(&self) -> bool {
        true
    }
    fn client_auth_mandatory(&self) -> bool {
        true
    }
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: UnixTime) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

pub fn server_config(id: &Identity) -> anyhow::Result<Arc<rustls::ServerConfig>> {
    let p = provider();
    let cfg = rustls::ServerConfig::builder_with_provider(p.clone())
        .with_safe_default_protocol_versions()?
        .with_client_cert_verifier(Arc::new(AnyCert { provider: p }))
        .with_single_cert(vec![id.cert()], id.key())?;
    Ok(Arc::new(cfg))
}

pub fn client_config(id: &Identity) -> anyhow::Result<Arc<rustls::ClientConfig>> {
    let p = provider();
    let cfg = rustls::ClientConfig::builder_with_provider(p.clone())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyCert { provider: p }))
        .with_client_auth_cert(vec![id.cert()], id.key())?;
    Ok(Arc::new(cfg))
}

/// The name for a TLS client connection: the peer's device ID when it's a valid DNS label (no SNI
/// for anything else), as Qt and Android don't look at it.
pub fn server_name(device_id: &str) -> ServerName<'static> {
    let label = device_id.to_ascii_lowercase().replace('_', "-");
    ServerName::try_from(label).unwrap_or_else(|_| ServerName::try_from("kdeconnect").expect("name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fingerprint_stands_in_groups() {
        // (SHA-256 of nothing.)
        assert_eq!(fingerprint(b""), "e3:b0:c4:42 98:fc:1c:14 9a:fb:f4:c8 99:6f:b9:24 27:ae:41:e4 64:9b:93:4c a4:95:99:1b 78:52:b8:55");
    }

    #[test]
    fn identity_and_der() {
        let a = Identity::generate().unwrap();
        assert_eq!(a.device_id.len(), 32);
        assert_eq!(common_name(&a.cert_der).as_deref(), Some(a.device_id.as_str()));
        let k = public_key(&a.cert_der).unwrap();
        assert_eq!(k[0], 0x30);
        server_config(&a).unwrap();
        client_config(&a).unwrap();
        let b = Identity::generate().unwrap();
        let v1 = verification_key(&a.cert_der, &b.cert_der, 1700000000);
        let v2 = verification_key(&b.cert_der, &a.cert_der, 1700000000);
        assert_eq!(v1, v2);
        assert_eq!(v1.len(), 8);
        assert_ne!(v1, verification_key(&a.cert_der, &b.cert_der, 1700000001));
        assert!(openssh_key(&a.cert_der).unwrap().starts_with("ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABB"));
    }

    /// LINKCTRL_TEST_CERT=cert.pem LINKCTRL_TEST_SSH_KEY="ssh-… AAAA…": the same key as ssh-keygen -y gives.
    #[test]
    fn openssh_key_matches_ssh_keygen() {
        let (Ok(pem), Ok(want)) = (hook!("LINKCTRL_TEST_CERT"), hook!("LINKCTRL_TEST_SSH_KEY")) else { return };
        use base64::Engine;
        let text = std::fs::read_to_string(pem).unwrap();
        let b64: String = text.lines().filter(|l| !l.starts_with("-----")).collect();
        let der = base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
        assert_eq!(openssh_key(&der).unwrap(), want.split_whitespace().take(2).collect::<Vec<_>>().join(" "));
    }
}
