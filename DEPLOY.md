# Deploying ember

A step-by-step guide to deploying `ember-server`, its per-user CLN nodes, and
the `light-app` Android client against an **existing `elementsd`**, including
every certificate the system uses.

For architecture, see the root `README.md`. For what each environment variable
does, see `dev/README.md`. Background on the infrastructure files lives in
`infra/README.md`; where this guide differs from it, this guide is newer.

```
light-app (Android) ──mTLS──▶ ember-server :50051 ──mTLS──▶ cln-<node_id> pods ──RPC──▶ elementsd
  (built-in app cert)           (listener cert)              (per-node server cert)
                                      │
                                   Postgres  (stores the CA in the `ca` table)
```

---

## Certificates

ember runs its own CA, and every certificate in the system chains to it. Only
one certificate is a file you handle yourself.

| Certificate | Created by | When | Your job |
|---|---|---|---|
| **ember CA** (ECDSA P-256, valid 10 years) | `ember-server` or `ember-cli`, through `Registry::load_or_create_ca` | The first time either one connects to an empty database. Stored in Postgres in the `ca` table | **Back it up** |
| **Listener cert** (what the app sees) | `ember-server` | Every boot, covering the hostnames in `LISTENER_SANS` | Set `LISTENER_SANS` |
| **ember-server → node client cert** | `ember-server` | Every boot, kept only in memory | Nothing |
| **Per-node server cert** | `ember-server` | Each `Register`/`Recover`; stored in Secret `cln-<id>-certs` and copied to the node's PVC | Nothing |
| **Device cert** (one per phone) | The CA signs the phone's request (CSR) | During `Register`/`Recover` | Nothing |
| **App "pre-auth" cert + key + CA cert** | `ember-cli gen-app-cert` | Once per deployment | **Generate it and build it into the app** (step 7) |

> ⚠️ **The `ca` table is the one piece of state that cannot be recreated.**
> If `ember-server` is ever pointed at an empty database, or one restored from
> a backup taken before the CA existed, it silently creates a **new** CA. After
> that, every existing node pod rejects ember-server and every installed app
> rejects the server. There is no rotation path. Back up the database, the
> `ca` table included.

---

## 0. Prerequisites

- `kubectl` with `kubectl config current-context` pointing at the target cluster.
- A container registry the cluster can pull from. You can skip this on Docker
  Desktop's built-in Kubernetes, which shares the host's image cache.
- **Postgres 14+**. Either deploy it into the cluster from the official
  `postgres:17` image (step 2b, manifest included), or use a managed
  instance (RDS / Cloud SQL / ...).
- `docker` (with `buildx`), Rust/cargo, `protoc`, `psql`, `openssl`.
  The Android SDK/NDK is only needed for the app; `light-app/scripts/bootstrap.sh`
  installs it.
- An **elementsd** that meets all of these:
  - Its RPC port is reachable **from inside the pods**, with `-rpcbind`/`-rpcallowip`
    allowing the pod network.
  - It runs with `-server=1 -txindex=1`, plus `-validatepegin=0` on regtest or testnet.
  - Its chain matches the CLN network you will set in `LIGHTNING_NETWORK`:

    | elementsd `-chain=` | `LIGHTNING_NETWORK` |
    |---|---|
    | `liquid-regtest` | `liquid-regtest` |
    | `liquidtestnet` | `liquid-testnet` |
    | `liquidv1` | `liquid` |

  - Only if you deploy the swap node: it has a loaded wallet named `faucet`, or you
    change `ASSETCHAN_ELEMENTS_WALLET` to match yours. On testnet, create it with
    `elements-cli createwallet faucet` and fund it from the public Liquid testnet
    faucet. Mining can't fund it there.

To run elementsd **in the cluster** instead, use `infra/k8s/elementsd/`. It meets
everything above. Its `LIQUID_NETWORK` env picks the chain, using the
`LIGHTNING_NETWORK` spelling: `liquid-testnet` (the default) or `liquid-regtest`
(meant for tests). Build its image in step 1, then run this after step 2 (namespace):

```bash
# First, in infra/k8s/elementsd/deployment.yaml: set image: to $REG/ember-elementsd:latest
# and imagePullPolicy: to Always (IfNotPresent only suits images that are never pushed).
kubectl create secret generic elementsd-credentials -n ember-nodes \
  --from-literal=rpcuser=<user> --from-literal=rpcpassword=<pass>
kubectl apply -f infra/k8s/elementsd/deployment.yaml
```

On testnet it must sync the chain before CLN nodes are usable. Watch
`kubectl logs -n ember-nodes elementsd-0 -f`, or check `verificationprogress` with:

