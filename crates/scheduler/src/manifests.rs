use std::collections::BTreeMap;

use k8s_openapi::api::apps::v1::{StatefulSet, StatefulSetSpec};
use k8s_openapi::api::core::v1::{
    Container, ContainerPort, EnvVar, EnvVarSource, PersistentVolumeClaim,
    PersistentVolumeClaimSpec, PodSpec, PodTemplateSpec, Probe, Secret, SecretKeySelector,
    SecretVolumeSource, Service, ServicePort, ServiceSpec, TCPSocketAction, Volume, VolumeMount,
    VolumeResourceRequirements,
};
use k8s_openapi::apimachinery::pkg::api::resource::Quantity;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{LabelSelector, ObjectMeta};
use k8s_openapi::apimachinery::pkg::util::intstr::IntOrString;
use k8s_openapi::ByteString;

use crate::spec::NodeDeploymentSpec;

#[cfg(test)]
#[path = "manifests_tests.rs"]
mod tests;

pub const GRPC_PORT: i32 = 19736;
/// assetswap-plugin's own gRPC service (`cln.assetswap.v1.AssetSwap`),
/// next to cln-grpc's `cln.Node` on `GRPC_PORT`.
pub const ASSETSWAP_GRPC_PORT: i32 = 19737;
pub const P2P_PORT: i32 = 19735;
pub const LIGHTNING_DATA_DIR: &str = "/root/.lightning";
pub const DATA_VOLUME_NAME: &str = "data";
const CERTS_MOUNT_PATH: &str = "/certs";

/// The elementsd wallet that held a node's assets before its own CLN wallet
/// did (`ASSETCHAN_ELEMENTS_WALLET`): same name as its Kubernetes resources.
/// New nodes have none.
pub fn elements_wallet_name(node_id: &str) -> String {
    resource_name(node_id)
}

/// The address of a node's AssetSwap gRPC service, from its cln-grpc
/// address (`host:GRPC_PORT`): the same host on `ASSETSWAP_GRPC_PORT`.
pub fn assetswap_addr(grpc_addr: &str) -> String {
    let host = grpc_addr
        .rsplit_once(':')
        .map_or(grpc_addr, |(host, _)| host);
    format!("{host}:{ASSETSWAP_GRPC_PORT}")
}

pub fn resource_name(node_id: &str) -> String {
    format!("cln-{node_id}")
}

pub fn secret_name(node_id: &str) -> String {
    format!("cln-{node_id}-certs")
}

/// Name k8s assigns the PVC created from `volumeClaimTemplates` for a
/// single-replica StatefulSet: `<template-name>-<statefulset-name>-0`.
pub fn pvc_name(node_id: &str) -> String {
    format!("{DATA_VOLUME_NAME}-{}-0", resource_name(node_id))
}

fn labels(node_id: &str) -> BTreeMap<String, String> {
    BTreeMap::from([
        ("app.kubernetes.io/name".to_string(), "cln".to_string()),
        ("ember.dev/node-id".to_string(), node_id.to_string()),
    ])
}

pub fn build_certs_secret(spec: &NodeDeploymentSpec) -> Secret {
    Secret {
        metadata: ObjectMeta {
            name: Some(secret_name(&spec.node_id)),
            namespace: Some(spec.namespace.clone()),
            labels: Some(labels(&spec.node_id)),
            ..Default::default()
        },
        data: Some(BTreeMap::from([
            ("ca.pem".to_string(), ByteString(spec.certs.ca_pem.clone())),
            (
                "ca-key.pem".to_string(),
                ByteString(spec.certs.ca_key_pem.clone()),
            ),
            (
                "server.pem".to_string(),
                ByteString(spec.certs.server_pem.clone()),
            ),
            (
                "server-key.pem".to_string(),
                ByteString(spec.certs.server_key_pem.clone()),
            ),
            (
                "hsm_secret".to_string(),
                ByteString(spec.hsm_secret.clone()),
            ),
        ])),
        ..Default::default()
    }
}

