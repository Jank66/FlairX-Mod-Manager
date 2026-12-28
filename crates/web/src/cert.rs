//! The certificate. FlairX makes an authority of its own, once, and with it
//! certificates for the address the computer has now. Who installs the
//! authority on a phone sees no warning any more.
//!
//! The authority can vouch for private addresses and names in `.local` alone,
//! so its key is worth nothing on the internet.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use chrono::{Datelike, Days, Local, NaiveDate};
use flairx_core::fsx;
use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType, ExtendedKeyUsagePurpose, GeneralSubtree,
    IsCa, Issuer, KeyPair, KeyUsagePurpose, NameConstraints,
};
use rustls::ServerConfig;
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// For everyone to have, while the folder `private` is for nobody.
pub const AUTHORITY: &str = "FlairX-CA.crt";
/// A certificate of the user comes before the one of FlairX.
const OWN: [&str; 2] = ["own.crt", "own.key"];

/// Phones refuse certificates that are good for much longer.
const DAYS: u64 = 397;
const RENEW: u64 = 30;

pub struct Certificate {
    pub config: Arc<ServerConfig>,
    /// SHA-256 of the authority, to compare; `None` with an own certificate.
    pub fingerprint: Option<String>,
    /// Names in an own certificate.
    pub names: Vec<String>,
}

/// What the certificate in `private` was made for.
#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Made {
    names: Vec<String>,
    until: NaiveDate,
    /// Of the authority that signed it.
    by: String,
}

/// The certificate for `names`, addresses among them. `dir` is `Settings/Web`.
pub fn get(dir: &Path, names: &[String]) -> Result<Certificate> {
    let [cert, key] = OWN.map(|f| dir.join(f));
    if cert.is_file() && key.is_file() {
        let names = names_in(&cert)?;
        return Ok(Certificate { config: config(&cert, &key)?, fingerprint: None, names });
    }
    let private = dir.join("private");
    private_dir(&private)?;
    let (issuer, fingerprint) = authority(dir, &private)?;
    let [cert, key, made] = ["server.crt", "server.key", "server.json"].map(|f| private.join(f));
    let today = Local::now().date_naive();
    let known: Made = fs::read(&made).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    let good = known.names == names && known.by == fingerprint && known.until > today + Days::new(RENEW);
    if !good || !cert.is_file() || !key.is_file() {
        let own = KeyPair::generate()?;
        let mut p = CertificateParams::new(names)?;
        p.distinguished_name = named("FlairX");
        p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        p.use_authority_key_identifier_extension = true;
        let until = today + Days::new(DAYS);
        valid(&mut p, today - Days::new(1), until);
        write_private(&key, &own.serialize_pem())?;
        fsx::write_atomic(&cert, p.signed_by(&own, &issuer)?.pem())?;
        let new = Made { names: names.to_vec(), until, by: fingerprint.clone() };
        fsx::write_atomic(&made, serde_json::to_vec(&new)?)?;
        log::info!("a new certificate for {}", names.join(", "));
    }
    Ok(Certificate { config: config(&cert, &key)?, fingerprint: Some(fingerprint), names: vec![] })
}

fn named(name: &str) -> DistinguishedName {
    let mut n = DistinguishedName::new();
    n.push(DnType::CommonName, name);
    n
}

fn valid(p: &mut CertificateParams, from: NaiveDate, until: NaiveDate) {
    p.not_before = rcgen::date_time_ymd(from.year(), from.month() as u8, from.day() as u8);
    p.not_after = rcgen::date_time_ymd(until.year(), until.month() as u8, until.day() as u8);
}

/// The key of the authority with its certificate, made where there is none.
fn authority(dir: &Path, private: &Path) -> Result<(Issuer<'static, KeyPair>, String)> {
    let (cert, key, name) = (dir.join(AUTHORITY), private.join("ca.key"), private.join("ca.name"));
    let read = || Some((fs::read_to_string(&key).ok()?, fs::read_to_string(&name).ok()?, fingerprint(&cert).ok()?));
    if let Some((k, n, print)) = read() {
        let mut p = CertificateParams::default();
        p.distinguished_name = named(n.trim());
        p.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        return Ok((Issuer::new(p, KeyPair::from_pem(&k)?), print));
    }
    let own = KeyPair::generate()?;
    // Several computers may have one, and a phone lists them by name.
    let id: String = Sha256::digest(own.public_key_raw()).iter().take(2).map(|b| format!("{b:02X}")).collect();
    let title = format!("FlairX local panel {id}");
    let mut p = CertificateParams::default();
    p.distinguished_name = named(&title);
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    p.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let net = |ip: [u8; 4], bits| GeneralSubtree::IpAddress(CidrSubnet::from_v4_prefix(ip, bits));
    p.name_constraints = Some(NameConstraints {
        permitted_subtrees: vec![
            net([10, 0, 0, 0], 8),
            net([172, 16, 0, 0], 12),
            net([192, 168, 0, 0], 16),
            net([169, 254, 0, 0], 16),
            net([127, 0, 0, 0], 8),
            GeneralSubtree::DnsName("local".into()),
        ],
        excluded_subtrees: vec![],
    });
    let today = Local::now().date_naive();
    valid(&mut p, today - Days::new(1), today + Days::new(3650));
    write_private(&key, &own.serialize_pem())?;
    fsx::write_atomic(&name, &title)?;
    fsx::write_atomic(&cert, p.self_signed(&own)?.pem())?;
    log::info!("a new authority: {title}");
    Ok((Issuer::new(p, own), fingerprint(&cert)?))
}