```bash
kubectl exec -n ember-nodes elementsd-0 -- elements-cli -chain=liquidtestnet \
  -rpcport=7041 -rpcuser=<user> -rpcpassword=<pass> getblockchaininfo
```

Check elementsd:

```bash
elements-cli -rpcconnect=<host> -rpcport=<port> -rpcuser=<user> -rpcpassword=<pass> \
  getblockchaininfo        # "chain" is liquidtestnet, liquid-regtest or liquidv1
```

If you don't have an elementsd yet, run one in the cluster on Liquid testnet
(step 2c).

Throughout this guide:

```bash
export REG=ghcr.io/liquid-lightning      # GitHub Container Registry, under the org
export EMBER_HOST=<ember.example.com>  # the hostname or IP phones will connect to
```

---

## 1. Build and push images

### Log in to the registry

Images go to GitHub Container Registry (ghcr.io). `ember-server` is normally
published by the **Publish image** workflow (Actions tab → Publish image → Run
workflow), which needs no login. To push by hand, log in with a GitHub personal
access token (classic) with the `write:packages` scope:

```bash
echo <token> | docker login ghcr.io -u <github-user> --password-stdin
```

> Don't mix `sudo` and non-`sudo` docker commands. `docker login` saves
> credentials in the invoking user's `~/.docker/config.json`. A `sudo docker push`
> reads root's config instead and fails with
> `push access denied ... insufficient_scope`. On Linux, use
> `sudo usermod -aG docker $USER` so you can run docker without `sudo`.

### Build

Build for the **cluster nodes' CPU architecture**. An Apple Silicon Mac builds
`arm64` by default, which fails on `amd64` nodes with `exec format error`.

```bash
cd ember
PLATFORM=linux/amd64   # or linux/arm64; check with: kubectl get nodes -o wide

# CLN node image: compiles a Liquid-enabled CLN fork from source, so it takes several minutes.
docker buildx build --platform $PLATFORM \
  -t $REG/ember-cln:liquid-evm-swap-5c8a825-defbee7 --push infra/images/cln

# ember-server: the build context is the repo root.
docker buildx build --platform $PLATFORM \
  -t $REG/ember-server:latest -f infra/images/server/Dockerfile --push .

# Only if you run elementsd in the cluster (see step 0).
docker buildx build --platform $PLATFORM \
  -t $REG/ember-elementsd:latest --push infra/k8s/elementsd

# elementsd: only if you run it in the cluster (step 2c).
docker buildx build --platform $PLATFORM \
  -t $REG/ember-elementsd:23.3.4 --push infra/k8s/elementsd

# ember-cli on your own machine: needed for the certificate and settings steps.
cargo build --release --package cli --bin ember-cli
export EMBER_CLI=$PWD/target/release/ember-cli
```

On Docker Desktop's Kubernetes, a plain `docker build -t ...` without `--push`
is enough.

### Private images

