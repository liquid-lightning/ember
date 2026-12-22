use k8s_openapi::api::apps::v1::StatefulSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodePhase {
    /// The StatefulSet exists, wants >=1 replica, but none is ready yet.
    Provisioning,
    /// At least one replica is ready.
    Running,
    /// The StatefulSet exists but is intentionally scaled to 0 replicas
    /// (the idle reaper's doing) — distinct from `Provisioning`, which is
    /// "still starting up towards >=1".
    Stopped,
    /// The StatefulSet doesn't exist.
    NotFound,
}

pub fn phase_of(statefulset: Option<&StatefulSet>) -> NodePhase {
    let Some(statefulset) = statefulset else {
        return NodePhase::NotFound;
    };
    // Checked before readiness: the pod still counts as ready for a few
    // seconds after being scaled to 0, but it's on its way out. k8s itself
    // defaults an absent `spec.replicas` to 1, so mirror that rather than
    // reading an absent value as "stopped".
    let wanted = statefulset
        .spec
        .as_ref()
        .and_then(|s| s.replicas)
        .unwrap_or(1);
    if wanted == 0 {
        return NodePhase::Stopped;
    }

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

#[cfg(test)]
mod tests {
    use k8s_openapi::api::apps::v1::StatefulSetSpec;
    use k8s_openapi::api::apps::v1::StatefulSetStatus;

    use super::*;

    fn statefulset(replicas: Option<i32>, ready_replicas: Option<i32>) -> StatefulSet {
        StatefulSet {
            spec: Some(StatefulSetSpec {
                replicas,
                ..Default::default()
            }),
            status: ready_replicas.map(|r| StatefulSetStatus {
                ready_replicas: Some(r),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn no_statefulset_is_not_found() {
        assert_eq!(phase_of(None), NodePhase::NotFound);
    }

    #[test]
    fn replicas_one_with_no_status_is_provisioning() {
        let sts = statefulset(Some(1), None);
        assert_eq!(phase_of(Some(&sts)), NodePhase::Provisioning);
    }

    #[test]
    fn ready_replica_is_running() {
        let sts = statefulset(Some(1), Some(1));
        assert_eq!(phase_of(Some(&sts)), NodePhase::Running);
    }

    #[test]
    fn replicas_zero_is_stopped() {
        let sts = statefulset(Some(0), None);
        assert_eq!(phase_of(Some(&sts)), NodePhase::Stopped);

        let sts_with_stale_status = statefulset(Some(0), Some(0));
        assert_eq!(phase_of(Some(&sts_with_stale_status)), NodePhase::Stopped);

        let sts_terminating = statefulset(Some(0), Some(1));
        assert_eq!(phase_of(Some(&sts_terminating)), NodePhase::Stopped);
    }

    #[test]
    fn unset_replicas_defaults_to_provisioning_not_stopped() {
        let sts = statefulset(None, None);
        assert_eq!(phase_of(Some(&sts)), NodePhase::Provisioning);
    }
}
