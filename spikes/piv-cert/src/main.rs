//! M0 spike for D4: which library builds the PIV certificate for slot 9a?
//!
//! Makes the same certificate twice, once with each candidate:
//! a P-256 key generated in memory, self-signed, CN=Ana Pérez,
//! valid 10 years, key usage "digital signature".
//!
//! Writes out/<library>-cert.pem and out/<library>-key.pem.
//! Throwaway test keys only: the real app never writes a key to disk.

use std::fs;

const SUBJECT_CN: &str = "Ana Pérez";
const TEN_YEARS_DAYS: i64 = 3650;

fn main() {
    fs::create_dir_all("out").expect("create out/");
    with_rcgen();
    with_x509_cert();
    println!("wrote out/rcgen-cert.pem, out/rcgen-key.pem");
    println!("wrote out/x509-cert-cert.pem, out/x509-cert-key.pem");
}

// ---------- Candidate 1: rcgen ----------

fn with_rcgen() {
    use rcgen::{
        CertificateParams, DistinguishedName, DnType, KeyPair, KeyUsagePurpose,
        PKCS_ECDSA_P256_SHA256,
    };
    use time::{Duration, OffsetDateTime};

    // 1. Key pair, in memory.
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).expect("generate P-256 key");

    // 2. What goes in the certificate.
    let mut params = CertificateParams::default();
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, SUBJECT_CN);
    params.distinguished_name = name;
    let now = OffsetDateTime::now_utc();
    params.not_before = now;
    params.not_after = now + Duration::days(TEN_YEARS_DAYS);
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    // Serial number: left empty, rcgen derives it from the public key.

    // 3. Sign it with its own key.
    let cert = params.self_signed(&key).expect("self-sign");

    fs::write("out/rcgen-cert.pem", cert.pem()).expect("write cert");
    fs::write("out/rcgen-key.pem", key.serialize_pem()).expect("write key");
}

// ---------- Candidate 2: x509-cert (RustCrypto) ----------

fn with_x509_cert() {
    use p256::ecdsa::{DerSignature, SigningKey};
    use p256::elliptic_curve::Generate;
    use p256::pkcs8::{EncodePrivateKey, LineEnding};
    use std::str::FromStr;
    use x509_cert::builder::{Builder, CertificateBuilder};
    use x509_cert::der::EncodePem;
    use x509_cert::name::Name;
    use x509_cert::serial_number::SerialNumber;
    use x509_cert::spki::SubjectPublicKeyInfoOwned;
    use x509_cert::time::Validity;

    // 1. Key pair, in memory.
    let secret = p256::SecretKey::generate();
    let signer = SigningKey::from(&secret);
    let public_key = SubjectPublicKeyInfoOwned::from_key(signer.verifying_key())
        .expect("encode public key");

    // 2. What goes in the certificate.
    let subject = Name::from_str(&format!("CN={SUBJECT_CN}")).expect("parse name");
    let mut serial = [0u8; 20];
    getrandom::fill(&mut serial).expect("random serial");
    serial[0] &= 0x7f; // must be a positive number
    let serial = SerialNumber::new(&serial).expect("serial number");
    let ten_years = std::time::Duration::from_secs(TEN_YEARS_DAYS as u64 * 24 * 60 * 60);
    let validity = Validity::from_now(ten_years).expect("validity");

    // 3. Sign it with its own key. x509-cert 0.3 needs a "profile" that says
    //    who the issuer is and which extensions to add; see SelfSigned below.
    let builder = CertificateBuilder::new(SelfSigned { subject }, serial, validity, public_key)
        .expect("certificate builder");
    let cert = builder.build::<_, DerSignature>(&signer).expect("self-sign");

    let cert_pem = cert.to_pem(LineEnding::LF).expect("cert to PEM");
    let key_pem = secret.to_pkcs8_pem(LineEnding::LF).expect("key to PEM");
    fs::write("out/x509-cert-cert.pem", cert_pem).expect("write cert");
    fs::write("out/x509-cert-key.pem", key_pem.as_bytes()).expect("write key");
}

/// Self-signed certificate: issuer = subject, only the key usage extension.
struct SelfSigned {
    subject: x509_cert::name::Name,
}

impl x509_cert::builder::profile::BuilderProfile for SelfSigned {
    fn get_issuer(&self, subject: &x509_cert::name::Name) -> x509_cert::name::Name {
        subject.clone()
    }

    fn get_subject(&self) -> x509_cert::name::Name {
        self.subject.clone()
    }

    fn build_extensions(
        &self,
        _spk: x509_cert::spki::SubjectPublicKeyInfoRef<'_>,
        _issuer_spk: x509_cert::spki::SubjectPublicKeyInfoRef<'_>,
        tbs: &x509_cert::certificate::TbsCertificate,
    ) -> x509_cert::builder::Result<Vec<x509_cert::ext::Extension>> {
        use x509_cert::ext::ToExtension;
        use x509_cert::ext::pkix::{KeyUsage, KeyUsages};

        let mut extensions = Vec::new();
        let key_usage = KeyUsage(KeyUsages::DigitalSignature.into());
        extensions.push(key_usage.to_extension(tbs.subject(), &extensions)?);
        Ok(extensions)
    }
}
