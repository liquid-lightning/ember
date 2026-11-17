use scheduler::{
    build_certs_secret, build_service, build_stateful_set, CertBundle, NodeDeploymentSpec,
};

fn main() {
    let spec = NodeDeploymentSpec {
        node_id: "demo".to_string(),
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
    };

    println!(
        "{}",
        serde_json::to_string(&build_certs_secret(&spec)).unwrap()
    );
    println!("{}", serde_json::to_string(&build_service(&spec)).unwrap());
    println!(
        "{}",
        serde_json::to_string(&build_stateful_set(&spec)).unwrap()
    );
}
