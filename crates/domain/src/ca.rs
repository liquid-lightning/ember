use rcgen::{
    BasicConstraints, CertificateParams, CertificateSigningRequestParams, DnType,
    ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose,
};
use time::{Duration, OffsetDateTime};

#[derive(Debug, thiserror::Error)]
pub enum CertError {
    #[error(transparent)]
    Rcgen(#[from] rcgen::Error),
}

/// CN of the swap node's client certificate for `ember.wake.v1.Wake`
/// (`CertificateAuthority::issue_swap_waker_cert`).
pub const SWAP_WAKER_CN: &str = "ember-swap-waker";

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
    /// `scheduler` crate gives it.
    pub fn issue_server_cert(
        &self,
        node_id: &str,
        namespace: &str,
    ) -> Result<IssuedCert, CertError> {
        self.issue_service_server_cert(&format!("cln-{node_id}"), namespace)
    }

    /// Like [`Self::issue_server_cert`], for a CLN pod behind any k8s
    /// `Service` name - the operator-managed swap-service node
    /// (the infra repo's cln-swap manifest, Service `cln-swap`), whose cln-grpc
    /// `ember-server`'s explorer reads gossip and swap records from.
    pub fn issue_service_server_cert(
        &self,
        service: &str,
        namespace: &str,
    ) -> Result<IssuedCert, CertError> {
        let dns_name = format!("{service}.{namespace}.svc.cluster.local");
        let sans = vec![
            dns_name,
            service.to_string(),
            "cln".to_string(),
            "localhost".to_string(),
        ];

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

    /// Issues the server certificate `ember-server`'s own public gRPC
    /// listener presents to callers (mobile clients, `ember-client`), valid
    /// for whatever hostnames it's reachable at. Distinct from
    /// [`Self::issue_server_cert`], which is for node pods.
    pub fn issue_listener_cert(&self, sans: Vec<String>) -> Result<IssuedCert, CertError> {
        self.issue_leaf_cert(sans, "ember-server", &[ExtendedKeyUsagePurpose::ServerAuth])
    }

    /// Counter-signs a caller-submitted CSR into a client certificate used
    /// for mTLS authentication against the public listener, **ignoring**
    /// whatever subject/extensions the CSR itself requested — only the
    /// public key it carries is trusted; `common_name` and
    /// `extended_key_usages` are set by the caller of this method (ember's
    /// own server code), never by the CSR, so identity (which node a device
    /// cert's CN claims to be) is always server-assigned. The private key
    /// never leaves the submitter, so the returned [`IssuedCert::key_pem`]
    /// is always empty.
    pub fn sign_csr(
        &self,
        csr_pem: &str,
        common_name: &str,
        extended_key_usages: &[ExtendedKeyUsagePurpose],
    ) -> Result<IssuedCert, CertError> {
        let requested = CertificateSigningRequestParams::from_pem(csr_pem)?;

        let mut params = CertificateParams::new(Vec::<String>::new())?;
        params
            .distinguished_name
            .push(DnType::CommonName, common_name);
        params.use_authority_key_identifier_extension = true;
        params.key_usages.push(KeyUsagePurpose::DigitalSignature);
        params
            .extended_key_usages
            .extend_from_slice(extended_key_usages);
        (params.not_before, params.not_after) = validity_period(825);

        let signed = CertificateSigningRequestParams {
            params,
            public_key: requested.public_key,
        };

        let ca_key_pair = KeyPair::from_pem(&self.ca_key_pem)?;
        let issuer = Issuer::from_ca_cert_pem(&self.ca_cert_pem, ca_key_pair)?;
        let cert = signed.signed_by(&issuer)?;

        Ok(IssuedCert {
            cert_pem: cert.pem(),
            key_pem: String::new(),
        })
    }

    /// Issues the client certificate the swap-service node's
    /// wakeup-plugin presents to ember-server's internal mTLS listener
    /// to call `ember.wake.v1.Wake` (see `ember-cli gen-swap-certs`). Its
    /// CN is the whole authorization: the Wake service accepts no other.
    pub fn issue_swap_waker_cert(&self) -> Result<IssuedCert, CertError> {
        self.issue_leaf_cert(
            Vec::default(),
            SWAP_WAKER_CN,
            &[ExtendedKeyUsagePurpose::ClientAuth],
        )
    }

    /// Issues the one static "app" identity `ember-client` bakes into its
    /// own binary (see `ember-client/.resources/tls/VENDORED.md`) and
    /// presents for the pre-auth mTLS connection `GetChallenge`/`Register`/
    /// `Recover` run over, before any per-node device cert exists —
    /// Greenlight's `Nobody` identity, for the same reason: the public
    /// listener requires *some* valid client cert to open a connection at
    /// all, even for calls that don't need to prove anything beyond "a
    /// legitimate app build is asking". Generated once (see `ember-cli
    /// gen-app-cert`), not minted per install.
    pub fn issue_app_cert(&self) -> Result<IssuedCert, CertError> {
        self.issue_leaf_cert(
            Vec::default(),
            "ember-app",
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
    fn service_server_cert_covers_the_services_dns_name() {
        let ca = CertificateAuthority::generate().unwrap();
        let issued = ca
            .issue_service_server_cert("cln-swap", "ember-nodes")
            .unwrap();
        let (_, pem) = x509_parser::pem::parse_x509_pem(issued.cert_pem.as_bytes()).unwrap();
        let cert = pem.parse_x509().unwrap();
        let sans: Vec<String> = cert
            .subject_alternative_name()
            .unwrap()
            .unwrap()
            .value
            .general_names
            .iter()
            .map(|n| n.to_string())
            .collect();
        assert!(
            sans.iter()
                .any(|s| s.contains("cln-swap.ember-nodes.svc.cluster.local")),
            "{sans:?}"
        );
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
    fn sign_csr_issues_a_cert_with_the_server_chosen_cn_not_the_csrs_own_subject() {
        let ca = CertificateAuthority::generate().unwrap();

        // Build a CSR the way a device would: its own keypair, and a
        // subject it has no business choosing ("someone-elses-node").
        let device_key = KeyPair::generate().unwrap();
        let mut csr_params = CertificateParams::new(Vec::<String>::new()).unwrap();
        csr_params
            .distinguished_name
            .push(DnType::CommonName, "someone-elses-node");
        let csr_pem = csr_params
            .serialize_request(&device_key)
            .unwrap()
            .pem()
            .unwrap();

        let issued = ca
            .sign_csr(
                &csr_pem,
                "/nodes/abc123/device",
                &[ExtendedKeyUsagePurpose::ClientAuth],
            )
            .unwrap();
        // The private key never left the device; ember never saw it.
        assert!(issued.key_pem.is_empty());

        let (_, device_cert) =
            x509_parser::pem::parse_x509_pem(issued.cert_pem.as_bytes()).unwrap();
        let device_cert = device_cert.parse_x509().unwrap();
        let (_, ca_cert) = x509_parser::pem::parse_x509_pem(ca.ca_cert_pem().as_bytes()).unwrap();
        let ca_cert = ca_cert.parse_x509().unwrap();

        device_cert
            .verify_signature(Some(ca_cert.public_key()))
            .expect("device cert must be signed by the CA");
        assert_eq!(device_cert.subject().to_string(), "CN=/nodes/abc123/device");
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
