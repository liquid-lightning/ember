use k8s_openapi::api::apps::v1::StatefulSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodePhase {
    /// The StatefulSet exists but no replica is ready yet.
    Provisioning,
    /// At least one replica is ready.
    Running,
    /// The StatefulSet doesn't exist.
    NotFound,
}

pub fn phase_of(statefulset: Option<&StatefulSet>) -> NodePhase {
    let Some(statefulset) = statefulset else {
        return NodePhase::NotFound;
    };
    let ready = statefulset
        .status
        .as_ref()
        .and_then(|s| s.ready_replicas)
        .unwrap_or(0);

    if ready >= 1 {
        NodePhase::Running
    } else {
        NodePhase::Provisioning
    }
}
