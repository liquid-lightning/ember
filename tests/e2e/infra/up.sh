#!/usr/bin/env bash
# Brings up a complete, isolated ember deployment for the e2e tests in its
# own namespace (default ember-e2e) of the current kubectl context:
#
#   postgres, elementsd (liquid-regtest, funded "faucet" wallet, one issued
#   test asset), ember-server (built from this checkout), cln-swap (the
#   swap provider, assetswap "server" mode)
#
# then configures it the way an operator would (swap service, price pair)
# and port-forwards ember-server's gRPC and Postgres to localhost. Everything
# the tests need to find it is written to tests/e2e/.state/env.
#
# Reuses the real manifests from the infra repo (rewritten to the e2e namespace),
# so the tests exercise the actual deployment, not a test-only copy. Never
# touches any other namespace; down.sh deletes this one.
set -euo pipefail

E2E_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REPO_ROOT="$(cd "$E2E_DIR/../.." && pwd)"
STATE="$E2E_DIR/.state"
# The private infra repo, checked out next to this one by default.
MANIFESTS="${EMBER_INFRA_DIR:-$REPO_ROOT/../infra}/ember/k8s"

NS="${EMBER_E2E_NAMESPACE:-ember-e2e}"
GRPC_PORT="${EMBER_E2E_GRPC_PORT:-50151}"
PG_PORT="${EMBER_E2E_PG_PORT:-15433}"
# Same default ember-server itself uses (bin/server/src/config.rs).
CLN_IMAGE="${EMBER_E2E_CLN_IMAGE:-$(grep -oE 'ember/cln:[A-Za-z0-9._-]+' "$REPO_ROOT/bin/server/src/config.rs" | head -1)}"
ELEMENTSD_IMAGE="ember/elementsd:latest"
RPC_USER=ember
RPC_PASS=embertest

log() { echo "--- $* ---"; }

if [ ! -d "$MANIFESTS" ]; then
    echo "no manifests at $MANIFESTS: clone the infra repo next to ember, or set EMBER_INFRA_DIR" >&2
    exit 1
fi

# --- safety ------------------------------------------------------------------
CTX="$(kubectl config current-context)"
case "$CTX" in
    docker-desktop | rancher-desktop | minikube | orbstack | kind-* | k3d-*) ;;
    *)
        if [ "${EMBER_E2E_ALLOW_CONTEXT:-}" != "$CTX" ]; then
            echo "refusing to run against kube context '$CTX' (not a known local cluster)." >&2
            echo "set EMBER_E2E_ALLOW_CONTEXT=$CTX to override." >&2
            exit 1
        fi
        ;;
esac
if kubectl get namespace "$NS" >/dev/null 2>&1; then
    if [ "$(kubectl get namespace "$NS" -o jsonpath='{.metadata.labels.ember\.dev/e2e}')" != "true" ]; then
        echo "namespace $NS exists and isn't an e2e namespace - refusing to touch it" >&2
        exit 1
    fi
    echo "namespace $NS already exists - run 'task e2e:down' first for a clean run" >&2
    exit 1
fi

# Rewrites a production manifest from ember-nodes to the e2e namespace,
# including in-cluster DNS names like ember-server-internal.ember-nodes.svc,
# and from liquid-testnet (the manifests' default) to liquid-regtest, which
# the suite needs to mine blocks and mint its own coins: elementsd's
# LIQUID_NETWORK, ember-server's LIGHTNING_NETWORK, cln-swap's
# LIGHTNINGD_NETWORK.
render() {
    sed -e "s/ember-nodes/$NS/g" -e "s/^\( *value: \)liquid-testnet\$/\1liquid-regtest/" "$1"
}

elements() {
    kubectl exec -n "$NS" elementsd-0 -- elements-cli -chain=liquid-regtest \
        -rpcuser="$RPC_USER" -rpcpassword="$RPC_PASS" -rpcport=7041 "$@"
}
faucet() { elements -rpcwallet=faucet "$@"; }
json() { python3 -c "import json,sys; d=json.load(sys.stdin); print($1)"; }

rm -rf "$STATE"
mkdir -p "$STATE/tls"

# --- images ------------------------------------------------------------------
log "images"
if ! docker image inspect "$CLN_IMAGE" >/dev/null 2>&1; then
    echo "building $CLN_IMAGE (clones and compiles the CLN fork - takes a while)"
    docker build -t "$CLN_IMAGE" "$REPO_ROOT/infra/images/cln"
