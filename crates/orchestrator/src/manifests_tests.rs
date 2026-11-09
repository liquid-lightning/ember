use super::*;
use crate::spec::CertBundle;

fn test_spec() -> NodeDeploymentSpec {
    NodeDeploymentSpec {
        node_id: "abc123".to_string(),
        namespace: "ember-nodes".to_string(),
        image: "ember/cln:v26.06.10".to_string(),
        network: "regtest".to_string(),
        storage_size: "1Gi".to_string(),
        storage_class: None,
        bitcoind_secret_name: "bitcoind-credentials".to_string(),
        certs: CertBundle {
            ca_pem: b"ca".to_vec(),
            ca_key_pem: b"ca-key".to_vec(),
            server_pem: b"server".to_vec(),
            server_key_pem: b"server-key".to_vec(),
        },
    }
}

#[test]
fn resource_names_are_scoped_by_node_id() {
    assert_eq!(resource_name("abc123"), "cln-abc123");
    assert_eq!(secret_name("abc123"), "cln-abc123-certs");
    assert_eq!(pvc_name("abc123"), "data-cln-abc123-0");
}

#[test]
fn certs_secret_carries_all_four_pem_files() {
    let secret = build_certs_secret(&test_spec());
    let data = secret.data.expect("secret must have data");

    assert_eq!(data.get("ca.pem").unwrap().0, b"ca");
    assert_eq!(data.get("ca-key.pem").unwrap().0, b"ca-key");
    assert_eq!(data.get("server.pem").unwrap().0, b"server");
    assert_eq!(data.get("server-key.pem").unwrap().0, b"server-key");
    assert_eq!(secret.metadata.name, Some("cln-abc123-certs".to_string()));
    assert_eq!(secret.metadata.namespace, Some("ember-nodes".to_string()));
}

#[test]
fn service_exposes_only_grpc_port_in_v1() {
    let service = build_service(&test_spec());
    let spec = service.spec.expect("service must have a spec");
    let ports = spec.ports.expect("service must expose ports");

    assert_eq!(ports.len(), 1);
    assert_eq!(ports[0].port, GRPC_PORT);
    assert_eq!(ports[0].name, Some("grpc".to_string()));
}

#[test]
fn stateful_set_has_one_replica_and_pins_the_cln_image() {
    let sts = build_stateful_set(&test_spec());
    let spec = sts.spec.expect("statefulset must have a spec");

    assert_eq!(spec.replicas, Some(1));
    assert_eq!(spec.service_name, Some("cln-abc123".to_string()));

    let pod_spec = spec.template.spec.expect("pod template must have a spec");
    assert_eq!(pod_spec.containers.len(), 1);
    assert_eq!(
        pod_spec.containers[0].image,
        Some("ember/cln:v26.06.10".to_string())
    );

    let init_containers = pod_spec
        .init_containers
        .expect("must have an init container to seed certs");
    assert_eq!(init_containers.len(), 1);
    assert_eq!(init_containers[0].name, "copy-certs");
}

#[test]
fn stateful_set_wires_bitcoind_env_from_the_shared_secret() {
    let sts = build_stateful_set(&test_spec());
    let pod_spec = sts.spec.unwrap().template.spec.unwrap();
    let env = pod_spec.containers[0].env.as_ref().unwrap();

    let rpcuser = env
        .iter()
        .find(|e| e.name == "BITCOIN_RPCUSER")
        .expect("BITCOIN_RPCUSER env var must be set");
    let secret_ref = rpcuser
        .value_from
        .as_ref()
        .and_then(|v| v.secret_key_ref.as_ref())
        .expect("must come from a secretKeyRef");

    assert_eq!(secret_ref.name, "bitcoind-credentials");
    assert_eq!(secret_ref.key, "rpcuser");
}

#[test]
fn volume_claim_template_requests_the_configured_storage_size() {
    let sts = build_stateful_set(&test_spec());
    let templates = sts.spec.unwrap().volume_claim_templates.unwrap();

    assert_eq!(templates.len(), 1);
    assert_eq!(
        templates[0].metadata.name,
        Some(DATA_VOLUME_NAME.to_string())
    );

    let requests = templates[0]
        .spec
        .as_ref()
        .unwrap()
        .resources
        .as_ref()
        .unwrap()
        .requests
        .as_ref()
        .unwrap();
    assert_eq!(requests.get("storage").unwrap().0, "1Gi");
}
