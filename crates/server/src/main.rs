mod node_proxy;
mod orchestrator_service;

use proto::cln::node_server::NodeServer;
use proto::ember::orchestrator::v1::orchestrator_server::OrchestratorServer;
use tonic::transport::Server;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let addr = "0.0.0.0:50051".parse()?;

    Server::builder()
        .add_service(NodeServer::new(node_proxy::NodeProxy))
        .add_service(OrchestratorServer::new(
            orchestrator_service::OrchestratorService,
        ))
        .serve(addr)
        .await?;

    Ok(())
}
