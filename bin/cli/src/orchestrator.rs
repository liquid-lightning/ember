use proto::ember::orchestrator::v1::orchestrator_client::OrchestratorClient;
use proto::ember::orchestrator::v1::{
    DeleteNodeRequest, GetNodeStatusRequest, ListNodesRequest, RecoverNodeRequest,
    RegisterNodeRequest,
};
use tonic::transport::Channel;
use tonic::Request;

use crate::client::{authed, CliError};

pub async fn register_node(channel: Channel, user_id: &Option<String>) -> Result<(), CliError> {
    let mut client = OrchestratorClient::new(channel);
    let request = authed(RegisterNodeRequest {}, user_id)?;
    println!("{:#?}", client.register_node(request).await?.into_inner());
    Ok(())
}

pub async fn recover_node(
    channel: Channel,
    user_id: &Option<String>,
    mnemonic: String,
) -> Result<(), CliError> {
    let mut client = OrchestratorClient::new(channel);
    let request = authed(RecoverNodeRequest { mnemonic }, user_id)?;
    println!("{:#?}", client.recover_node(request).await?.into_inner());
    Ok(())
}

pub async fn node_status(channel: Channel, node_id: String) -> Result<(), CliError> {
    let mut client = OrchestratorClient::new(channel);
    let request = Request::new(GetNodeStatusRequest { node_id });
    println!(
        "{:#?}",
        client.get_node_status(request).await?.into_inner()
    );
    Ok(())
}

pub async fn list_nodes(channel: Channel, user_id: &Option<String>) -> Result<(), CliError> {
    let mut client = OrchestratorClient::new(channel);
    let request = authed(ListNodesRequest {}, user_id)?;
    println!("{:#?}", client.list_nodes(request).await?.into_inner());
    Ok(())
}

pub async fn delete_node(channel: Channel, node_id: String) -> Result<(), CliError> {
    let mut client = OrchestratorClient::new(channel);
    let request = Request::new(DeleteNodeRequest { node_id });
    client.delete_node(request).await?;
    println!("deleted");
    Ok(())
}