fi
docker image inspect "$ELEMENTSD_IMAGE" >/dev/null 2>&1 ||
    docker build -t "$ELEMENTSD_IMAGE" "$REPO_ROOT/infra/images/elementsd"
docker build -q -t ember/server:e2e -f "$REPO_ROOT/infra/images/server/Dockerfile" "$REPO_ROOT" >/dev/null
# A content-derived tag: the kubelet caches images by tag, so reusing
# ":e2e" across rebuilds could silently run a stale server.
SERVER_IMAGE="ember/server:e2e-$(docker image inspect ember/server:e2e --format '{{.Id}}' | cut -d: -f2 | cut -c1-12)"
docker tag ember/server:e2e "$SERVER_IMAGE"
echo "server: $SERVER_IMAGE  cln: $CLN_IMAGE"

# --- namespace, secrets, backing services -----------------------------------
log "namespace $NS"
kubectl create namespace "$NS" >/dev/null
kubectl label namespace "$NS" ember.dev/e2e=true >/dev/null
render "$MANIFESTS/ember/rbac.yaml" | kubectl apply -f - >/dev/null
kubectl create secret generic elementsd-credentials -n "$NS" \
    --from-literal=rpcuser="$RPC_USER" --from-literal=rpcpassword="$RPC_PASS" >/dev/null
kubectl create secret generic bitcoind-credentials -n "$NS" \
    --from-literal=rpcconnect="elementsd.$NS.svc.cluster.local" --from-literal=rpcport=7041 \
    --from-literal=rpcuser="$RPC_USER" --from-literal=rpcpassword="$RPC_PASS" >/dev/null
kubectl create secret generic ember-database -n "$NS" \
    --from-literal=url="postgres://ember:embertest@postgres.$NS.svc.cluster.local:5432/ember" >/dev/null

log "postgres + elementsd"
kubectl apply -n "$NS" -f "$E2E_DIR/infra/postgres.yaml" >/dev/null
render "$MANIFESTS/elementsd/deployment.yaml" | kubectl apply -f - >/dev/null
kubectl rollout status -n "$NS" deployment/postgres --timeout=180s
kubectl rollout status -n "$NS" statefulset/elementsd --timeout=300s
until elements getblockchaininfo >/dev/null 2>&1; do sleep 2; done
CHAIN="$(elements getblockchaininfo | json 'd["chain"]')"
[ "$CHAIN" = liquid-regtest ] || { echo "elementsd came up on chain '$CHAIN', not liquid-regtest" >&2; exit 1; }

# --- chain: faucet wallet + test asset ---------------------------------------
# liquid-regtest has no mining subsidy - the only coins are -initialfreecoins,
# minted at genesis into an anyone-can-spend output (same as dev/fund-swap.sh).
# "faucet" funds the chain and cln-swap's asset channels
# (ASSETCHAN_ELEMENTS_WALLET=faucet). Every user node gets its own wallet,
# cln-<node-id>, as its on-chain asset wallet (entrypoint.sh creates it), so
# wallet RPCs here always name -rpcwallet=faucet explicitly.
log "faucet wallet"
elements createwallet faucet >/dev/null
read -r G_TXID G_VOUT G_VALUE G_ASSET <<<"$(elements getblock "$(elements getblockhash 0)" 2 | python3 -c '
import json, sys
for tx in json.load(sys.stdin)["tx"]:
    for v in tx["vout"]:
        if v["scriptPubKey"].get("type") == "true":
            print(tx["txid"], v["n"], v["value"], v["asset"]); sys.exit(0)
