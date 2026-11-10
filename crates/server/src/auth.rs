use tonic::{Request, Status};

/// Placeholder caller-identity extraction: reads a plain `x-user-id`
/// metadata value with no signature or token validation. Real auth
/// (validating whatever token the wallet's existing login already
/// issues) is an open item — see the plan's note on `node()`/session
/// semantics — and is out of scope until hardening.
pub fn user_id<T>(request: &Request<T>) -> Result<String, Status> {
    let value = request
        .metadata()
        .get("x-user-id")
        .ok_or_else(|| Status::unauthenticated("missing x-user-id metadata"))?;

    value
        .to_str()
        .map(str::to_string)
        .map_err(|_| Status::invalid_argument("x-user-id must be ASCII"))
}
