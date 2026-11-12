# ember

A Rust gRPC service that provisions and manages persistent, per-user
Core Lightning (CLN) nodes in Kubernetes, backed by a shared external
`bitcoind`.

## Why it's built this way

CLN ships its own gRPC plugin (`cln-grpc`) whose `node.proto` already
defines every RPC a wallet needs (`Getinfo`, `Pay`, `FundChannel`, ...).
Rather than inventing a parallel schema, `ember` vendors that proto
verbatim (`proto/cln/`, pinned to a specific CLN release — see
`proto/cln/VENDORED.md`) and implements the same `Node` service itself,
as a multi-tenant reverse proxy: each call is routed, per caller, to
the real CLN pod for that user's node. `proto/ember/orchestrator.proto`
is the only schema `ember` owns itself — node lifecycle
(register/recover/status/list/delete).

## Workspace layout

```
bin/
  server/         the ember-server binary: wires everything into two gRPC services
  cli/            ember-cli: a thin gRPC client for ember-server
crates/
  proto/          tonic-build codegen over proto/, re-exports generated types
  domain/         mnemonic <-> hsm_secret derivation, CA + cert issuance, Postgres registry
  orchestrator/   kube-rs: builds/applies/deletes the per-node Secret/Service/StatefulSet/PVC
infra/
  images/cln/     Dockerfile for the CLN pods (thin wrapper on elementsproject/lightningd)
  images/server/  Dockerfile for ember-server itself
  k8s/            namespace, RBAC, Deployment, and secret templates
dev/
  .env.example      template for local env vars; copy to dev/.env (gitignored)
  docker-compose.yml  Postgres/bitcoind/standalone CLN node for local dev
  README.md         what every env var does
Taskfile.yml      task up/build/down/clean - see "Running it locally"
```

## How a node comes to exist

1. `RegisterNode` (or `RecoverNode` with an existing mnemonic) generates/derives a BIP39
   mnemonic, builds CLN's `hsm_secret` file from it, issues a server cert for the node's
   future in-cluster DNS name from `ember`'s own CA, and applies a `Secret` + `Service` +
   `StatefulSet` for it.
2. The StatefulSet's init container copies the cert pair and `hsm_secret` from the
   `Secret` into the PVC before `lightningd` ever starts, so CLN picks them up instead of
   generating its own.
3. `ember-server` proxies every CLN RPC to that pod over mTLS, using one shared client
   cert issued from the same CA (verified: `cln-grpc` only checks the cert chains to its
   trusted CA, not which cert it is).

## Running it locally

Requirements: a reachable Kubernetes cluster (`kubectl config current-context`), a
Postgres instance, and a reachable `bitcoind` (regtest is fine for development).

```bash
kubectl create namespace ember-nodes
kubectl create secret generic bitcoind-credentials -n ember-nodes \
  --from-literal=rpcconnect=<host> --from-literal=rpcport=<port> \
  --from-literal=rpcuser=<user> --from-literal=rpcpassword=<password>

cp dev/.env.example dev/.env   # edit DATABASE_URL etc. for your machine; gitignored
cargo run --package server --bin ember-server
```

Or, with [`task`](https://taskfile.dev) installed, `task up` does the above (Postgres/
bitcoind/cln via `dev/docker-compose.yml`, `ember-server` on the host) in one step -
see `Taskfile.yml` for `build`/`down`/`clean` too.

`ember-server` listens on `:50051` (gRPC) and `:9090` (Prometheus metrics) by default.

## CLI

`ember-cli` (`bin/cli`) is a thin client over both gRPC services - node lifecycle
plus a few common CLN calls proxied through to the caller's node (not full CLN
coverage; see `proto/cln/node.proto` for everything else `Node` exposes):

```bash
cargo run --package cli --bin ember-cli -- --user-id <id> register-node
cargo run --package cli --bin ember-cli -- --user-id <id> list-nodes
cargo run --package cli --bin ember-cli -- node-status <node-id>
cargo run --package cli --bin ember-cli -- delete-node <node-id>
cargo run --package cli --bin ember-cli -- --user-id <id> cln-getinfo
```

`--addr` (default `http://localhost:50051`) and `--user-id` can also be set via
`EMBER_CLI_ADDR`/`EMBER_CLI_USER_ID`. Run `ember-cli --help` for the full command list.

## Configuration

Every setting is an env var (`bin/server/src/config.rs`). For local dev,
`ember-server` loads `dev/.env` automatically if present - see `dev/README.md` for
what each var does and defaults to. In a real cluster they're set directly on the
container instead (`infra/k8s/deployment.yaml`, `DATABASE_URL` from a k8s Secret).

Build the CLN image before registering any nodes — the StatefulSet references it by tag:

```bash
docker build -t ember/cln:v26.06.10 infra/images/cln
```

If your cluster's nodes don't share your local Docker image cache (true for Docker
Desktop's `kind`-based Kubernetes), push that image to a registry the cluster can pull
from first.

## Deploying to a real cluster

```bash
kubectl apply -f infra/k8s/namespace.yaml
kubectl apply -f infra/k8s/rbac.yaml
# fill in infra/k8s/secrets.example.yaml with real values, then:
kubectl apply -f <your-filled-in-secrets>.yaml
docker build -t ember/server:latest -f infra/images/server/Dockerfile .
kubectl apply -f infra/k8s/deployment.yaml
```

See `infra/README.md` for the full walkthrough - image push steps, what
each certificate is and which ones (almost all of them) are generated
automatically rather than by hand, and how to verify the deployment.

## Testing

```bash
cargo build && cargo clippy --workspace --all-targets && cargo test --workspace
```

The `domain` crate's Postgres-backed tests skip themselves unless `EMBER_TEST_DATABASE_URL`
is set:

```bash
docker run -d --name ember-postgres-test -p 5433:5432 \
  -e POSTGRES_USER=ember -e POSTGRES_PASSWORD=embertest -e POSTGRES_DB=ember postgres:17
EMBER_TEST_DATABASE_URL="postgres://ember:embertest@localhost:5433/ember" cargo test --package domain
```

`tests/integration.sh` spins up a disposable local registry + regtest `bitcoind` +
Postgres, builds and pushes the CLN image, and drives `RegisterNode` → wait for
`Running` → `Getinfo` through the proxy → `DeleteNode` → confirm cleanup against
whatever cluster your current `kubectl` context points at. Point it at a throwaway
cluster, not a shared one.

## Open items

- Caller identity is currently a trust-me `x-user-id` gRPC metadata header with no
  token validation (`bin/server/src/auth.rs`). Replace with real auth before this
  is reachable from outside a trusted network.
- One active node per user is assumed by the proxy (`NodeProxy::client_for`); `ListNodes`
  already supports multiple, so this is a proxy-layer simplification, not a registry one.
- CLN's channel state itself isn't recoverable from a mnemonic alone — only on-chain
  funds are. `RecoverNode` restores wallet key material, not channels.
