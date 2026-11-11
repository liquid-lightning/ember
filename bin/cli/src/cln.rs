use proto::cln::node_client::NodeClient;
use proto::cln::{GetinfoRequest, ListfundsRequest, ListpeersRequest};
use tonic::transport::Channel;

use crate::client::{authed, CliError};

pub async fn getinfo(channel: Channel, user_id: &Option<String>) -> Result<(), CliError> {
    let mut client = NodeClient::new(channel);
    let request = authed(GetinfoRequest {}, user_id)?;
    println!("{:#?}", client.getinfo(request).await?.into_inner());
    Ok(())
}

pub async fn list_funds(
    channel: Channel,
    user_id: &Option<String>,
    spent: Option<bool>,
) -> Result<(), CliError> {
    let mut client = NodeClient::new(channel);
    let request = authed(ListfundsRequest { spent }, user_id)?;
    println!("{:#?}", client.list_funds(request).await?.into_inner());
    Ok(())
}

pub async fn list_peers(channel: Channel, user_id: &Option<String>) -> Result<(), CliError> {
    let mut client = NodeClient::new(channel);
    let request = authed(ListpeersRequest::default(), user_id)?;
    println!("{:#?}", client.list_peers(request).await?.into_inner());
    Ok(())
}