sys.exit("no anyone-can-spend genesis output")')"
unconf() { faucet getaddressinfo "$(faucet getnewaddress)" | json 'd["unconfidential"]'; }
FAUCET_ADDR="$(unconf)"
CLAIM="$(python3 -c "print(f'{$G_VALUE - 0.00001:.8f}')")"
RAW="$(elements createrawtransaction "[{\"txid\":\"$G_TXID\",\"vout\":$G_VOUT}]" \
    "[{\"$FAUCET_ADDR\":$CLAIM,\"asset\":\"$G_ASSET\"},{\"fee\":0.00001,\"asset\":\"$G_ASSET\"}]")"
elements sendrawtransaction "$RAW" >/dev/null
elements generatetoaddress 1 "$FAUCET_ADDR" >/dev/null

log "issuing test asset"
# Unblinded (false): asset channels' funding transactions are explicit.
ASSET="$(faucet issueasset 1000 0 false | json 'd["asset"]')"
elements generatetoaddress 1 "$(unconf)" >/dev/null
echo "asset: $ASSET"

# --- ember-server --------------------------------------------------------------
log "ember-server"
render "$MANIFESTS/ember/deployment.yaml" | kubectl apply -f - >/dev/null
kubectl set image -n "$NS" deployment/ember-server ember-server="$SERVER_IMAGE" >/dev/null
kubectl set env -n "$NS" deployment/ember-server \
    CLN_IMAGE="$CLN_IMAGE" \
    IDLE_REAP_INTERVAL_SECS=5 \
    "SUPPORTED_ASSETS=lbtc:L-BTC:Liquid Bitcoin,$ASSET:TKNB:Test Asset B" >/dev/null

# --- cln-swap (the swap provider) ----------------------------------------------
log "cln-swap"
render "$MANIFESTS/cln-swap/deployment.yaml" |
    sed -E -e "s#image: ember/cln:[A-Za-z0-9._-]+#image: $CLN_IMAGE#" \
        -e "s/[0-9a-f]{64}/$ASSET/" |
    kubectl apply -f - >/dev/null

kubectl rollout status -n "$NS" deployment/ember-server --timeout=300s
kubectl rollout status -n "$NS" statefulset/cln-swap --timeout=300s

# --- port-forwards ---------------------------------------------------------------
log "port-forwards (localhost:$GRPC_PORT -> ember-server, localhost:$PG_PORT -> postgres)"
nohup kubectl port-forward -n "$NS" svc/ember-server "$GRPC_PORT:50051" >"$STATE/pf-grpc.log" 2>&1 &
echo $! >"$STATE/pf-grpc.pid"
nohup kubectl port-forward -n "$NS" svc/postgres "$PG_PORT:5432" >"$STATE/pf-pg.log" 2>&1 &
echo $! >"$STATE/pf-pg.pid"
for port in "$GRPC_PORT" "$PG_PORT"; do
    for _ in $(seq 1 30); do nc -z localhost "$port" 2>/dev/null && break; sleep 1; done
    nc -z localhost "$port" || { echo "port-forward to $port never came up" >&2; exit 1; }
done
DATABASE_URL="postgres://ember:embertest@localhost:$PG_PORT/ember"

# --- operator configuration (what ember-cli is for) ------------------------------
log "configuring swap service + price pair"
(cd "$REPO_ROOT" && cargo build -q --package cli)
EMBER_CLI="$REPO_ROOT/target/debug/ember-cli"
"$EMBER_CLI" gen-app-cert --database-url "$DATABASE_URL" \
    --out-cert "$STATE/tls/app-cert.pem" --out-key "$STATE/tls/app-key.pem" >/dev/null
kubectl exec -n "$NS" deploy/postgres -- psql -U ember -d ember -t -A -c "select ca_cert_pem from ca" \
    >"$STATE/tls/ca.pem"
SWAP_ID="$(kubectl exec -n "$NS" cln-swap-0 -- lightning-cli --network=liquid-regtest getinfo | json 'd["id"]')"
"$EMBER_CLI" set-swap-service --database-url "$DATABASE_URL" \
    --node-id "$SWAP_ID" --addr "cln-swap.$NS.svc.cluster.local:19735"
"$EMBER_CLI" set-price-pair --database-url "$DATABASE_URL" \
    --from-asset lbtc --to-asset "$ASSET" --rate-ppm 1000000
# cln-swap's certificates from ember's CA, including the client cert its
# wakeup-plugin calls ember-server's Wake service with; restart it so the
# init container installs them and the plugin loads them.
"$EMBER_CLI" gen-swap-certs --database-url "$DATABASE_URL" --namespace "$NS" |
    kubectl apply -f - >/dev/null
kubectl rollout restart -n "$NS" statefulset/cln-swap >/dev/null
kubectl rollout status -n "$NS" statefulset/cln-swap --timeout=300s

cat >"$STATE/env" <<EOF
EMBER_E2E_NAMESPACE=$NS
EMBER_E2E_ADDR=https://localhost:$GRPC_PORT
EMBER_E2E_TLS_DIR=$STATE/tls
EMBER_E2E_DATABASE_URL=$DATABASE_URL
EMBER_E2E_EMBER_CLI=$EMBER_CLI
EMBER_E2E_ASSET=$ASSET
EMBER_E2E_SWAP_NODE_ID=$SWAP_ID
EOF
log "ready - state in $STATE/env"
