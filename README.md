# ember

A Rust gRPC service that provisions and manages persistent, per-user
Core Lightning (CLN) nodes in Kubernetes, backed by a shared external
`elementsd` (Liquid).

## Why it's built this way

CLN ships its own gRPC plugin (`cln-grpc`) whose `node.proto` already
defines every RPC a wallet needs (`Getinfo`, `Pay`, `FundChannel`, ...).
Rather than inventing a parallel schema, `ember` vendors that proto
verbatim (`proto/cln/`, pinned to a specific CLN release — see
`proto/cln/VENDORED.md`) and implements the same `Node` service itself,
as a multi-tenant reverse proxy: each call is routed, per caller, to
the real CLN pod for that user's node. `proto/ember/scheduler.proto`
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
  scheduler/      kube-rs: builds/applies/deletes the per-node Secret/Service/StatefulSet/PVC
infra/
  images/cln/     Dockerfile for the CLN pods (built from source from a pinned
                   commit of a CLN fork that adds Liquid support - see the
                   Dockerfile's own header comment)
  images/server/  Dockerfile for ember-server itself
  k8s/            namespace, RBAC, Deployment, and secret templates (ember/ and elementsd/)
dev/
  .env.example      template for local env vars; copy to dev/.env (gitignored)
  docker-compose.yml  Postgres/elementsd/standalone CLN node for local dev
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
Postgres instance, and a reachable `elementsd` (Liquid regtest is fine for development).

```bash
kubectl create namespace ember-nodes
# Named "bitcoind-credentials" for historical reasons - CLN's own bcli plugin
# only ever knows "bitcoin-rpc*" config keys regardless of chain, so this
# secret's values point at the shared elementsd instance.
kubectl create secret generic bitcoind-credentials -n ember-nodes \
  --from-literal=rpcconnect=<host> --from-literal=rpcport=<port> \
  --from-literal=rpcuser=<user> --from-literal=rpcpassword=<password>

cp dev/.env.example dev/.env   # edit DATABASE_URL etc. for your machine; gitignored
cargo run --package server --bin ember-server
```

Or, with [`task`](https://taskfile.dev) installed, `task up` does the above (Postgres/
elementsd/cln via `dev/docker-compose.yml`, `ember-server` on the host) in one step -
see `Taskfile.yml` for `build`/`down`/`clean` too.

`ember-server` listens on `:50051` (gRPC) and `:9090` (Prometheus metrics) by default.

## CLI

`ember-cli` (`bin/cli`) is a thin client over both gRPC services - node lifecycle
plus a few common CLN calls proxied through to the caller's node (not full CLN
coverage; see `proto/cln/node.proto` for everything else `Node` exposes):

```bash
cargo run --package cli --bin ember-cli -- --user-id <id> register
cargo run --package cli --bin ember-cli -- --user-id <id> list-nodes
cargo run --package cli --bin ember-cli -- node-info <node-id>
cargo run --package cli --bin ember-cli -- delete-node <node-id>
cargo run --package cli --bin ember-cli -- --user-id <id> cln-getinfo
```

`--addr` (default `http://localhost:50051`) and `--user-id` can also be set via
`EMBER_CLI_ADDR`/`EMBER_CLI_USER_ID`. Run `ember-cli --help` for the full command list.

## Configuration

Every setting is an env var (`bin/server/src/config.rs`). For local dev,
`ember-server` loads `dev/.env` automatically if present - see `dev/README.md` for
what each var does and defaults to. In a real cluster they're set directly on the
container instead (`infra/k8s/ember/deployment.yaml`, `DATABASE_URL` from a k8s Secret).

Build the CLN image before registering any nodes — the StatefulSet references it by
tag. This builds CLN from source from a pinned fork commit (see the Dockerfile's
header comment) and takes several minutes, not seconds:

```bash
docker build -t ember/cln:liquid-evm-swap-5c8a825-defbee7 infra/images/cln
```

Tag it to match whatever `CLN_IMAGE`/`infra/k8s/ember/deployment.yaml`'s
`CLN_IMAGE` and `infra/k8s/cln-swap/deployment.yaml`'s `image:` actually
reference. It names the two commits pinned in `infra/images/cln/Dockerfile`:
`LIGHTNING_FORK_COMMIT`, then `CLN_PLUGINS_COMMIT`. Change it whenever the image
changes: nodes don't pull a tag they already have.

