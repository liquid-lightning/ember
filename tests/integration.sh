#!/usr/bin/env bash
# End-to-end integration test: register a node, wait for it to become
# Running in whatever cluster your current kubectl context points at,
# call Getinfo through the proxy, delete it, and confirm cleanup.
#
# Point this at a throwaway cluster, not a shared one - it creates and
# deletes a real namespace (and refuses if it exists, or if the cluster isn't
# a local one). The cluster must already be able to pull
# $EMBER_IMAGE (build it from infra/images/cln and push it somewhere
# reachable first; see README.md's note on local-registry access for
# kind-based clusters).
#
# Spins up disposable Postgres/elementsd containers on the host via
# plain `docker run` and tears them down on exit - it does not touch
# any other container or Docker Desktop setting.
#
# Drives ember-server through ember-cli rather than grpcurl, so this
# also doubles as a smoke test of the CLI. ember-cli prints responses
# via Rust's `{:#?}` Debug, not JSON, so node_id/phase are scraped out
# of that text (prost renders enum fields like `phase` by variant name,
# e.g. `phase: Running,` - see crates/proto's generated Debug impl).
set -euo pipefail

EMBER_NAMESPACE="${EMBER_NAMESPACE:-ember-nodes}"
EMBER_IMAGE="${EMBER_IMAGE:-ember/cln:master-e3d2377}"
EMBER_TEST_USER="${EMBER_TEST_USER:-integration-test-user}"
WAIT_FOR_RUNNING_SECONDS="${WAIT_FOR_RUNNING_SECONDS:-180}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

PG_CONTAINER="ember-it-postgres"
ELEMENTSD_CONTAINER="ember-it-elementsd"
SERVER_PID=""

# --- safety ------------------------------------------------------------------
# cleanup deletes the whole namespace, whatever is in it: by default the one a
# real deployment keeps its users' nodes in. So only on a local cluster, unless
# told otherwise (as tests/e2e/infra/up.sh), and never one that already exists.
CTX="$(kubectl config current-context)"
case "$CTX" in
    docker-desktop | rancher-desktop | minikube | orbstack | kind-* | k3d-*) ;;
    *)
        if [ "${EMBER_IT_ALLOW_CONTEXT:-}" != "$CTX" ]; then
            echo "refusing to run against kube context '$CTX' (not a known local cluster)." >&2
            echo "set EMBER_IT_ALLOW_CONTEXT=$CTX to override." >&2
            exit 1
        fi
        ;;
esac
NAMESPACES="$(kubectl get namespaces -o name)"
if grep -qx "namespace/$EMBER_NAMESPACE" <<<"$NAMESPACES"; then
    echo "namespace $EMBER_NAMESPACE already exists, and this deletes it: refusing to run." >&2
    echo "delete it first, or set EMBER_NAMESPACE to one that doesn't exist." >&2
    exit 1
fi

cleanup() {
    echo "--- cleaning up ---"
    [ -n "$SERVER_PID" ] && kill "$SERVER_PID" 2>/dev/null || true
    docker rm -f "$PG_CONTAINER" "$ELEMENTSD_CONTAINER" >/dev/null 2>&1 || true
    kubectl delete namespace "$EMBER_NAMESPACE" --wait=false >/dev/null 2>&1 || true
}
trap cleanup EXIT

echo "--- building disposable elementsd image ---"
docker build -q -t ember/elementsd:it infra/images/elementsd >/dev/null

echo "--- starting disposable Postgres and elementsd ---"
docker rm -f "$PG_CONTAINER" "$ELEMENTSD_CONTAINER" >/dev/null 2>&1 || true
docker run -d --name "$PG_CONTAINER" -P \
    -e POSTGRES_USER=ember -e POSTGRES_PASSWORD=embertest -e POSTGRES_DB=ember \
    postgres:17 >/dev/null
docker run -d --name "$ELEMENTSD_CONTAINER" -P \
    ember/elementsd:it -chain=liquid-regtest -server=1 -rpcbind=0.0.0.0 -rpcallowip=0.0.0.0/0 \
    -rpcuser=ember -rpcpassword=embertest -rpcport=7041 -printtoconsole=1 >/dev/null

PG_PORT="$(docker port "$PG_CONTAINER" 5432/tcp | cut -d: -f2)"
ELEMENTSD_RPC_PORT="$(docker port "$ELEMENTSD_CONTAINER" 7041/tcp | cut -d: -f2)"

until docker exec "$PG_CONTAINER" pg_isready -U ember >/dev/null 2>&1; do sleep 1; done

echo "--- setting up $EMBER_NAMESPACE namespace ---"
kubectl create namespace "$EMBER_NAMESPACE" >/dev/null 2>&1 || true
kubectl delete secret bitcoind-credentials -n "$EMBER_NAMESPACE" >/dev/null 2>&1 || true
kubectl create secret generic bitcoind-credentials -n "$EMBER_NAMESPACE" \
    --from-literal=rpcconnect=host.docker.internal \
    --from-literal=rpcport="$ELEMENTSD_RPC_PORT" \
    --from-literal=rpcuser=ember \
    --from-literal=rpcpassword=embertest >/dev/null

echo "--- building ember-server and ember-cli ---"
cargo build --package server --bin ember-server
cargo build --package cli --bin ember-cli
EMBER_CLI=./target/debug/ember-cli

echo "--- starting ember-server ---"
DATABASE_URL="postgres://ember:embertest@localhost:${PG_PORT}/ember" \
K8S_NAMESPACE="$EMBER_NAMESPACE" \
CLN_IMAGE="$EMBER_IMAGE" \
LIGHTNING_NETWORK=liquid-regtest \
NODE_STORAGE_SIZE=256Mi \
RUST_LOG=info \
./target/debug/ember-server > /tmp/ember-integration-server.log 2>&1 &
SERVER_PID=$!

until "$EMBER_CLI" --user-id "$EMBER_TEST_USER" list-nodes >/dev/null 2>&1; do sleep 1; done

echo "--- register ---"
REGISTER_RESPONSE="$("$EMBER_CLI" --user-id "$EMBER_TEST_USER" register)"
echo "$REGISTER_RESPONSE"
NODE_ID="$(echo "$REGISTER_RESPONSE" | grep -oE 'node_id: "[^"]*"' | head -1 | cut -d'"' -f2)"

echo "--- waiting for node $NODE_ID to become Running ---"
deadline=$(( $(date +%s) + WAIT_FOR_RUNNING_SECONDS ))
phase=""
while [ "$(date +%s)" -lt "$deadline" ]; do
    phase="$("$EMBER_CLI" node-info "$NODE_ID" | grep -oE 'phase: [A-Za-z]+' | awk '{print $2}')"
    [ "$phase" = "Running" ] && break
    sleep 3
done

if [ "$phase" != "Running" ]; then
    echo "node never reached Running (last phase: $phase) - is $EMBER_IMAGE pullable by this cluster?" >&2
    exit 1
fi

echo "--- Getinfo through the proxy ---"
"$EMBER_CLI" --user-id "$EMBER_TEST_USER" cln-getinfo

echo "--- delete-node ---"
"$EMBER_CLI" delete-node "$NODE_ID"

echo "--- confirming k8s cleanup ---"
remaining="$(kubectl get statefulset,service,secret -n "$EMBER_NAMESPACE" -l "ember.dev/node-id=${NODE_ID}" --no-headers 2>/dev/null | wc -l)"
if [ "$remaining" -ne 0 ]; then
    echo "expected no resources left for node $NODE_ID, found $remaining" >&2
    exit 1
fi

echo "--- PASS ---"
