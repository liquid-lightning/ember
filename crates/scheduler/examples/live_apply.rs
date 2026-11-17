use std::fs;
use std::time::Duration;

use scheduler::{CertBundle, NodeDeploymentSpec, NodeScheduler};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let certs_dir = "/tmp/ember-live-certs";
    let spec = NodeDeploymentSpec {
        node_id: "demo".to_string(),
        namespace: "ember-nodes".to_string(),
        image: "ember/cln:v26.06.10".to_string(),
        network: "regtest".to_string(),
        storage_size: "256Mi".to_string(),
        storage_class: None,
        bitcoind_secret_name: "bitcoind-credentials".to_string(),
        certs: CertBundle {
            ca_pem: fs::read(format!("{certs_dir}/ca.pem"))?,
            ca_key_pem: fs::read(format!("{certs_dir}/ca-key.pem"))?,
            server_pem: fs::read(format!("{certs_dir}/server.pem"))?,
            server_key_pem: fs::read(format!("{certs_dir}/server-key.pem"))?,
        },
        hsm_secret: vec![0u8; 32],
        assetswap_provider: None,
        assetchan_assets: vec![],
        pricetiers_ember_url: None,
    };

    let client = kube::Client::try_default().await?;
    let scheduler = NodeScheduler::new(client);

    println!("applying manifests for node {}...", spec.node_id);
    scheduler.create_node(&spec).await?;

    println!("waiting for node to become ready...");
    scheduler
        .wait_ready(&spec.node_id, &spec.namespace, Duration::from_secs(120))
        .await?;
    println!("node is ready");

    let phase = scheduler.get_phase(&spec.node_id, &spec.namespace).await?;
    println!("phase: {phase:?}");

    Ok(())
}