fn fingerprint(cert: &Path) -> Result<String> {
    let der = CertificateDer::from_pem_file(cert)?;
    Ok(Sha256::digest(&der).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":"))
}

/// The authority as phones want it.
pub fn authority_der(dir: &Path) -> Option<Vec<u8>> {
    CertificateDer::from_pem_file(dir.join(AUTHORITY)).ok().map(|c| c.to_vec())
}

fn names_in(cert: &Path) -> Result<Vec<String>> {
    let der = CertificateDer::from_pem_file(cert)?;
    let cert = webpki::EndEntityCert::try_from(&der)?;
    Ok(cert.valid_dns_names().map(str::to_lowercase).collect())
}

/// Keys are for the user who runs the program. On Windows the folder says so.
fn write_private(file: &Path, text: &str) -> Result<()> {
    fsx::write_atomic(file, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(file, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

fn private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Before a key is in it, so nobody sees one for a moment.
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(aws_lc_rs::default_provider())
}

fn config(cert: &Path, key: &Path) -> Result<Arc<ServerConfig>> {
    let chain = CertificateDer::pem_file_iter(cert)?.collect::<std::result::Result<Vec<_>, _>>()?;
    let key = PrivateKeyDer::from_pem_file(key)?;
    let mut c = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(chain, key)?;
    c.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{ServerName, UnixTime};
    use rustls::{RootCertStore, client::WebPkiServerVerifier};

    /// Whether somebody who has the authority takes the certificate for `name`.
    fn is_trusted(dir: &Path, cert: &Path, name: &str) -> bool {
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from_pem_file(dir.join(AUTHORITY)).unwrap()).unwrap();
        let v = WebPkiServerVerifier::builder_with_provider(roots.into(), provider()).build().unwrap();
        let cert = CertificateDer::from_pem_file(cert).unwrap();
        let name = ServerName::try_from(name).unwrap();
        use rustls::client::danger::ServerCertVerifier;
        v.verify_server_cert(&cert, &[], &name, &[], UnixTime::now()).is_ok()
    }

    #[test]
    fn certificates_for_the_local_network() {
        let t = tempfile::tempdir().unwrap();
        let names = |ip: &str| [ip.to_owned(), "game-pc.local".to_owned()];
        let server = t.path().join("private/server.crt");
        let first = get(t.path(), &names("192.168.1.5")).unwrap();
        assert!(is_trusted(t.path(), &server, "192.168.1.5") && is_trusted(t.path(), &server, "game-pc.local"));
        assert!(!is_trusted(t.path(), &server, "192.168.1.6"));
        let old = fs::read(&server).unwrap();
        get(t.path(), &names("192.168.1.5")).unwrap();
        assert_eq!(fs::read(&server).unwrap(), old, "the same address, the same certificate");
        // Another address: a new certificate, and phones know the authority still.
        let second = get(t.path(), &names("10.0.0.9")).unwrap();
        assert!(first.fingerprint == second.fingerprint && is_trusted(t.path(), &server, "10.0.0.9"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for (file, mode) in [("", 0o700), ("ca.key", 0o600), ("server.key", 0o600)] {
                let have = t.path().join("private").join(file).metadata().unwrap().permissions().mode();
                assert_eq!(have & 0o777, mode, "{file}");
            }
        }
    }

    #[test]
    fn the_authority_is_worth_nothing_on_the_internet() {
        let t = tempfile::tempdir().unwrap();
        for name in ["example.com", "8.8.8.8"] {
            get(t.path(), &[name.to_owned()]).unwrap();
            assert!(!is_trusted(t.path(), &t.path().join("private/server.crt"), name), "{name}");
        }
    }

    #[test]
    fn an_own_certificate_comes_first() {
        let t = tempfile::tempdir().unwrap();
        let own = rcgen::generate_simple_self_signed(vec!["mods.example.org".into()]).unwrap();
        fs::write(t.path().join(OWN[0]), own.cert.pem()).unwrap();
        fs::write(t.path().join(OWN[1]), own.signing_key.serialize_pem()).unwrap();
        let c = get(t.path(), &["192.168.1.5".into()]).unwrap();
        assert!(c.fingerprint.is_none() && c.names == ["mods.example.org"]);
        fs::write(t.path().join(OWN[1]), "nothing").unwrap();
        assert!(get(t.path(), &["192.168.1.5".into()]).is_err());
    }
}
