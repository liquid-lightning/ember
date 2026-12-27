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
        hsm_secret: b"hsm-secret".to_vec(),
        assetswap_provider: None,
        assetchan_assets: vec![],
        pricetiers_ember_url: None,
    }
}

#[test]
fn resource_names_are_scoped_by_node_id() {
    assert_eq!(resource_name("abc123"), "cln-abc123");
    assert_eq!(secret_name("abc123"), "cln-abc123-certs");
    assert_eq!(pvc_name("abc123"), "data-cln-abc123-0");
}

#[test]
fn certs_secret_carries_certs_and_hsm_secret() {
    let secret = build_certs_secret(&test_spec());
    let data = secret.data.expect("secret must have data");

    assert_eq!(data.get("ca.pem").unwrap().0, b"ca");
    assert_eq!(data.get("ca-key.pem").unwrap().0, b"ca-key");
    assert_eq!(data.get("server.pem").unwrap().0, b"server");
    assert_eq!(data.get("server-key.pem").unwrap().0, b"server-key");
    assert_eq!(data.get("hsm_secret").unwrap().0, b"hsm-secret");
    assert_eq!(secret.metadata.name, Some("cln-abc123-certs".to_string()));
    assert_eq!(secret.metadata.namespace, Some("ember-nodes".to_string()));
}

#[test]
fn service_exposes_cln_and_assetswap_grpc_ports() {
    let service = build_service(&test_spec());
    let spec = service.spec.expect("service must have a spec");
    let ports = spec.ports.expect("service must expose ports");

    assert_eq!(ports.len(), 2);
    assert_eq!(ports[0].port, GRPC_PORT);
    assert_eq!(ports[0].name, Some("grpc".to_string()));
    assert_eq!(ports[1].port, ASSETSWAP_GRPC_PORT);
    assert_eq!(ports[1].name, Some("assetswap-grpc".to_string()));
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

    let args = init_containers[0].args.as_ref().unwrap();
    assert!(args[0].contains("cp /certs/*.pem /certs/hsm_secret"));
    assert!(
        args[0].contains("chmod 400 /root/.lightning/regtest/hsm_secret"),
        "hsm_secret must be locked down to 0400 or lightningd refuses to start"
    );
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
fn assetswap_provider_env_var_omitted_when_not_configured() {
    let sts = build_stateful_set(&test_spec());
    let pod_spec = sts.spec.unwrap().template.spec.unwrap();
    let env = pod_spec.containers[0].env.as_ref().unwrap();
    assert!(!env.iter().any(|e| e.name == "ASSETSWAP_PROVIDER"));
}

#[test]
fn assetswap_provider_env_var_set_when_configured() {
    let mut spec = test_spec();
    spec.assetswap_provider = Some("02abc...".to_string());
    let sts = build_stateful_set(&spec);
    let pod_spec = sts.spec.unwrap().template.spec.unwrap();
    let env = pod_spec.containers[0].env.as_ref().unwrap();
    let provider = env
        .iter()
        .find(|e| e.name == "ASSETSWAP_PROVIDER")
        .expect("ASSETSWAP_PROVIDER env var must be set");
    assert_eq!(provider.value.as_deref(), Some("02abc..."));
}

fn env_value(spec: &NodeDeploymentSpec, name: &str) -> Option<String> {
    let sts = build_stateful_set(spec);
    let pod_spec = sts.spec.unwrap().template.spec.unwrap();
    pod_spec.containers[0]
        .env
        .as_ref()
        .unwrap()
        .iter()
        .find(|e| e.name == name)
        .and_then(|e| e.value.clone())
}

#[test]
fn assetchan_and_pricetiers_env_vars_omitted_when_not_configured() {
    let spec = test_spec();
    assert_eq!(env_value(&spec, "ASSETCHAN_ASSETS"), None);
    assert_eq!(env_value(&spec, "ASSETCHAN_ELEMENTS_WALLET"), None);
    assert_eq!(env_value(&spec, "ASSETCHAN_MIGRATE_WALLET"), None);
    assert_eq!(env_value(&spec, "PRICETIERS_EMBER_URL"), None);
}

#[test]
fn assetchan_and_pricetiers_env_vars_set_when_configured() {
    let mut spec = test_spec();
    spec.assetchan_assets = vec!["aa".repeat(32), "bb".repeat(32)];
    spec.pricetiers_ember_url = Some("http://ember-server-internal:8080".to_string());
    assert_eq!(
        env_value(&spec, "ASSETCHAN_ASSETS"),
        Some(format!("{},{}", "aa".repeat(32), "bb".repeat(32)))
    );
    assert_eq!(
        env_value(&spec, "PRICETIERS_EMBER_URL").as_deref(),
        Some("http://ember-server-internal:8080")
    );
}

#[test]
fn assetswap_mode_env_var_is_always_client() {
    let sts = build_stateful_set(&test_spec());
    let pod_spec = sts.spec.unwrap().template.spec.unwrap();
    let env = pod_spec.containers[0].env.as_ref().unwrap();
    let mode = env
        .iter()
        .find(|e| e.name == "ASSETSWAP_MODE")
        .expect("ASSETSWAP_MODE env var must always be set");
    assert_eq!(mode.value.as_deref(), Some("client"));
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

#[test]
fn assetchan_moves_assets_out_of_the_nodes_own_elements_wallet() {
    let mut spec = test_spec();
    spec.assetchan_assets = vec!["aa".repeat(32)];
    assert_eq!(
        env_value(&spec, "ASSETCHAN_ELEMENTS_WALLET"),
        Some(format!("cln-{}", spec.node_id))
    );
    assert_eq!(
        env_value(&spec, "ASSETCHAN_MIGRATE_WALLET"),
        Some("1".to_string())
    );
}

#[test]
fn assetswap_addr_swaps_the_port() {
    assert_eq!(
        assetswap_addr("cln-abc.ember-nodes.svc.cluster.local:19736"),
        "cln-abc.ember-nodes.svc.cluster.local:19737"
    );
}

#[test]
fn node_ports_are_passed_to_the_entrypoint() {
    let spec = test_spec();
    assert_eq!(env_value(&spec, "CLN_P2P_PORT"), Some(P2P_PORT.to_string()));
    assert_eq!(
        env_value(&spec, "CLN_GRPC_PORT"),
        Some(GRPC_PORT.to_string())
    );
    assert_eq!(
        env_value(&spec, "ASSETSWAP_GRPC_PORT"),
        Some(ASSETSWAP_GRPC_PORT.to_string())
    );
}
