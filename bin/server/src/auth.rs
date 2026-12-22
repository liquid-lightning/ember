use tonic::{Request, Status};
use uuid::Uuid;

/// CN format ember stamps onto every device certificate it issues (see
/// `scheduler_service.rs`'s use of `domain::ca::CertificateAuthority::sign_csr`).
/// Deliberately server-assigned, never taken from the CSR's own subject —
/// see `CertificateAuthority::sign_csr`'s docs.
const DEVICE_CN_PREFIX: &str = "/nodes/";
const DEVICE_CN_SUFFIX: &str = "/device";

/// Extracts the caller's own node id from its mTLS client certificate.
///
/// The public listener (`main.rs`) requires every connection to present a
/// certificate chaining to ember's CA before a request reaches here at
/// all — this only distinguishes *which* identity that cert carries.
/// `GetChallenge`/`Register`/`Recover` don't call this: any cert valid
/// enough to open the connection (including the baked-in pre-auth "app"
/// identity `ember-client` ships, which has no `/nodes/.../device` CN) is
/// enough for those. Every other RPC — node-lifecycle calls here and the
/// `cln.Node` proxy — calls this to find out which node the caller is
/// actually allowed to touch, replacing the old unverified `x-user-id`
/// header with the server's own CA-backed judgment about caller identity.
pub fn device_node_id<T>(request: &Request<T>) -> Result<Uuid, Status> {
    let certs = request
        .peer_certs()
        .ok_or_else(|| Status::unauthenticated("no client certificate presented"))?;
    let leaf = certs
        .first()
        .ok_or_else(|| Status::unauthenticated("empty client certificate chain"))?;

    let (_, cert) = x509_parser::parse_x509_certificate(leaf)
        .map_err(|e| Status::unauthenticated(format!("invalid client certificate: {e}")))?;

    let cn = cert
        .subject()
        .iter_common_name()
        .next()
        .and_then(|cn| cn.as_str().ok())
        .ok_or_else(|| Status::unauthenticated("client certificate has no CN"))?;

    let node_id = cn
        .strip_prefix(DEVICE_CN_PREFIX)
        .and_then(|rest| rest.strip_suffix(DEVICE_CN_SUFFIX))
        .ok_or_else(|| Status::permission_denied("not a device certificate"))?;

    Uuid::parse_str(node_id)
        .map_err(|_| Status::internal("device certificate CN carries an invalid node id"))
}

/// Fails unless the caller's mTLS client certificate has exactly the CN
/// `expected` - for internal callers ember issued a fixed identity to, such
/// as the swap node's `Wake` client (`domain::ca::SWAP_WAKER_CN`). The
/// listener has already checked the chain against ember's CA.
pub fn require_cn<T>(request: &Request<T>, expected: &str) -> Result<(), Status> {
    let certs = request
        .peer_certs()
        .ok_or_else(|| Status::unauthenticated("no client certificate presented"))?;
    let leaf = certs
        .first()
        .ok_or_else(|| Status::unauthenticated("empty client certificate chain"))?;
    let (_, cert) = x509_parser::parse_x509_certificate(leaf)
        .map_err(|e| Status::unauthenticated(format!("invalid client certificate: {e}")))?;
    let cn = cert
        .subject()
        .iter_common_name()
        .next()
        .and_then(|cn| cn.as_str().ok());
    if cn == Some(expected) {
        Ok(())
    } else {
        Err(Status::permission_denied(
            "this certificate may not call this service",
        ))
    }
}

/// The CN ember stamps on a node's device certificate.
pub fn device_cn(node_id: Uuid) -> String {
    format!("{DEVICE_CN_PREFIX}{node_id}{DEVICE_CN_SUFFIX}")
}

/// Short label for whoever presented `leaf` (a DER client certificate),
/// for request logs only — never an authorization decision. A device cert
/// yields its node id, anything else (e.g. ember-client's baked-in pre-auth
/// "app" identity used by `Register`/`Recover`) its CN.
pub fn describe_caller(leaf: &[u8]) -> String {
    let Ok((_, cert)) = x509_parser::parse_x509_certificate(leaf) else {
        return "invalid-cert".to_string();
    };
    let Some(cn) = cert
        .subject()
        .iter_common_name()
        .next()
        .and_then(|cn| cn.as_str().ok())
    else {
        return "no-cn".to_string();
    };
    cn.strip_prefix(DEVICE_CN_PREFIX)
        .and_then(|rest| rest.strip_suffix(DEVICE_CN_SUFFIX))
        .map(|id| format!("node:{id}"))
        .unwrap_or_else(|| format!("cn:{cn}"))
}