pub fn build_service(spec: &NodeDeploymentSpec) -> Service {
    Service {
        metadata: ObjectMeta {
            name: Some(resource_name(&spec.node_id)),
            namespace: Some(spec.namespace.clone()),
            labels: Some(labels(&spec.node_id)),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some(labels(&spec.node_id)),
            ports: Some(vec![
                ServicePort {
                    name: Some("grpc".to_string()),
                    port: GRPC_PORT,
                    target_port: Some(IntOrString::Int(GRPC_PORT)),
                    ..Default::default()
                },
                ServicePort {
                    name: Some("assetswap-grpc".to_string()),
                    port: ASSETSWAP_GRPC_PORT,
                    target_port: Some(IntOrString::Int(ASSETSWAP_GRPC_PORT)),
                    ..Default::default()
                },
            ]),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn bitcoind_env_var(name: &str, secret_key: &str, secret_name: &str) -> EnvVar {
    EnvVar {
        name: name.to_string(),
        value_from: Some(EnvVarSource {
            secret_key_ref: Some(SecretKeySelector {
                name: secret_name.to_string(),
                key: secret_key.to_string(),
                optional: Some(false),
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn build_stateful_set(spec: &NodeDeploymentSpec) -> StatefulSet {
    let name = resource_name(&spec.node_id);
    let certs_secret = secret_name(&spec.node_id);
    let pod_labels = labels(&spec.node_id);

    let init_container = Container {
        name: "copy-certs".to_string(),
        image: Some("busybox:1.36".to_string()),
        command: Some(vec!["sh".to_string(), "-c".to_string()]),
        args: Some(vec![format!(
            "mkdir -p {dir}/{network} && cp {certs}/*.pem {certs}/hsm_secret {dir}/{network}/ && chmod 400 {dir}/{network}/hsm_secret",
            dir = LIGHTNING_DATA_DIR,
            network = spec.network,
            certs = CERTS_MOUNT_PATH,
        )]),
        volume_mounts: Some(vec![
            VolumeMount {
                name: DATA_VOLUME_NAME.to_string(),
                mount_path: LIGHTNING_DATA_DIR.to_string(),
                ..Default::default()
            },
            VolumeMount {
                name: "certs".to_string(),
                mount_path: CERTS_MOUNT_PATH.to_string(),
                read_only: Some(true),
                ..Default::default()
            },
        ]),
        ..Default::default()
    };

    let mut container_env = vec![
        EnvVar {
            name: "LIGHTNINGD_NETWORK".to_string(),
            value: Some(spec.network.clone()),
            ..Default::default()
        },
        // Every node ember-server itself provisions is a per-user payer,
        // never the shared swap-provider (that's cln-swap, deployed
        // separately and statically - the infra repo's cln-swap manifest
        // - with ASSETSWAP_MODE=server). Written explicitly, same as
        // infra/images/cln/entrypoint.sh's own default, so it's never
        // left implicit which role a node's config actually renders.
        EnvVar {
            name: "ASSETSWAP_MODE".to_string(),
            value: Some("client".to_string()),
            ..Default::default()
        },
        // The ports lightningd binds (entrypoint.sh), written explicitly so
        // they always match this pod's containerPorts and Service even if
        // the image's own defaults change.
        EnvVar {
            name: "CLN_P2P_PORT".to_string(),
            value: Some(P2P_PORT.to_string()),
            ..Default::default()
        },
        EnvVar {
            name: "CLN_GRPC_PORT".to_string(),
            value: Some(GRPC_PORT.to_string()),
            ..Default::default()
        },
        EnvVar {
            name: "ASSETSWAP_GRPC_PORT".to_string(),
            value: Some(ASSETSWAP_GRPC_PORT.to_string()),
            ..Default::default()
        },
        bitcoind_env_var(
            "BITCOIN_RPCCONNECT",
            "rpcconnect",
            &spec.bitcoind_secret_name,
        ),
        bitcoind_env_var("BITCOIN_RPCPORT", "rpcport", &spec.bitcoind_secret_name),
        bitcoind_env_var("BITCOIN_RPCUSER", "rpcuser", &spec.bitcoind_secret_name),
        bitcoind_env_var(
            "BITCOIN_RPCPASSWORD",
            "rpcpassword",
            &spec.bitcoind_secret_name,
        ),
    ];
    if let Some(provider) = &spec.assetswap_provider {
        container_env.push(EnvVar {
            name: "ASSETSWAP_PROVIDER".to_string(),
            value: Some(provider.clone()),
            ..Default::default()
        });
    }
    if !spec.assetchan_assets.is_empty() {
        container_env.push(EnvVar {
            name: "ASSETCHAN_ASSETS".to_string(),
            value: Some(spec.assetchan_assets.join(",")),
            ..Default::default()
        });
        // Where a node from before kept its assets, and that all of it is
        // to move to its CLN wallet. This wallet is the node's alone, so it
        // may (entrypoint.sh). Does nothing on a node that never had one.
        container_env.push(EnvVar {
            name: "ASSETCHAN_ELEMENTS_WALLET".to_string(),
            value: Some(elements_wallet_name(&spec.node_id)),
            ..Default::default()
        });
        container_env.push(EnvVar {
            name: "ASSETCHAN_MIGRATE_WALLET".to_string(),
            value: Some("1".to_string()),
            ..Default::default()
        });
    }
    if let Some(url) = &spec.pricetiers_ember_url {
        container_env.push(EnvVar {
            name: "PRICETIERS_EMBER_URL".to_string(),
            value: Some(url.clone()),
            ..Default::default()
        });
    }

    let main_container = Container {
        name: "lightningd".to_string(),
        image: Some(spec.image.clone()),
        env: Some(container_env),
        ports: Some(vec![
            ContainerPort {
                name: Some("p2p".to_string()),
                container_port: P2P_PORT,
                ..Default::default()
            },
            ContainerPort {
                name: Some("grpc".to_string()),
                container_port: GRPC_PORT,
                ..Default::default()
            },
            ContainerPort {
                name: Some("assetswap-grpc".to_string()),
                container_port: ASSETSWAP_GRPC_PORT,
                ..Default::default()
            },
        ]),
        volume_mounts: Some(vec![VolumeMount {
            name: DATA_VOLUME_NAME.to_string(),
            mount_path: LIGHTNING_DATA_DIR.to_string(),
            ..Default::default()
        }]),
        readiness_probe: Some(Probe {
            tcp_socket: Some(TCPSocketAction {
                port: IntOrString::Int(GRPC_PORT),
                ..Default::default()
            }),
            initial_delay_seconds: Some(2),
            period_seconds: Some(3),
            ..Default::default()
        }),
        ..Default::default()
    };

    StatefulSet {
        metadata: ObjectMeta {
            name: Some(name.clone()),
            namespace: Some(spec.namespace.clone()),
            labels: Some(pod_labels.clone()),
            ..Default::default()
        },
        spec: Some(StatefulSetSpec {
            replicas: Some(1),
            service_name: Some(name),
            selector: LabelSelector {
                match_labels: Some(pod_labels.clone()),
                ..Default::default()
            },
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(pod_labels),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    init_containers: Some(vec![init_container]),
                    containers: vec![main_container],
                    volumes: Some(vec![Volume {
                        name: "certs".to_string(),
                        secret: Some(SecretVolumeSource {
                            secret_name: Some(certs_secret),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }]),
                    ..Default::default()
                }),
            },
            volume_claim_templates: Some(vec![PersistentVolumeClaim {
                metadata: ObjectMeta {
                    name: Some(DATA_VOLUME_NAME.to_string()),
                    ..Default::default()
                },
                spec: Some(PersistentVolumeClaimSpec {
                    access_modes: Some(vec!["ReadWriteOnce".to_string()]),
                    resources: Some(VolumeResourceRequirements {
                        requests: Some(BTreeMap::from([(
                            "storage".to_string(),
                            Quantity(spec.storage_size.clone()),
                        )])),
                        ..Default::default()
                    }),
                    storage_class_name: spec.storage_class.clone(),
                    ..Default::default()
                }),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    }
}
