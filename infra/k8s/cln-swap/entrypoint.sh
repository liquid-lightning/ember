#!/usr/bin/env bash
set -euo pipefail

: "${BITCOIN_RPCCONNECT:?BITCOIN_RPCCONNECT is required}"
: "${BITCOIN_RPCPORT:?BITCOIN_RPCPORT is required}"
: "${BITCOIN_RPCUSER:?BITCOIN_RPCUSER is required}"
: "${BITCOIN_RPCPASSWORD:?BITCOIN_RPCPASSWORD is required}"
: "${CLN_GRPC_PORT:=9736}"

PLUGIN_DIR=/usr/local/libexec/c-lightning/plugins

# Written to a 0600 tmpfile instead of passed as CLI args so the
# bitcoind RPC password doesn't show up in `docker inspect`/`ps`.
conf_file="$(mktemp)"
cat > "${conf_file}" <<EOF
grpc-host=0.0.0.0
grpc-port=${CLN_GRPC_PORT}
bitcoin-rpcconnect=${BITCOIN_RPCCONNECT}
bitcoin-rpcport=${BITCOIN_RPCPORT}
bitcoin-rpcuser=${BITCOIN_RPCUSER}
bitcoin-rpcpassword=${BITCOIN_RPCPASSWORD}
important-plugin=${PLUGIN_DIR}/assetswap-plugin
important-plugin=${PLUGIN_DIR}/pricetiers-plugin
EOF

exec /entrypoint.sh --conf="${conf_file}" "$@"
