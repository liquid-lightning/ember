use proto::ember::orchestrator::v1::orchestrator_server::Orchestrator;
use proto::ember::orchestrator::v1::{
    DeleteNodeRequest, DeleteNodeResponse, GetNodeStatusRequest, GetNodeStatusResponse,
    ListNodesRequest, ListNodesResponse, RecoverNodeRequest, RecoverNodeResponse,
    RegisterNodeRequest, RegisterNodeResponse,
};
use tonic::{Request, Response, Status};

#[derive(Default)]
pub struct OrchestratorService;

#[tonic::async_trait]
impl Orchestrator for OrchestratorService {
    async fn register_node(
        &self,
        _request: Request<RegisterNodeRequest>,
    ) -> Result<Response<RegisterNodeResponse>, Status> {
        Err(Status::unimplemented("RegisterNode not yet implemented"))
    }

    async fn recover_node(
        &self,
        _request: Request<RecoverNodeRequest>,
    ) -> Result<Response<RecoverNodeResponse>, Status> {
        Err(Status::unimplemented("RecoverNode not yet implemented"))
    }

    async fn get_node_status(
        &self,
        _request: Request<GetNodeStatusRequest>,
    ) -> Result<Response<GetNodeStatusResponse>, Status> {
        Err(Status::unimplemented("GetNodeStatus not yet implemented"))
    }

    async fn list_nodes(
        &self,
        _request: Request<ListNodesRequest>,
    ) -> Result<Response<ListNodesResponse>, Status> {
        Err(Status::unimplemented("ListNodes not yet implemented"))
    }

    async fn delete_node(
        &self,
        _request: Request<DeleteNodeRequest>,
    ) -> Result<Response<DeleteNodeResponse>, Status> {
        Err(Status::unimplemented("DeleteNode not yet implemented"))
    }
}
