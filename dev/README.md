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
sets the same env vars directly on the container (see the infra repo's ember manifest).

## `docker-compose.yml`

```bash
docker compose -f dev/docker-compose.yml up -d
```

Brings up Postgres, elementsd (Liquid), a standalone CLN node, and a
standalone swap-service CLN node (see the infra repo's cln-swap manifest
for what it's for) - both built from the same `infra/images/cln` image
(which plugins/config are active is runtime env vars, not a different
image per role - see that Dockerfile's own header comment). The Compose
project is explicitly named `dev-ember` (see the file's top comment) so it
can't collide with some other, unrelated repo's compose file that also
happens to live in a `dev/` directory - Compose defaults the project name
to the directory's basename otherwise, and that collision will silently
recreate someone else's containers. For the same reason, ports are
deliberately off the common defaults (`5533` for Postgres, `27040`/`27041` for
elementsd, `19735`/`19736`/`19737` for the plain CLN node, `29735`/`29736` for the
swap-service one) - but no port choice is collision-proof, so check `docker
ps` before assuming these are free. `elementsd`'s and both CLN nodes'
volumes persist across a plain `down`/`up` - only `down --volumes` (or
`task clean`) resets the chain and anything minted on it.

The swap-service container self-generates its own `hsm_secret` into its
volume on first boot (no pre-provisioned identity, unlike per-user nodes) -
drive it the same way you would in a real cluster, just against this
container instead of a pod:

```bash
docker compose -f dev/docker-compose.yml exec cln-swap lightning-cli getinfo
```

This chain has zero block-mining subsidy, same as real Liquid - mining
blocks never puts coins in anyone's wallet. To get L-BTC onto the
swap-service node for testing (fund channels, try the plugins' RPCs), run:

```bash
dev/fund-swap.sh 10   # sends 10 L-BTC to cln-swap; see the script's own
                       # header comment for where that L-BTC actually comes
                       # from on a chain with no mining reward
```

### Testing cross-asset payments locally

1. Bring the stack up (`task up` or the `docker compose` line above) and read
   `cln-swap`'s node_id:
   ```bash
   docker compose -f dev/docker-compose.yml exec cln-swap lightning-cli getinfo
   ```
2. Fill its `id` into `dev/.env` as `ASSETSWAP_PROVIDER_NODEID`
   (substituted into the `cln` service's own config by
   `docker-compose.yml`) and tell `ember-server` about it with:
   ```bash
   ember-cli set-swap-service --database-url "$DATABASE_URL" \
     --node-id <cln-swap's node id> --addr cln-swap:19735
   ```
   (a live DB setting, not an env var - takes effect immediately, no
   restart of `ember-server` needed). Restart (`task down && task up`) so
   `cln` picks up its new `ASSETSWAP_PROVIDER`.
3. Mint a second test asset on `elementsd` and open an asset channel
   `cln-swap`↔`cln` for it:
   ```bash
   docker compose -f dev/docker-compose.yml exec elementsd \
     elements-cli -rpcuser=ember -rpcpassword=embertest -rpcport=7041 issueasset 1000 0
   # note the returned "asset" id. cln-swap pays for the channel from its own
   # wallet: send some there, and mine a block (fund-swap.sh does, for one):
   docker compose -f dev/docker-compose.yml exec cln-swap lightning-cli newaddr bech32
   docker compose -f dev/docker-compose.yml exec elementsd \
     elements-cli -rpcuser=ember -rpcpassword=embertest -rpcport=7041 -named \
     sendtoaddress address=<that address> amount=0.0001 assetlabel=<asset-id>
   dev/fund-swap.sh 1
   # then from cln-swap:
   docker compose -f dev/docker-compose.yml exec cln-swap \
     lightning-cli assetchan-open <cln's-node-id> 1000 <asset-id>
   ```
4. Fill `ASSETCHAN_ASSETS` (both `cln` and `cln-swap`) and
   `SUPPORTED_ASSETS` (`ember-server`) into `dev/.env` with that asset id,
   set the price pair in ember, and restart:
   ```bash
   ember-cli set-price-pair --database-url "$DATABASE_URL" \
     --from-asset lbtc --to-asset <asset-id> --rate-ppm 1000000
   ```
   Every node's pricetiers-plugin polls this from `ember-server`'s
   `INTERNAL_ADDR` - later price changes need no restart.
5. Drive an asset invoice end to end from the app (list assets, create an
   asset invoice for the new one, pay it from the other node via the
   swap), and confirm settlement on both ends with `lightning-cli
   listpays`/`listinvoices`.

`ember-server` itself is **not** in this file - run it on the host instead:

```bash
cargo run --package server --bin ember-server
```

It needs a Kubernetes cluster reachable from wherever it runs, and a container can't
assume that: Docker Desktop's own "docker-desktop" cluster, for example, has address
`https://127.0.0.1:<ephemeral-port>` in your kubeconfig - the host's loopback, not a
container's. Mounting the kubeconfig into a container doesn't change what that
address means from inside it, so `RegisterNode` fails there with `client error
(Connect)`. Running on the host sidesteps the problem entirely, since it shares your
machine's actual network namespace - `cargo run` picks up Postgres/elementsd from this
compose file automatically via `dev/.env.example`'s defaults.

(`network_mode: host` doesn't fix this on Mac either, unless Docker Desktop's
"Enable host networking" setting - Settings → Resources → Network - is on, which
requires a Desktop restart that'd interrupt every other container on the machine.)

## Variables

| Variable | Required | Default | Meaning |
|---|---|---|---|
| `ENVIRONMENT` | yes | - | `development` or `production`. Gates `DISABLE_MTLS`. |
| `DISABLE_MTLS` | no | `false` | Development only: skip mTLS to node pods. Startup fails if set with `ENVIRONMENT=production`. |
| `DATABASE_URL` | yes | - | Postgres connection string for the node registry. |
| `K8S_NAMESPACE` | no | `ember-nodes` | Kubernetes namespace ember-server manages nodes in. |
| `CLN_IMAGE` | no | `ember/cln:liquid-evm-swap-94ca7a3-defbee7` | Image tag used for each node's StatefulSet. |
| `BITCOIND_SECRET_NAME` | no | `bitcoind-credentials` | Name of the k8s Secret holding the chain backend's RPC credentials (named "bitcoind" for historical reasons; points at elementsd now). |
| `LIGHTNING_NETWORK` | no | `liquid-regtest` | Network CLN nodes are configured for. |
| `NODE_STORAGE_SIZE` | no | `1Gi` | PVC size requested for each node's StatefulSet. |
| `NODE_STORAGE_CLASS` | no | cluster default | StorageClass for each node's PVC. |
| `IDLE_REAP_INTERVAL_SECS` | no | `60` | How often the idle reaper checks for idle nodes. The idle timeout itself is a live DB setting - see `ember-cli set-idle-timeout`. |
| `NODE_WAKE_TIMEOUT_SECS` | no | `30` | How long to wait for a woken node's pod to become ready before failing the triggering call. |
| `SYNC_TIMES_UTC` | no | `00:00,12:00` | Times of day (UTC) when stopped nodes are started to catch up with the chain, then stopped again unless in use. |
| `SYNC_INACTIVE_TIMES_UTC` | no | `00:00` | The same, for nodes unused for `SYNC_INACTIVE_AFTER_SECS`. |
| `SYNC_INACTIVE_AFTER_SECS` | no | `1209600` (14 days) | See above. |
| `SYNC_BATCH_SIZE` | no | `5` | How many nodes are synced at once; as soon as one is done, the next one starts. `0` turns scheduled syncs off. |
| `SUPPORTED_ASSETS` | no | (none) | Comma-separated `id:symbol:name[:precision]` entries `ListAssets` offers (`precision` = decimal places, default 8). The swap service's own node_id/addr (connect-by-default) is a live DB setting now, not an env var - see `ember-cli set-swap-service` in "Testing cross-asset payments locally" above. |
| `FAUCET_ELEMENTS_RPCCONNECT`, `FAUCET_ELEMENTS_RPCPORT`, `FAUCET_ELEMENTS_RPCUSER`, `FAUCET_ELEMENTS_RPCPASSWORD` | no | (none) | elementsd RPC for the testnet asset faucet; all four needed, else issued-asset faucets can't pay out. Faucets themselves are DB-managed: `ember-cli set-faucet`/`delete-faucet`/`list-faucets`, cooldown exemptions via `add-faucet-exempt`/`remove-faucet-exempt`/`list-faucet-exempt`. |
| `FAUCET_ELEMENTS_WALLET` | no | `faucet` | elementsd wallet the asset faucet pays from. |
| `LBTC_FAUCET_URL` | no | `https://liquidtestnet.com/api/faucet` | Faucet API the L-BTC faucet asks (always sends 100 000 sats). |
| `LISTEN_ADDR` | no | `0.0.0.0:50051` | Address the gRPC service listens on. |
| `METRICS_ADDR` | no | `0.0.0.0:9090` | Address the Prometheus metrics endpoint listens on. |
| `INTERNAL_ADDR` | no | `0.0.0.0:8080` | Plain-HTTP, cluster-internal listener node plugins poll price pairs from (`GET /v1/price-pairs`). |
| `INTERNAL_URL` | no | `http://ember-server-internal.<K8S_NAMESPACE>.svc.cluster.local:8080` | How node pods reach `INTERNAL_ADDR` - templated into each node's `PRICETIERS_EMBER_URL`. |
| `INTERNAL_GRPC_ADDR` | no | `0.0.0.0:50052` | Plaintext, cluster-internal gRPC listener serving only the read-only `ember.explorer.v1.Explorer` (for poker). |
| `SWAP_NODE_GRPC_ADDR` | no | (unset) | The swap node's cln-grpc (`host:port`) the explorer reads gossip and swap records from. Unset: the explorer's network calls fail with `FAILED_PRECONDITION`. |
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

# Image tag the scheduler uses when creating each node's StatefulSet. Built from
# a pinned commit of a CLN fork that adds Liquid support - see infra/images/cln/Dockerfile.
CLN_IMAGE=ember/cln:liquid-evm-swap-94ca7a3-defbee7

# Name of the k8s Secret holding the chain backend's RPC credentials, mounted into
# every node pod. Named "bitcoind" for historical reasons - CLN's own bcli plugin
# only ever knows "bitcoin-rpc*" config keys regardless of which chain it's pointed
# at, so this secret's values now point at the shared elementsd (Liquid) instance.
BITCOIND_SECRET_NAME=bitcoind-credentials

# Lightning network CLN nodes are configured for (liquid-regtest/liquid-testnet/liquid).
LIGHTNING_NETWORK=liquid-regtest

# PVC size requested for each node's StatefulSet.
NODE_STORAGE_SIZE=1Gi

# Optional. StorageClass for each node's PVC; leave unset to use the cluster default.
# NODE_STORAGE_CLASS=

# How often (seconds) the idle reaper checks for nodes past the idle
# timeout. The timeout itself is a live DB setting, not an env var - see
# `ember-cli set-idle-timeout` (default 900s / 15 min).
IDLE_REAP_INTERVAL_SECS=60

# Seconds to wait for a scaled-down node's pod to become ready again before
# failing a proxied call that triggered an automatic wake.
NODE_WAKE_TIMEOUT_SECS=30

# Stopped nodes are started at SYNC_TIMES_UTC to catch up with the chain (at
# SYNC_INACTIVE_TIMES_UTC once unused for SYNC_INACTIVE_AFTER_SECS),
# SYNC_BATCH_SIZE at a time. SYNC_BATCH_SIZE=0 turns this off.
SYNC_TIMES_UTC=00:00,12:00
SYNC_INACTIVE_TIMES_UTC=00:00
SYNC_INACTIVE_AFTER_SECS=1209600
SYNC_BATCH_SIZE=5

# Address ember-server's gRPC service listens on.
LISTEN_ADDR=0.0.0.0:50051

# Address the Prometheus metrics endpoint listens on.
METRICS_ADDR=0.0.0.0:9090

# Internal listener node plugins poll price pairs from.
INTERNAL_ADDR=0.0.0.0:18080
INTERNAL_URL=http://host.docker.internal:18080

# Explorer gRPC for poker, and the swap node it reads from.
INTERNAL_GRPC_ADDR=0.0.0.0:50052
# SWAP_NODE_GRPC_ADDR=localhost:19736

# Log level/filter for tracing_subscriber.
RUST_LOG=info

# --- Cross-asset payments (see "Testing cross-asset payments locally" above) ---

# The swap service's own node_id/addr is a live DB setting now, not an
# env var - fill in after first starting cln-swap, via `lightning-cli
# getinfo`'s `id`, then:
#   ember-cli set-swap-service --database-url "$DATABASE_URL" \
#     --node-id <id> --addr cln-swap:19735
# Leave it unset (the default) to turn the whole feature off.

# Assets ListAssets offers, comma-separated id:symbol:name.
# SUPPORTED_ASSETS=lbtc:L-BTC:Liquid Bitcoin

# Consumed by dev/docker-compose.yml's own variable substitution, not read
# by ember-server itself.
# ASSETSWAP_PROVIDER_NODEID=
# ASSETCHAN_ASSETS=
# PRICETIERS_EMBER_URL=http://host.docker.internal:18080
```
