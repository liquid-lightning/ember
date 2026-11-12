use tonic::metadata::MetadataValue;
use tonic::transport::Channel;
use tonic::Request;

pub type CliError = Box<dyn std::error::Error>;

pub async fn connect(addr: String) -> Result<Channel, CliError> {
    Ok(Channel::from_shared(addr)?.connect().await?)
}

/// Wraps `msg` in a `Request` carrying the `x-user-id` metadata header
/// ember-server's auth module requires (see bin/server/src/auth.rs). Callers
/// only reach this after `Command::requires_user_id` + `main`'s upfront
/// check, so `user_id` is always present here.
pub fn authed<T>(msg: T, user_id: &Option<String>) -> Result<Request<T>, CliError> {
    let user_id = user_id
        .as_deref()
        .expect("checked by main() before connecting");
    let mut request = Request::new(msg);
    request
        .metadata_mut()
        .insert("x-user-id", MetadataValue::try_from(user_id)?);
    Ok(request)
}
