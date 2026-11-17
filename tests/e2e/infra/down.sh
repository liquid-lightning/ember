#!/usr/bin/env bash
# Tears down everything up.sh created: the port-forwards and the e2e
# namespace (and with it every node pod/PVC ember provisioned in it).
# Refuses to delete a namespace up.sh didn't create (no ember.dev/e2e label).
set -euo pipefail

E2E_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STATE="$E2E_DIR/.state"
NS="${EMBER_E2E_NAMESPACE:-ember-e2e}"

for pf in "$STATE"/pf-*.pid; do
    [ -f "$pf" ] && kill "$(cat "$pf")" 2>/dev/null || true
done

if kubectl get namespace "$NS" >/dev/null 2>&1; then
    if [ "$(kubectl get namespace "$NS" -o jsonpath='{.metadata.labels.ember\.dev/e2e}')" != "true" ]; then
        echo "namespace $NS isn't an e2e namespace - not deleting it" >&2
        exit 1
    fi
    echo "--- deleting namespace $NS ---"
    kubectl delete namespace "$NS" --wait=true --timeout=300s
fi
rm -rf "$STATE"
