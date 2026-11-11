# Local dev environment

`ember-server` is configured entirely by env vars (`bin/server/src/config.rs`). For
local development, copy the template below to `dev/.env` (gitignored - never commit
real credentials) and edit it for your machine:

```bash
cp dev/.env.example dev/.env
```

On startup, `main.rs` loads `dev/.env` automatically via `dotenvy::from_path`, so you
no longer need to export these by hand before `cargo run`. The file is a no-op
anywhere it doesn't exist (CI, the prod image), since it's never shipped there - prod
sets the same env vars directly on the container (see `infra/k8s/deployment.yaml`).

## `docker-compose.yml`

```bash
docker compose -f dev/docker-compose.yml up -d
```

Brings up Postgres, bitcoind, a standalone CLN node, and `ember-server` itself,
building the latter two straight from `infra/images/`. The Compose project is
explicitly named `dev-ember` (see the file's top comment) so it can't collide with
some other, unrelated repo's compose file that also happens to live in a `dev/`
directory - Compose defaults the project name to the directory's basename otherwise,
and that collision will silently recreate someone else's containers. For the same
reason, ports are deliberately off the common defaults (`5533` for Postgres,
`28443`/`28444` for bitcoind, rather than `5432`/`18443`/`18444`) - but no port
choice is collision-proof, so check `docker ps` before assuming these are free.

`server` needs a Kubernetes cluster reachable from inside the container. Mounting
your kubeconfig as-is only works if its cluster address also resolves from
containers - it does **not** for Docker Desktop's "docker-desktop" context, whose
address is `https://127.0.0.1:<ephemeral-port>` (that's the container's own loopback,
not your host's). If `RegisterNode` fails with `client error (Connect)` in the
`server` container's logs, that's why: run `cargo run --package server --bin
ember-server` on the host instead, where that address is actually reachable.

## Variables

| Variable | Required | Default | Meaning |
|---|---|---|---|
| `ENVIRONMENT` | yes | - | `development` or `production`. Gates `DISABLE_MTLS`. |
| `DISABLE_MTLS` | no | `false` | Development only: skip mTLS to node pods. Startup fails if set with `ENVIRONMENT=production`. |
| `DATABASE_URL` | yes | - | Postgres connection string for the node registry. |
| `K8S_NAMESPACE` | no | `ember-nodes` | Kubernetes namespace ember-server manages nodes in. |
| `CLN_IMAGE` | no | `ember/cln:v26.06.10` | Image tag used for each node's StatefulSet. |
| `BITCOIND_SECRET_NAME` | no | `bitcoind-credentials` | Name of the k8s Secret holding bitcoind RPC credentials. |
| `LIGHTNING_NETWORK` | no | `regtest` | Network CLN nodes are configured for. |
| `NODE_STORAGE_SIZE` | no | `1Gi` | PVC size requested for each node's StatefulSet. |
| `NODE_STORAGE_CLASS` | no | cluster default | StorageClass for each node's PVC. |
| `LISTEN_ADDR` | no | `0.0.0.0:50051` | Address the gRPC service listens on. |
| `METRICS_ADDR` | no | `0.0.0.0:9090` | Address the Prometheus metrics endpoint listens on. |
| `RUST_LOG` | no | (off) | Log level/filter for `tracing_subscriber`. |

## `.env.example`

```env
# Copy this file to dev/.env (gitignored) and fill in real values for your machine.
# ember-server loads dev/.env automatically on startup - see dev/README.md.

# Required. "development" or "production". Gates DISABLE_MTLS below - startup fails
# if that's set while this is "production".
ENVIRONMENT=development

# Optional, development only. Set to "true" to connect to node pods without mTLS,
# e.g. when iterating without a cluster CA set up. Never set this in production -
# ember-server refuses to start if you do.
# DISABLE_MTLS=true

# Required. Connection string for the Postgres instance backing the node registry.
# Matches the port dev/docker-compose.yml publishes postgres on.
DATABASE_URL=postgres://ember:embertest@localhost:5533/ember

# Kubernetes namespace ember-server manages nodes in.
K8S_NAMESPACE=ember-nodes

# Image tag the orchestrator uses when creating each node's StatefulSet.
CLN_IMAGE=ember/cln:v26.06.10

# Name of the k8s Secret holding bitcoind RPC credentials, mounted into every node pod.
BITCOIND_SECRET_NAME=bitcoind-credentials

# Lightning network CLN nodes are configured for (regtest/signet/testnet/bitcoin).
LIGHTNING_NETWORK=regtest

# PVC size requested for each node's StatefulSet.
NODE_STORAGE_SIZE=1Gi

# Optional. StorageClass for each node's PVC; leave unset to use the cluster default.
# NODE_STORAGE_CLASS=

# Address ember-server's gRPC service listens on.
LISTEN_ADDR=0.0.0.0:50051

# Address the Prometheus metrics endpoint listens on.
METRICS_ADDR=0.0.0.0:9090

# Log level/filter for tracing_subscriber.
RUST_LOG=info
```