If your cluster's nodes don't share your local Docker image cache (true for a
real remote cluster, but not Docker Desktop's own built-in Kubernetes, which
shares the host's Docker daemon directly), push that image to a registry the
cluster can pull from first.

## Deploying to a real cluster

```bash
kubectl apply -f infra/k8s/ember/namespace.yaml
kubectl apply -f infra/k8s/ember/rbac.yaml
# fill in infra/k8s/ember/secrets.example.yaml with real values, then:
kubectl apply -f <your-filled-in-secrets>.yaml
docker build -t ember/server:latest -f infra/images/server/Dockerfile .
kubectl apply -f infra/k8s/ember/deployment.yaml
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

End-to-end tests (`task e2e`) launch a full deployment - ember-server, the swap
node, elementsd, Postgres - in an `ember-e2e` namespace of your local cluster and
drive the whole user journey through `ember-client`: onboarding, channels, Lightning
payments, asset payments and cross-asset swaps, and live price changes. See
[`tests/e2e/README.md`](tests/e2e/README.md).

## Auth

The public listener (`bin/server/src/main.rs`) requires mTLS: every caller presents
a certificate chaining to ember's own CA (`domain::ca::CertificateAuthority`,
generated once and stored in the `ca` table). There's no bearer token or metadata
header any more:

- `GetChallenge`/`Register`/`Recover` need *some* valid cert — `ember-client` ships
  a baked-in pre-auth "app" identity for exactly this (see
  `ember-client/.resources/tls/VENDORED.md`) — but don't check *which* one.
  `Register`/`Recover` instead verify a challenge signed by a secp256k1 key the
  caller derives from its BIP39 seed (`domain::auth::verify_challenge_signature`),
  which is ember's only proof of seed ownership.
- Every other call (node lifecycle here, and the `cln.Node` proxy) resolves the
  caller's own node straight from its device certificate's CN
  (`auth::device_node_id`) — a cert `Register`/`Recover` requested via CSR and this
  CA counter-signed. One device certificate, one node; there's no way to name a
  different node's id and have it do anything.

## Explorer

`ember.explorer.v1.Explorer` (`proto/ember/explorer.proto`,
`bin/server/src/explorer_service.rs`) serves public, read-only network data to
public-facing services - [poker](https://github.com/liquid-lightning/poker),
which turns it into an open REST API:

- network status (block height, sync) and the public channel graph, from the
  swap node's gossip;
- the supported assets with their reference prices, and the swap provider with
  the pairs it quotes, from ember's own configuration;
- the public trace of one swap by payment hash, from the swap provider's
  assetswap-plugin record, its HTLCs and its payment to the payee. The trace
  never carries the invoice, the preimage or any balance.

It is served only on a second, plaintext gRPC listener (`INTERNAL_GRPC_ADDR`,
default `:50052`) behind the ClusterIP Service `ember-server-internal`, never on
the public mTLS listener, and checks no caller identity: everything it returns
is public anyway. `infra/k8s/ember/networkpolicy.yaml` lets only poker's pods
connect to that port. The data comes from the swap node (`SWAP_NODE_GRPC_ADDR`),
which ember reaches over mTLS once `ember-cli gen-swap-certs` has given it
certificates from ember's CA (DEPLOY.md, step 8c').

Asset channels are never announced, so the graph has only ordinary L-BTC
channels: gossip says nothing about asset channels.

## Open items

- `Recover` finds the existing node via `auth_pubkey` and re-issues a device cert for
  it, rather than re-provisioning — but only for nodes registered after this lookup
  existed. There's still no way to re-provision a node whose pod/PVC was lost outright
  (phase `Failed`) short of a fresh `Register`.
- `bin/cli` doesn't yet carry the client-cert / challenge-signing material
  `ember-client` has (see its `auth` module) — `register`/`recover`/`list-nodes`/
  `node-info`/`delete-node`/the `cln-*` commands will be rejected by the mTLS
  listener until it's given an identity the same way `ember-client` is. `gen-app-cert`
  works today (it talks to the database directly, not the gRPC endpoint).
- No rune-equivalent scoping: Greenlight lets one seed mint narrowly-scoped
  sub-credentials; ember's device certificate is an all-or-nothing credential for
  its one node. Not needed until there's more than one permission level to scope.
- CLN's channel state itself isn't recoverable from a mnemonic alone — only on-chain
  funds are. `RecoverNode` restores wallet key material, not channels.
- `infra/images/cln` builds CLN from a pinned commit of a third-party fork
  (`git@github.com:MarkCherepovskyi/lightning.git`, branch `master`) rather than an
  upstream release tag — upstream Core Lightning has no Liquid/Elements chain support
  at all (confirmed directly: `elementsproject/lightningd` rejects `--network=liquid-*`
  outright). That same repo's `liquid-merged` branch was tried first and rejected:
  its unrelated asset-channel work carried several independent, build- and
  startup-breaking bugs in the one commit tested (down to a DB table a core wallet-init
  path queries unconditionally on every startup, with no migration in that branch's
  history to create it) — `master` has the Liquid chainparams support ember actually
  needs without any of that. Upgrading/security-patching this image means re-vetting
  against that fork's own history, not just bumping a version string.
