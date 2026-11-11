#!/usr/bin/env bash
# End-to-end integration test: register a node, wait for it to become
# Running in whatever cluster your current kubectl context points at,
# call Getinfo through the proxy, delete it, and confirm cleanup.
#
# Point this at a throwaway cluster, not a shared one - it creates and
# deletes a real namespace. The cluster must already be able to pull
# $EMBER_IMAGE (build it from infra/images/cln and push it somewhere
# reachable first; see README.md's note on local-registry access for
# kind-based clusters).
#
# Spins up disposable Postgres/bitcoind containers on the host via
# plain `docker run` and tears them down on exit - it does not touch
# any other container or Docker Desktop setting.
set -euo pipefail

EMBER_NAMESPACE="${EMBER_NAMESPACE:-ember-nodes}"
EMBER_IMAGE="${EMBER_IMAGE:-ember/cln:v26.06.10}"
EMBER_TEST_USER="${EMBER_TEST_USER:-integration-test-user}"
WAIT_FOR_RUNNING_SECONDS="${WAIT_FOR_RUNNING_SECONDS:-180}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

PG_CONTAINER="ember-it-postgres"
BITCOIND_CONTAINER="ember-it-bitcoind"
SERVER_PID=""

cleanup() {
    echo "--- cleaning up ---"
    [ -n "$SERVER_PID" ] && kill "$SERVER_PID" 2>/dev/null || true
    docker rm -f "$PG_CONTAINER" "$BITCOIND_CONTAINER" >/dev/null 2>&1 || true
    kubectl delete namespace "$EMBER_NAMESPACE" --wait=false >/dev/null 2>&1 || true
}
trap cleanup EXIT

echo "--- starting disposable Postgres and bitcoind ---"
docker rm -f "$PG_CONTAINER" "$BITCOIND_CONTAINER" >/dev/null 2>&1 || true
docker run -d --name "$PG_CONTAINER" -P \
    -e POSTGRES_USER=ember -e POSTGRES_PASSWORD=embertest -e POSTGRES_DB=ember \
    postgres:17 >/dev/null
docker run -d --name "$BITCOIND_CONTAINER" -P \
    bitcoin/bitcoin:28.1 -regtest=1 -server=1 -rpcbind=0.0.0.0 -rpcallowip=0.0.0.0/0 \
    -rpcuser=ember -rpcpassword=embertest -printtoconsole=1 >/dev/null

PG_PORT="$(docker port "$PG_CONTAINER" 5432/tcp | cut -d: -f2)"
BITCOIND_RPC_PORT="$(docker port "$BITCOIND_CONTAINER" 18443/tcp | cut -d: -f2)"

until docker exec "$PG_CONTAINER" pg_isready -U ember >/dev/null 2>&1; do sleep 1; done

echo "--- setting up $EMBER_NAMESPACE namespace ---"
kubectl create namespace "$EMBER_NAMESPACE" >/dev/null 2>&1 || true
kubectl delete secret bitcoind-credentials -n "$EMBER_NAMESPACE" >/dev/null 2>&1 || true
kubectl create secret generic bitcoind-credentials -n "$EMBER_NAMESPACE" \
    --from-literal=rpcconnect=host.docker.internal \
    --from-literal=rpcport="$BITCOIND_RPC_PORT" \
    --from-literal=rpcuser=ember \
    --from-literal=rpcpassword=embertest >/dev/null

echo "--- starting ember-server ---"
DATABASE_URL="postgres://ember:embertest@localhost:${PG_PORT}/ember" \
K8S_NAMESPACE="$EMBER_NAMESPACE" \
CLN_IMAGE="$EMBER_IMAGE" \
LIGHTNING_NETWORK=regtest \
NODE_STORAGE_SIZE=256Mi \
RUST_LOG=info \
cargo run --package server --bin ember-server > /tmp/ember-integration-server.log 2>&1 &
SERVER_PID=$!

until grpcurl -plaintext -connect-timeout 1 localhost:50051 list >/dev/null 2>&1; do sleep 1; done

echo "--- RegisterNode ---"
REGISTER_RESPONSE="$(grpcurl -plaintext -H "x-user-id: ${EMBER_TEST_USER}" \
    -proto proto/ember/orchestrator.proto -import-path proto/ember \
    localhost:50051 ember.orchestrator.v1.Orchestrator/RegisterNode)"
echo "$REGISTER_RESPONSE"
NODE_ID="$(echo "$REGISTER_RESPONSE" | python3 -c 'import sys,json; print(json.load(sys.stdin)["nodeId"])')"

echo "--- waiting for node $NODE_ID to become Running ---"
deadline=$(( $(date +%s) + WAIT_FOR_RUNNING_SECONDS ))
phase=""
while [ "$(date +%s)" -lt "$deadline" ]; do
    phase="$(grpcurl -plaintext \
        -proto proto/ember/orchestrator.proto -import-path proto/ember \
        -d "{\"node_id\": \"${NODE_ID}\"}" \
        localhost:50051 ember.orchestrator.v1.Orchestrator/GetNodeStatus \
        | python3 -c 'import sys,json; print(json.load(sys.stdin)["node"]["phase"])')"
    [ "$phase" = "NODE_PHASE_RUNNING" ] && break
    sleep 3
done

if [ "$phase" != "NODE_PHASE_RUNNING" ]; then
    echo "node never reached Running (last phase: $phase) - is $EMBER_IMAGE pullable by this cluster?" >&2
    exit 1
fi

echo "--- Getinfo through the proxy ---"
grpcurl -plaintext -H "x-user-id: ${EMBER_TEST_USER}" \
    -proto proto/cln/node.proto -import-path proto/cln \
    localhost:50051 cln.Node/Getinfo

echo "--- DeleteNode ---"
grpcurl -plaintext \
    -proto proto/ember/orchestrator.proto -import-path proto/ember \
    -d "{\"node_id\": \"${NODE_ID}\"}" \
    localhost:50051 ember.orchestrator.v1.Orchestrator/DeleteNode

echo "--- confirming k8s cleanup ---"
remaining="$(kubectl get statefulset,service,secret -n "$EMBER_NAMESPACE" -l "ember.dev/node-id=${NODE_ID}" --no-headers 2>/dev/null | wc -l)"
if [ "$remaining" -ne 0 ]; then
    echo "expected no resources left for node $NODE_ID, found $remaining" >&2
    exit 1
fi

echo "--- PASS ---"
