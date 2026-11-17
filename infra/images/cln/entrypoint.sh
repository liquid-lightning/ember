#!/usr/bin/env bash
set -euo pipefail

: "${BITCOIN_RPCCONNECT:?BITCOIN_RPCCONNECT is required}"
: "${BITCOIN_RPCPORT:?BITCOIN_RPCPORT is required}"
: "${BITCOIN_RPCUSER:?BITCOIN_RPCUSER is required}"
: "${BITCOIN_RPCPASSWORD:?BITCOIN_RPCPASSWORD is required}"
: "${CLN_GRPC_PORT:=9736}"
: "${CLN_P2P_PORT:=9735}"
: "${ASSETSWAP_MODE:=client}"
: "${ASSETSWAP_PROVIDER:=}"
: "${PRICETIERS_EMBER_URL:=}"
: "${PRICETIERS_PAIRS:=}"
: "${ASSETCHAN_ASSETS:=}"
: "${ASSETCHAN_ELEMENTS_WALLET:=}"

PLUGIN_DIR=/usr/local/libexec/c-lightning/plugins

# Written to a 0600 tmpfile instead of passed as CLI args so the
# bitcoind RPC password doesn't show up in `docker inspect`/`ps`.
conf_file="$(mktemp)"
# bind-addr pinned explicitly: lightningd's own default p2p port depends on
# the network (20735 on liquid-regtest, not 9735), which silently broke the
# p2p Service ports and the swap-service address (host:9735) everywhere.
cat > "${conf_file}" <<EOF
bind-addr=0.0.0.0:${CLN_P2P_PORT}
grpc-host=0.0.0.0
grpc-port=${CLN_GRPC_PORT}
bitcoin-rpcconnect=${BITCOIN_RPCCONNECT}
bitcoin-rpcport=${BITCOIN_RPCPORT}
bitcoin-rpcuser=${BITCOIN_RPCUSER}
bitcoin-rpcpassword=${BITCOIN_RPCPASSWORD}
EOF

# Loaded unconditionally on every node, payer or provider: assetswap-plugin's
# htlc_accepted hook (plugins/assetswap-plugin/src/htlc.rs) is what makes
# provider-side swap settlement work at all, not something only the
# designated "provider" node runs - any node holding the right channels
# could settle one. pricetiers-plugin goes with it unconditionally too,
# since both the payer side (a local, estimate-only lookup - see pay.rs's
# own doc comment on quoteassetinvoice) and the provider side (the live,
# binding lookup in htlc.rs) call it, and config options registered by a
# `pricetiers-pair=` line below only resolve once this plugin has already
# been declared earlier in this same file - confirmed directly: without
# this, lightningd rejects the config outright with "unknown option".
echo "important-plugin=${PLUGIN_DIR}/assetswap-plugin" >> "${conf_file}"
echo "important-plugin=${PLUGIN_DIR}/pricetiers-plugin" >> "${conf_file}"

# "client" (default - every per-user node) or "server" (cln-swap only -
# see infra/k8s/cln-swap/deployment.yaml). Written explicitly either way,
# never left to assetswap-plugin's own default, so which role a node
# plays is always visible in its rendered config, not implicit. See
# plugins/assetswap-plugin/src/config.rs's Mode doc comment for exactly
# what each one can and can't do.
case "${ASSETSWAP_MODE}" in
    client | server) ;;
    *) echo "ASSETSWAP_MODE must be \"client\" or \"server\", got ${ASSETSWAP_MODE@Q}" >&2; exit 1 ;;
esac
echo "assetswap-mode=${ASSETSWAP_MODE}" >> "${conf_file}"

# A per-user (payer) node: trust this provider for cross-asset swaps.
# Unset on cln-swap - it's the provider, not a payer, and never needs to
# route a swap through another node itself.
if [ -n "${ASSETSWAP_PROVIDER}" ]; then
    echo "assetswap-provider=${ASSETSWAP_PROVIDER}" >> "${conf_file}"
fi

# Every node: where pricetiers-plugin polls price pairs from - ember-server's
# internal endpoint (ember is the source of truth; `ember-cli
# set-price-pair`). Same table on payer and provider, so a payer's own
# local estimate matches what the provider accepts live in htlc_accepted.
if [ -n "${PRICETIERS_EMBER_URL}" ]; then
    echo "pricetiers-ember-url=${PRICETIERS_EMBER_URL}" >> "${conf_file}"
fi

# Static fallback, only used when PRICETIERS_EMBER_URL is unset (the plugin
# ignores it otherwise). Comma-separated from_asset:to_asset:rate_ppm:
# fee_base_msat entries (pricetiers-plugin's own --pricetiers-pair= format).
if [ -n "${PRICETIERS_PAIRS}" ]; then
    old_ifs="${IFS}"
    IFS=','
    for pair in ${PRICETIERS_PAIRS}; do
        echo "pricetiers-pair=${pair}" >> "${conf_file}"
    done
    IFS="${old_ifs}"
fi

# Every node, not just cln-swap: assetchan.py opens/holds asset channels,
# but it's also what lets a payee create an asset invoice
# (`assetchan-invoice`) and what lets a payer's assetswap-plugin keep a
# leg-1 route out of other assets' channels (`assetchan-listchannels`) -
# without it a swap payment can be routed into a foreign-asset channel and
# refused. It disables itself entirely when no assetchan-asset is set.
# assetchan.py reuses this conf's bitcoin-rpc* creds for elementsd;
# assetchan-elements-wallet is only needed on a node that funds asset
# channels itself (it names the elementsd wallet holding the asset).
if [ -n "${ASSETCHAN_ASSETS}" ]; then
    {
        echo "important-plugin=${PLUGIN_DIR}/assetchan.py"
        old_ifs="${IFS}"
        IFS=','
        for asset in ${ASSETCHAN_ASSETS}; do
            echo "assetchan-asset=${asset}"
        done
        IFS="${old_ifs}"
        [ -n "${ASSETCHAN_ELEMENTS_WALLET}" ] && \
            echo "assetchan-elements-wallet=${ASSETCHAN_ELEMENTS_WALLET}"
    } >> "${conf_file}"
fi

exec /entrypoint.sh --conf="${conf_file}" "$@"