Packages on ghcr.io start out private. Either make each one public (the
package's page on GitHub → Package settings → Change visibility), or create a
pull secret from a personal access token (classic) with the `read:packages`
scope. Add it to **both** service accounts:

- `ember-server` runs the ember-server pod.
- `default` runs the node pods that ember-server creates, and `cln-swap`.

```bash
kubectl create secret docker-registry regcred -n ember-nodes \
  --docker-server=ghcr.io \
  --docker-username=<github-user> --docker-password=<token>
for sa in ember-server default; do
  kubectl patch serviceaccount $sa -n ember-nodes \
    -p '{"imagePullSecrets":[{"name":"regcred"}]}'
done
```

Run this after step 2, which creates the namespace and the `ember-server`
service account.

---

## 2. Namespace and RBAC

```bash
kubectl apply -f infra/k8s/ember/namespace.yaml   # creates the ember-nodes namespace
kubectl apply -f infra/k8s/ember/rbac.yaml        # permissions limited to ember-nodes
```

---

## 2b. Postgres

Pick **one** option.

### Option A: in the cluster, from the official image (`infra/k8s/postgres/`)

You don't need to build anything; the cluster pulls `postgres:17` from Docker Hub.

```bash
# Generate a password and save it somewhere safe (a password manager).
export PG_PASSWORD="$(openssl rand -hex 24)"

kubectl create secret generic postgres-credentials -n ember-nodes \
  --from-literal=user=ember \
  --from-literal=password="$PG_PASSWORD" \
  --from-literal=db=ember

kubectl apply -f infra/k8s/postgres/deployment.yaml
kubectl rollout status statefulset/postgres -n ember-nodes

# Check it works:
kubectl exec -n ember-nodes postgres-0 -- psql -U ember -d ember -c 'select version();'
```

What this gives you:

- A StatefulSet with a 5Gi PVC, so data survives pod restarts.
- A `ClusterIP` Service. Postgres is **not** reachable from outside the cluster.

The two connection strings you'll use:

```bash
# Used by ember-server inside the cluster (step 3):
export DATABASE_URL_CLUSTER="postgres://ember:$PG_PASSWORD@postgres.ember-nodes.svc.cluster.local:5432/ember"
# Used from your machine, through a port-forward (steps 4, 8, 9):
export DATABASE_URL="postgres://ember:$PG_PASSWORD@localhost:15432/ember"
```

The database **tables** don't need any setup. ember creates and migrates the
schema itself the first time `ember-cli` or `ember-server` connects.

### Option B: a plain Docker container on a server

Use this when Postgres runs on a separate host outside the cluster:

```bash
docker run -d --name ember-postgres --restart unless-stopped \
  -e POSTGRES_USER=ember -e POSTGRES_PASSWORD="$PG_PASSWORD" -e POSTGRES_DB=ember \
  -v ember-pgdata:/var/lib/postgresql/data \
  -p 5432:5432 postgres:17
```

- Firewall port 5432 so **only the cluster nodes and you** can reach it.
- `DATABASE_URL_CLUSTER` and `DATABASE_URL` are then both
  `postgres://ember:<pass>@<that-host>:5432/ember`.

### Option C: managed Postgres (RDS, Cloud SQL, Neon, ...)

This is the safest choice once real funds are involved: you get automated
backups and point-in-time restore of the `ca` table.

1. Create a database named `ember` and a user that owns it.
2. Allow access from the cluster's network.
3. Add `?sslmode=require` to the connection URL if the provider requires TLS.

---

## 2c. (Optional) elementsd on Liquid testnet, in the cluster

Skip this if you already have an elementsd that meets step 0. Otherwise,
`infra/k8s/elementsd/` runs one shared elementsd as a StatefulSet. Every CLN
pod talks to it.

### One network setting, three places

The chain comes from one value, spelled the CLN way. It must be the same in all
three manifests:

| File | Variable | Value |
|---|---|---|
| `infra/k8s/elementsd/deployment.yaml` | `LIQUID_NETWORK` | `liquid-testnet` |
| `infra/k8s/ember/deployment.yaml` | `LIGHTNING_NETWORK` | `liquid-testnet` |
| `infra/k8s/cln-swap/deployment.yaml` | `LIGHTNINGD_NETWORK` | `liquid-testnet` |

elementsd's startup script turns `liquid-testnet` into `-chain=liquidtestnet`
and adds `-addnode` peers, because Liquid testnet has no DNS seeds. The only
other accepted value is `liquid-regtest`, which the e2e suite uses.

### Deploy

1. Set `image:` in `infra/k8s/elementsd/deployment.yaml` to
   `$REG/ember-elementsd:23.3.4` (built in step 1). Change `imagePullPolicy` to
   `Always` if the image comes from a registry.
2. Create the RPC credentials elementsd itself uses, then deploy:

   ```bash
   export ELEMENTS_RPCUSER=ember
   export ELEMENTS_RPCPASSWORD="$(openssl rand -hex 24)"   # save it somewhere safe

   kubectl create secret generic elementsd-credentials -n ember-nodes \
     --from-literal=rpcuser="$ELEMENTS_RPCUSER" \
     --from-literal=rpcpassword="$ELEMENTS_RPCPASSWORD"

   kubectl apply -f infra/k8s/elementsd/deployment.yaml
   kubectl rollout status statefulset/elementsd -n ember-nodes
   ```

3. In step 3, use these values for `bitcoind-credentials`:
   `rpcconnect=elementsd.ember-nodes.svc.cluster.local`, `rpcport=7041`, and the
   same user and password as above.

Define a helper for the commands below:

```bash
ecli() {
  kubectl exec -n ember-nodes elementsd-0 -- elements-cli -chain=liquidtestnet \
    -rpcport=7041 -rpcuser="$ELEMENTS_RPCUSER" -rpcpassword="$ELEMENTS_RPCPASSWORD" "$@"
}
```

### Wait for the sync

elementsd downloads the whole testnet chain from its peers, at one block per
minute since launch. This takes a while, often hours. Watch progress with:

```bash
ecli getblockchaininfo | jq '{chain, blocks, headers, verificationprogress, initialblockdownload}'
ecli getconnectioncount             # must be > 0; if it stays 0, the pod can't reach the -addnode peers
kubectl logs -n ember-nodes elementsd-0 --tail=20
```

If the pod gets **OOMKilled** right after the
`LoadBlockIndexGuts: ... untrimmed (fully in-memory) headers` line, it's
missing `-trim_headers=1`. Liquid headers carry the federation's signatures,
so keeping millions of them in RAM takes several GiB. The manifest sets this
flag for testnet. Without it, you'd have to raise the memory limit well above
4Gi.

`chain` must say `liquidtestnet`. **Don't deploy ember-server or any CLN node
until `initialblockdownload` is `false`.** CLN's bcli waits on a syncing backend
and node pods appear stuck.

Storage notes:

- The PVC starts at 20Gi, and `-txindex=1` makes it grow over time. Check usage
  with `kubectl exec -n ember-nodes elementsd-0 -- du -sh /data/liquidtestnet`,
  and resize the PVC before it fills.
- Each chain gets its own subdirectory (`/data/liquidtestnet`,
  `/data/liquidregtest`), so switching `LIQUID_NETWORK` leaves the other chain's
  data intact.
- Protect the synced chain from accidental deletion (see "Moving or keeping
  elementsd's data" below):

  ```bash
  PV=$(kubectl get pvc data-elementsd-0 -n ember-nodes -o jsonpath='{.spec.volumeName}')
  kubectl patch pv $PV -p '{"spec":{"persistentVolumeReclaimPolicy":"Retain"}}'
  ```

### Funds and an asset (only for the swap node, step 8)

Nobody can mine testnet blocks. L-BTC comes from the faucet, and you issue
assets yourself:

```bash
ecli createwallet faucet            # the name cln-swap's ASSETCHAN_ELEMENTS_WALLET expects
ecli -rpcwallet=faucet getnewaddress "" bech32
# Request L-BTC to that address at https://liquidtestnet.com/faucet, wait about a minute, then:
ecli -rpcwallet=faucet getbalance

ecli -rpcwallet=faucet issueasset 1000 0 false   # take "asset" from the output
```

- The new asset id goes into `ASSETCHAN_ASSETS` (step 8a) and
  `SUPPORTED_ASSETS` (step 5).
- Testnet L-BTC's asset id is
  `144c654344aa716d6f3abcc1ca90e5641e4e2a7f633bc09fe3baf64585819a49`.
- Look up transactions at `https://blockstream.info/liquidtestnet/tx/<txid>`.
- elementsd doesn't always reload named wallets after a restart. If the swap
  node logs `Requested wallet does not exist or is not loaded`, run
  `ecli loadwallet faucet`.

### Switching an existing cluster from regtest to testnet

- Every node ember-server already created has its network fixed in its own
  StatefulSet (`LIGHTNINGD_NETWORK`), along with an on-chain wallet on the old
  chain. After the switch those nodes can't work against the testnet elementsd.
  Treat them as throwaway regtest nodes: delete their StatefulSets and PVCs and
  register again.
- The `cln-swap` node's PVC also holds regtest state. Delete it, or point
  `cln-swap` at a fresh PVC, and run `set-swap-service` again with the new node
  id (step 8b).
- The regtest chain data stays in `/data/liquidregtest` on the elementsd PVC,
  so switching back later works.

### Moving or keeping elementsd's data

The synced chain lives only on PVC `data-elementsd-0`.

- Re-applying or editing the StatefulSet reuses that PVC automatically.
- **Deleting the `ember-nodes` namespace deletes it** (see Teardown).
- To move the chain to another cluster, scale elementsd to 0 and copy `/data`
  out through a helper pod that mounts the PVC
  (`tar czf - -C /data . > elementsd-data.tgz`). Extract it into the new PVC the
  same way before the new elementsd starts.

---

## 3. Secrets

Create these imperatively so real credentials never touch disk:

```bash
# The connection string ember-server uses (from step 2b).
kubectl create secret generic ember-database -n ember-nodes \
  --from-literal=url="$DATABASE_URL_CLUSTER"

# "bitcoind" is a historical name: CLN's bcli plugin only knows bitcoin-rpc* keys.
# These values point at your elementsd.
kubectl create secret generic bitcoind-credentials -n ember-nodes \
  --from-literal=rpcconnect=<elementsd host as seen FROM PODS> \
  --from-literal=rpcport=<rpc port> \
  --from-literal=rpcuser=<user> \
  --from-literal=rpcpassword=<pass>
```

What to use for `rpcconnect`:

| Where elementsd runs | `rpcconnect` | `rpcport` |
|---|---|---|
| In the cluster (`infra/k8s/elementsd/`, step 2c) | `elementsd.ember-nodes.svc.cluster.local` | `7041` |
| docker-compose on the same Mac (Docker Desktop k8s) | `host.docker.internal` | `27041` |
| A separate host | that host's IP or DNS name | its RPC port |

---

## 4. Create the CA and the app certificate

Do this **before** the first deploy, so you can confirm the CA is stored before
anything depends on it. `gen-app-cert` runs the migrations, creates the CA if
there isn't one, and issues the app's pre-auth certificate.

```bash
# With Option A (in-cluster Postgres), open a tunnel first and leave it running:
kubectl port-forward -n ember-nodes svc/postgres 15432:5432 &
# DATABASE_URL must point at localhost:15432 (see step 2b).

mkdir -p ~/ember-certs && chmod 700 ~/ember-certs && cd ~/ember-certs

$EMBER_CLI gen-app-cert --database-url "$DATABASE_URL" \
  --out-cert app-cert.pem --out-key app-key.pem

# Export the CA certificate (public half only):
psql "$DATABASE_URL" -t -A -c "select ca_cert_pem from ca" > ca.pem
```

Check the results:

```bash
openssl x509 -in ca.pem -noout -subject -dates        # subject CN=ember-ca, valid ~10 years
openssl verify -CAfile ca.pem app-cert.pem            # app-cert.pem: OK
```

Then:

- **Back up the database now.** `ca_key_pem` lives in the `ca` table.
- Keep `~/ember-certs` out of git. `app-key.pem` gets built into the APK, so it
  is not a real secret, but it is specific to this deployment.

---

## 5. Configure and deploy ember-server

Edit `infra/k8s/ember/deployment.yaml`:

```yaml
image: <REG>/ember-server:latest
imagePullPolicy: Always             # the file says IfNotPresent, which is only right for local-only images
env:
  - name: ENVIRONMENT
    value: production               # DISABLE_MTLS is refused in production
  - name: CLN_IMAGE
    value: <REG>/ember-cln:liquid-evm-swap-5c8a825-defbee7
  - name: LIGHTNING_NETWORK
    value: liquid-testnet           # must match elementsd's chain (see step 0)
  - name: LISTENER_SANS
    value: <EMBER_HOST>,localhost   # every hostname or IP the app connects to
  # Optional:
  # - name: SUPPORTED_ASSETS
  #   value: "lbtc:L-BTC:Liquid Bitcoin,<64-hex asset id>:TKN:My Token"
  # - name: NODE_STORAGE_CLASS
  #   value: <storageclass>
  # - name: NODE_STORAGE_SIZE
  #   value: 1Gi
```

How `LISTENER_SANS` works:

- It must contain the exact host in the app's `EMBER_ADDR`.
- IP addresses work; they are added as IP SANs.
- The listener cert is re-issued on every boot, so changing hostnames later only
  needs this env change and a restart. No app rebuild.

Deploy:

```bash
kubectl apply -f infra/k8s/ember/deployment.yaml
kubectl rollout status deployment/ember-server -n ember-nodes
kubectl logs -n ember-nodes deploy/ember-server
```

---

## 6. Expose ember-server to the internet

The manifest's Service is `ClusterIP`. Expose it at **layer 4 with TLS
passthrough**. ember-server does its own mTLS, so anything that terminates TLS
in front of it (an HTTPS Ingress, or a TLS-terminating L7 load balancer) hides
the client certificate and every call fails.

```bash
kubectl patch svc ember-server -n ember-nodes -p '{"spec":{"type":"LoadBalancer"}}'
kubectl get svc ember-server -n ember-nodes     # take the EXTERNAL-IP and point DNS for $EMBER_HOST at it
```

**Never expose `ember-server-internal`** (port 8080). It is plain HTTP for the
node plugins only.

Test the handshake using the app identity:

```bash
openssl s_client -connect $EMBER_HOST:50051 -servername $EMBER_HOST \
  -CAfile ~/ember-certs/ca.pem \
  -cert ~/ember-certs/app-cert.pem -key ~/ember-certs/app-key.pem \
  -alpn h2 </dev/null 2>/dev/null | grep -E "Verify return code|subject="
# Expect: Verify return code: 0 (ok)
```

---

## 7. Build the Android app with the deployment's certificates

`ember-client/build.rs` builds three files into the binary at **compile time**:
`app-cert.pem`, `app-key.pem` and `ca.pem`. The copies in
`ember-client/.resources/tls/` are a **dev placeholder that no real server
trusts**. You must replace them.

### 7a. Point the build at your certificates

**Option A (recommended): environment variables.** The repo stays untouched.

```bash
export EMBER_APP_CERT=~/ember-certs/app-cert.pem
export EMBER_APP_KEY=~/ember-certs/app-key.pem
export EMBER_CA_CERT=~/ember-certs/ca.pem
```

**Option B: copy the files over the placeholder.** Don't commit them.

```bash
cp ~/ember-certs/{app-cert.pem,app-key.pem,ca.pem} ../ember-client/.resources/tls/
```

### 7b. Point the app at the server

Set these in the same shell as 7a. `light-app/app/build.gradle.kts` reads
them at build time; you don't need to edit the file.

```bash
export EMBER_ADDR=https://$EMBER_HOST:50051   # the scheme, host and port the phone dials
export EMBER_NETWORK=liquid-testnet           # must match ember-server's LIGHTNING_NETWORK
```

- Instead of environment variables, you can pass `-PEMBER_ADDR=...` and
  `-PEMBER_NETWORK=...` to `./gradlew`.
- If unset, `EMBER_ADDR` defaults to `https://10.0.2.2:50051` (the Android
  emulator's alias for your machine) and `EMBER_NETWORK` defaults to
  `liquid-testnet`.
- `EMBER_HOST` is the hostname alone, with no scheme or port. `EMBER_ADDR` is
  the full URL.

### 7c. Build

Run this **from the same shell**, so Gradle's Rust step (`scripts/build-rust.sh`)
inherits the `EMBER_*` variables:

```bash
cd light-app
./gradlew clean :app:assembleRelease    # or :app:assembleDebug
```

- `clean` forces cargo to rebuild `ember-client` with the new certificates.
- Release signing uses your Android keystore properties: `storeFile`,
  `storePassword`, `keyAlias`, `keyPassword`. That key is unrelated to ember's
  certificates.

> You only need to rebuild the app if the **CA** changes. Changes to the
> hostname or `LISTENER_SANS` don't need a rebuild, unless `EMBER_ADDR`
> itself changes.

---

## 8. (Optional) Cross-asset swap node

### 8a. Edit the manifest

In `infra/k8s/cln-swap/deployment.yaml`, set:

- `image` to `<REG>/ember-cln:liquid-evm-swap-5c8a825-defbee7`
- `LIGHTNINGD_NETWORK` to match `LIGHTNING_NETWORK` (both default to `liquid-testnet`)
- `ASSETCHAN_ASSETS` to **your** issued asset ids. The hardcoded id belongs to a
  different chain.
- `ASSETCHAN_ELEMENTS_WALLET` to an elementsd wallet that exists

### 8b. Deploy and register it

```bash
kubectl apply -f infra/k8s/cln-swap/deployment.yaml
SWAP_ID=$(kubectl exec -n ember-nodes cln-swap-0 -- \
  lightning-cli --network=liquid-testnet getinfo | jq -r .id)   # your LIGHTNING_NETWORK

$EMBER_CLI set-swap-service --database-url "$DATABASE_URL" \
  --node-id "$SWAP_ID" --addr cln-swap.ember-nodes.svc.cluster.local:19735
$EMBER_CLI set-price-pair --database-url "$DATABASE_URL" \
  --from-asset lbtc --to-asset <asset-id> --rate-ppm 1000000
```

`set-price-pair` writes both directions at once: paying L-BTC for the asset
(`--rate-ppm` msat of `--from-asset` per 1 000 000 msat of `--to-asset`) and the
reverse, paying the asset for L-BTC (1e12 / rate, rounded up in the swap
service's favour). `--one-way` skips the reverse. Pairs are keyed by both
assets, so several assets can each pay for L-BTC. For assets with the same
precision, a price of `P` sat per unit is `--rate-ppm P*100` from L-BTC, or
`--from-asset <asset-id> --to-asset lbtc --rate-ppm 100000000000000/P`.
`list-price-pairs` shows what is set; `delete-price-pair --from-asset ...
--to-asset ...` removes a pair and its reverse.

### 8c. Finish

- Add the asset to `SUPPORTED_ASSETS` on ember-server and restart it.
- **Back up the `cln-swap` PVC.** The node generates its own `hsm_secret`, so it
  cannot be recreated from anything else.

### 8c'. Let the explorer read the swap node

ember-server's explorer (`ember.explorer.v1.Explorer`, served to poker - see
the README's "Explorer") reads gossip and swap records from the swap node over
its cln-grpc, with the same mTLS identity it uses for every per-user node. For
that, the swap node's cln-grpc must present certificates from ember's own CA
instead of the ones it generated for itself:

```bash
$EMBER_CLI gen-swap-certs --database-url "$DATABASE_URL" | kubectl apply -f -
kubectl rollout restart statefulset/cln-swap -n ember-nodes
kubectl logs -n ember-nodes cln-swap-0 -c copy-certs   # "installed cln-grpc certificates ..."
```

The same Secret holds the certificate `wakeup-plugin` uses to ask ember-server
to start a stopped user node when a payment arrives for it, so do this even
without an explorer. Check that the plugin is on:

```bash
kubectl logs -n ember-nodes cln-swap-0 | grep -i wakeup   # "waking stopped peers through https://..."
```

If it's off, the log says why. A Secret made before `gen-swap-certs` issued
`wake-client.pem` needs to be generated again.

The Secret holds ember's CA key, as every per-user node's Secret does (cln-grpc
won't start without its CA key), so don't save the command's output to a file.
`infra/k8s/ember/deployment.yaml` already points `SWAP_NODE_GRPC_ADDR` at
`cln-swap.ember-nodes.svc.cluster.local:19736`; then apply the network policy
that keeps the explorer's plaintext port for poker only:

```bash
kubectl apply -f infra/k8s/ember/deployment.yaml -f infra/k8s/ember/networkpolicy.yaml
```

### 8d. Users' on-chain asset wallets

CLN's own wallet only holds L-BTC: it skips every output in another asset. So
each user node keeps its on-chain assets in its **own elementsd wallet**,
`cln-<node-id>`. The scheduler passes the name as `ASSETCHAN_ELEMENTS_WALLET`,
and the node's entrypoint creates or loads the wallet at boot. The app
receives, sends and funds asset channels through it.

- Liquid fees are always L-BTC, paid from that same wallet. The app shows its
  L-BTC as "Fee balance" and tops it up from the user's CLN wallet.
- The keys of these wallets live in elementsd, not in the user's mnemonic:
  **back up elementsd's wallets** (`/data/<chain>/wallets/` on its PVC). They
  are the only copy of users' on-chain assets.
- With more than one wallet loaded, every wallet RPC needs `-rpcwallet=<name>`
  (for example `-rpcwallet=faucet`).
- Nodes created before this change have neither variable up to date. Set both
  on every existing user node (its pod restarts once). They also keep their
  old ports: their Service and the gRPC address ember stored for them say
  9735/9736, while the image now defaults to 19735/19736 (see "Ports" below):

  ```bash
  IDS="<asset id>,<asset id>"    # every issued asset, as in SUPPORTED_ASSETS
  for sts in $(kubectl get sts -n ember-nodes -l app.kubernetes.io/name=cln -o name); do
    kubectl set env -n ember-nodes "$sts" ASSETCHAN_ASSETS="$IDS" \
      ASSETCHAN_ELEMENTS_WALLET="${sts#statefulset.apps/}" \
      CLN_P2P_PORT=9735 CLN_GRPC_PORT=9736
  done
  ```

### Ports

CLN nodes listen on **19735** (p2p), **19736** (cln-grpc) and **19737**
(assetswap-plugin's own `cln.assetswap.v1.AssetSwap` gRPC service, which
ember-server's asset RPCs use). 19735 is Liquid testnet's default p2p port.
`entrypoint.sh` pins them (`CLN_P2P_PORT`/`CLN_GRPC_PORT`/`ASSETSWAP_GRPC_PORT`),
the scheduler passes them to every node it creates, and `cln-swap`'s Service
uses them too, so the swap service is registered as
`cln-swap.ember-nodes.svc.cluster.local:19735` (`set-swap-service`, step 8b).
After switching an existing `cln-swap` to these ports, run `set-swap-service`
again with `:19735`.

ember-server reaches the AssetSwap service on the same host as a node's stored
gRPC address, on port 19737. Nodes created before assetswap-plugin served it
have no 19737 port on their Service. Once they run an image with it, add the
port to each node's Service:

```bash
for svc in $(kubectl get svc -n ember-nodes -l app.kubernetes.io/name=cln -o name); do
  kubectl patch -n ember-nodes "$svc" --type=json -p \
    '[{"op":"add","path":"/spec/ports/-","value":{"name":"assetswap-grpc","port":19737,"targetPort":19737}}]'
done
```

---

## 9. Verify end to end

`ember-cli register` and the other gRPC commands **do not work** against the
mTLS listener yet: `ember-cli` has no client identity (see the root README's
"Open items"). Use the `ember-client` example instead. It runs `Register`,
reconnects with the issued device certificate, then calls `getinfo`.

```bash
cd ember-client
EMBER_APP_CERT=~/ember-certs/app-cert.pem \
EMBER_APP_KEY=~/ember-certs/app-key.pem \
EMBER_CA_CERT=~/ember-certs/ca.pem \
EMBER_ADDR=https://$EMBER_HOST:50051 \
  cargo run --example basic

kubectl get pods -n ember-nodes                     # a new cln-<uuid>-0 pod should reach Running
kubectl get secrets -n ember-nodes | grep -- -certs # cln-<uuid>-certs, created automatically
```

Then install the APK and create a wallet. Onboarding should end with
**"Node ready — device certificate stored"**.

Useful settings, all live database settings with no restart needed:

```bash
$EMBER_CLI set-idle-timeout --database-url "$DATABASE_URL" <seconds>   # default 900
$EMBER_CLI set-max-nodes    --database-url "$DATABASE_URL" <count>
```

Stopped nodes are started at 00:00 and 12:00 UTC to catch up with the chain
(only at 00:00 once unused for 14 days), 5 at a time, and stopped again unless
in use. Change this with the `SYNC_*` env vars on the ember-server deployment;
see `dev/README.md`.

New channels give a node 2016 blocks (about 33 hours) to answer a peer that
broadcasts an old channel state (`CLN_WATCHTIME_BLOCKS` in the CLN image).
Keep that well above the longest gap between two syncs. Channels opened before
this was set keep their old, much shorter delay.

---

## Postgres backups

The database contains the **CA private key**, so losing it means losing every
node and every installed app (see "Certificates"). If you run Postgres yourself
(Option A or B), back it up regularly and keep the backups off the cluster.

```bash
# Option A (in-cluster):
kubectl exec -n ember-nodes postgres-0 -- pg_dump -U ember -Fc ember > ember-$(date +%F).dump
# Option B (Docker on a server):
docker exec ember-postgres pg_dump -U ember -Fc ember > ember-$(date +%F).dump
```

To restore into an **empty** database, do it **before** ember-server starts.
Otherwise ember-server creates a new CA first.

```bash
kubectl scale deploy/ember-server -n ember-nodes --replicas=0
kubectl exec -i -n ember-nodes postgres-0 -- pg_restore -U ember -d ember --clean --if-exists < ember-<date>.dump
kubectl scale deploy/ember-server -n ember-nodes --replicas=1
```

Check after a restore that the CA is the one your apps were built with:

```bash
psql "$DATABASE_URL" -t -A -c "select ca_cert_pem from ca" | diff - ~/ember-certs/ca.pem && echo "CA unchanged"
```

---

## Troubleshooting

| Symptom | Cause / fix |
|---|---|
| `push access denied ... insufficient_scope` | Not logged in to the registry, the wrong user, or `sudo` reading root's credentials. See step 1. |
| `exec format error` in pod logs | Image built for the wrong CPU architecture. Rebuild with `--platform`. |
| `ImagePullBackOff` | Tag not pushed, `CLN_IMAGE` or `image:` doesn't match the tag, or a private repo without a pull secret on **both** service accounts. |
| App: unknown CA / handshake failure | The app was built with the placeholder certs or another deployment's `ca.pem`. Redo step 7. |
| App: hostname mismatch | The `EMBER_ADDR` host is missing from `LISTENER_SANS`. |
| Client certificate never reaches ember-server | Something in front of it terminates TLS. Switch to L4 passthrough. |
| Node pod CrashLoop with bcli or RPC errors | `bitcoind-credentials` is unreachable from pods, wrong credentials, or the chain doesn't match `LIGHTNING_NETWORK`. |
| Every proxied call fails after a database change | A new CA was generated. Restore the `ca` table from backup. |
| ember-server logs connection refused or timeout to Postgres | `postgres-0` isn't Ready yet (`kubectl get pods -n ember-nodes`), or the `url` in `ember-database` uses `localhost` instead of `postgres.ember-nodes.svc.cluster.local`. |
| `ember-cli`: connection refused on `localhost:15432` | The `kubectl port-forward` from step 4 isn't running. |
| ember-server exits: `GLIBC_2.xx not found` | The server Dockerfile's builder and runtime use different Debian releases. Use the same release in both stages. |

---

## Teardown

```bash
kubectl delete -f infra/k8s/ember/deployment.yaml -f infra/k8s/ember/rbac.yaml \
  -f infra/k8s/ember/namespace.yaml
```

Deleting the namespace also deletes **every** user node's
StatefulSet, Service, Secret and PVC, along with the funds-bearing node state
on those PVCs. Back them up first if they hold anything real. It also deletes
elementsd's PVC, so a testnet node has to sync the whole chain again unless
you set its PV to `Retain` (step 2c).
