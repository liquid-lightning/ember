#!/usr/bin/env bash
set -euo pipefail

: "${BITCOIN_RPCCONNECT:?BITCOIN_RPCCONNECT is required}"
: "${BITCOIN_RPCPORT:?BITCOIN_RPCPORT is required}"
: "${BITCOIN_RPCUSER:?BITCOIN_RPCUSER is required}"
: "${BITCOIN_RPCPASSWORD:?BITCOIN_RPCPASSWORD is required}"
: "${CLN_GRPC_PORT:=9736}"
: "${ASSETSWAP_MODE:=client}"
: "${ASSETSWAP_PROVIDER:=}"
: "${PRICETIERS_PAIRS:=}"
: "${ASSETCHAN_ASSETS:=}"
: "${ASSETCHAN_ELEMENTS_WALLET:=}"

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

# cln-swap only: the live, authoritative pricing pricetiers-plugin answers
# with during htlc_accepted. Comma-separated
# from_asset:to_asset:rate_ppm:fee_base_msat entries (pricetiers-plugin's
# own --pricetiers-pair= format; see plugins/pricetiers-plugin/src/main.rs).
if [ -n "${PRICETIERS_PAIRS}" ]; then
    old_ifs="${IFS}"
    IFS=','
    for pair in ${PRICETIERS_PAIRS}; do
        echo "pricetiers-pair=${pair}" >> "${conf_file}"
    done
    IFS="${old_ifs}"
fi

# cln-swap only: the plugin that actually opens/holds/issues asset
# channels. Everyone else degrades gracefully without it (assetswap-plugin
# only needs it to pay *in* an issued asset directly, which a plain payer
# never does - see this image's Dockerfile). assetchan.py reuses this same
# conf's bitcoin-rpc* creds for elementsd by default (assetchan.py's own
# elements() falls back to them) - assetchan-elements-wallet is only
# needed if the asset lives in a non-default elementsd wallet.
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
