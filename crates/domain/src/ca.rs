use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use time::{Duration, OffsetDateTime};

#[derive(Debug, thiserror::Error)]
pub enum CertError {
    #[error(transparent)]
    Rcgen(#[from] rcgen::Error),
}

/// A server certificate signed by an ember-managed `CertificateAuthority`,
/// ready to drop into the per-node k8s Secret alongside the CA's own
/// `ca.pem`.
pub struct IssuedCert {
    pub cert_pem: String,
    pub key_pem: String,
}

/// A single long-lived CA ember uses to sign every CLN node's server
/// certificate, so cert material stays under ember's control instead
/// of whatever `cln-grpc` would auto-generate per pod.
pub struct CertificateAuthority {
    ca_cert_pem: String,
    ca_key_pem: String,
}

impl CertificateAuthority {
    pub fn generate() -> Result<Self, CertError> {
        let mut params = CertificateParams::new(Vec::default())?;
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params
            .distinguished_name
            .push(DnType::CommonName, "ember-ca");
        params.key_usages.push(KeyUsagePurpose::DigitalSignature);
        params.key_usages.push(KeyUsagePurpose::KeyCertSign);
        params.key_usages.push(KeyUsagePurpose::CrlSign);
        (params.not_before, params.not_after) = validity_period(3650);

        let key_pair = KeyPair::generate()?;
        let cert = params.self_signed(&key_pair)?;

        Ok(Self {
            ca_cert_pem: cert.pem(),
            ca_key_pem: key_pair.serialize_pem(),
        })
    }

    pub fn from_pem(ca_cert_pem: impl Into<String>, ca_key_pem: impl Into<String>) -> Self {
        Self {
            ca_cert_pem: ca_cert_pem.into(),
            ca_key_pem: ca_key_pem.into(),
        }
    }

    pub fn ca_cert_pem(&self) -> &str {
        &self.ca_cert_pem
    }

    pub fn ca_key_pem(&self) -> &str {
        &self.ca_key_pem
    }

    /// Issues a server certificate for the grpc endpoint CLN's
    /// `cln-grpc` plugin will present inside `node_id`'s pod, valid for
    /// the in-cluster DNS name the k8s `Service` built in the
    /// `orchestrator` crate gives it.
    pub fn issue_server_cert(
        &self,
        node_id: &str,
        namespace: &str,
    ) -> Result<IssuedCert, CertError> {
        let dns_name = format!("cln-{node_id}.{namespace}.svc.cluster.local");
        let sans = vec![dns_name, "cln".to_string(), "localhost".to_string()];

        self.issue_leaf_cert(
            sans,
            "cln",
            &[
                ExtendedKeyUsagePurpose::ServerAuth,
                ExtendedKeyUsagePurpose::ClientAuth,
            ],
        )
    }

    /// Issues the single client certificate `ember-server` presents to
    /// every node's `cln-grpc` plugin. One shared identity is enough —
    /// the plugin only checks that a client cert chains to the CA it
    /// trusts (verified in Milestone 2), not which specific cert it is.
    pub fn issue_client_cert(&self) -> Result<IssuedCert, CertError> {
        self.issue_leaf_cert(
            Vec::default(),
            "ember-server",
            &[ExtendedKeyUsagePurpose::ClientAuth],
        )
    }

    fn issue_leaf_cert(
        &self,
        sans: Vec<String>,
        common_name: &str,
        extended_key_usages: &[ExtendedKeyUsagePurpose],
    ) -> Result<IssuedCert, CertError> {
        let mut params = CertificateParams::new(sans)?;
        params
            .distinguished_name
            .push(DnType::CommonName, common_name);
        params.use_authority_key_identifier_extension = true;
        params.key_usages.push(KeyUsagePurpose::DigitalSignature);
        params.key_usages.push(KeyUsagePurpose::KeyEncipherment);
        params
            .extended_key_usages
            .extend_from_slice(extended_key_usages);
        (params.not_before, params.not_after) = validity_period(825);

        let ca_key_pair = KeyPair::from_pem(&self.ca_key_pem)?;
        let issuer = Issuer::from_ca_cert_pem(&self.ca_cert_pem, ca_key_pair)?;

        let leaf_key = KeyPair::generate()?;
        let leaf_cert = params.signed_by(&leaf_key, &issuer)?;

        Ok(IssuedCert {
            cert_pem: leaf_cert.pem(),
            key_pem: leaf_key.serialize_pem(),
        })
    }
}

fn validity_period(days: i64) -> (OffsetDateTime, OffsetDateTime) {
    let not_before = OffsetDateTime::now_utc() - Duration::days(1);
    let not_after = OffsetDateTime::now_utc() + Duration::days(days);
    (not_before, not_after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issued_server_cert_is_signed_by_the_ca_and_covers_the_service_dns_name() {
        let ca = CertificateAuthority::generate().unwrap();
        let issued = ca.issue_server_cert("abc123", "ember-nodes").unwrap();

        let (_, server_cert) =
            x509_parser::pem::parse_x509_pem(issued.cert_pem.as_bytes()).unwrap();
        let server_cert = server_cert.parse_x509().unwrap();

        let (_, ca_cert) = x509_parser::pem::parse_x509_pem(ca.ca_cert_pem().as_bytes()).unwrap();
        let ca_cert = ca_cert.parse_x509().unwrap();

        server_cert
            .verify_signature(Some(ca_cert.public_key()))
            .expect("server cert must be signed by the CA");

        let sans: Vec<String> = server_cert
            .subject_alternative_name()
            .unwrap()
            .unwrap()
            .value
            .general_names
            .iter()
            .map(|n| n.to_string())
            .collect();
        assert!(sans
            .iter()
            .any(|s| s.contains("cln-abc123.ember-nodes.svc.cluster.local")));
    }

    #[test]
    fn issued_client_cert_is_signed_by_the_ca() {
        let ca = CertificateAuthority::generate().unwrap();
        let issued = ca.issue_client_cert().unwrap();

        let (_, client_cert) =
            x509_parser::pem::parse_x509_pem(issued.cert_pem.as_bytes()).unwrap();
        let client_cert = client_cert.parse_x509().unwrap();
        let (_, ca_cert) = x509_parser::pem::parse_x509_pem(ca.ca_cert_pem().as_bytes()).unwrap();
        let ca_cert = ca_cert.parse_x509().unwrap();

        client_cert
            .verify_signature(Some(ca_cert.public_key()))
            .expect("client cert must be signed by the CA");
    }

    #[test]
    fn ca_round_trips_through_pem() {
        let ca = CertificateAuthority::generate().unwrap();
        let reloaded = CertificateAuthority::from_pem(ca.ca_cert_pem(), ca.ca_key_pem());

        // A cert issued by the reloaded CA must still chain to the original CA's cert.
        let issued = reloaded.issue_server_cert("def456", "ember-nodes").unwrap();
        let (_, server_cert) =
            x509_parser::pem::parse_x509_pem(issued.cert_pem.as_bytes()).unwrap();
        let server_cert = server_cert.parse_x509().unwrap();
        let (_, ca_cert) = x509_parser::pem::parse_x509_pem(ca.ca_cert_pem().as_bytes()).unwrap();
        let ca_cert = ca_cert.parse_x509().unwrap();

        server_cert
            .verify_signature(Some(ca_cert.public_key()))
            .expect("server cert must still chain to the original CA");
    }
}
