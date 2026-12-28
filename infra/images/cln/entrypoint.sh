#!/usr/bin/env bash
set -euo pipefail

: "${BITCOIN_RPCCONNECT:?BITCOIN_RPCCONNECT is required}"
: "${BITCOIN_RPCPORT:?BITCOIN_RPCPORT is required}"
: "${BITCOIN_RPCUSER:?BITCOIN_RPCUSER is required}"
: "${BITCOIN_RPCPASSWORD:?BITCOIN_RPCPASSWORD is required}"
: "${CLN_GRPC_PORT:=19736}"
: "${CLN_P2P_PORT:=19735}"
: "${ASSETSWAP_GRPC_PORT=19737}"
: "${ASSETSWAP_MODE:=client}"
: "${ASSETSWAP_PROVIDER:=}"
: "${PRICETIERS_EMBER_URL:=}"
: "${PRICETIERS_PAIRS:=}"
: "${ASSETCHAN_ASSETS:=}"
: "${ASSETCHAN_ELEMENTS_WALLET:=}"
: "${ASSETCHAN_MIGRATE_WALLET:=0}"
: "${CLN_ALIAS:=}"
: "${CLN_DUAL_FUND:=1}"
: "${CLN_WATCHTIME_BLOCKS:=2016}"
: "${DUAL_FUND_MATCH_PERCENT:=0}"
: "${DUAL_FUND_MAX_SAT:=}"
: "${DUAL_FUND_MAX_ASSET_UNITS:=}"
: "${CLN_ANNOUNCE_ADDR:=}"

PLUGIN_DIR=/usr/local/libexec/c-lightning/plugins

# elementsd JSON-RPC with this node's bitcoin-rpc* creds; the password goes
# over stdin so it never shows up in `ps`.
elements_rpc() {
    printf '%s\n' "${BITCOIN_RPCPASSWORD}" | elements-cli -stdinrpcpass \
        -rpcconnect="${BITCOIN_RPCCONNECT}" -rpcport="${BITCOIN_RPCPORT}" \
        -rpcuser="${BITCOIN_RPCUSER}" "$@"
}

# Load elementsd wallet $1 if there is one: it is never created here. A node's
# assets are in its own CLN wallet; an elementsd wallet is only what is left
# from before (or, on cln-swap, the one ember's faucet pays from).
# load_on_startup makes elementsd reload it after its own restarts too.
load_elements_wallet() {
    local wallet="$1" i
    for i in $(seq 1 30); do
        elements_rpc listwallets >/dev/null 2>&1 && break
        echo "waiting for elementsd ($i/30)..." >&2
        sleep 2
    done
    if elements_rpc listwallets | grep -q "\"${wallet}\""; then
        return 0
    fi
    if elements_rpc -named loadwallet filename="${wallet}" load_on_startup=true >/dev/null 2>&1; then
        echo "loaded elementsd wallet ${wallet}" >&2
    else
        echo "no elementsd wallet ${wallet} to load" >&2
    fi
}

# Written to a 0600 tmpfile instead of passed as CLI args so the
# bitcoind RPC password doesn't show up in `docker inspect`/`ps`.
conf_file="$(mktemp)"
# bind-addr pinned explicitly: lightningd's own default p2p port depends on
# the network (19735 on liquid-testnet, 20735 on liquid-regtest), and a
# mismatch silently breaks the p2p Service ports and the swap-service
# address (host:19735). 19735/19736 everywhere - ember's scheduler also
# passes CLN_P2P_PORT/CLN_GRPC_PORT explicitly.
cat > "${conf_file}" <<EOF
bind-addr=0.0.0.0:${CLN_P2P_PORT}
grpc-host=0.0.0.0
grpc-port=${CLN_GRPC_PORT}
bitcoin-rpcconnect=${BITCOIN_RPCCONNECT}
bitcoin-rpcport=${BITCOIN_RPCPORT}
bitcoin-rpcuser=${BITCOIN_RPCUSER}
bitcoin-rpcpassword=${BITCOIN_RPCPASSWORD}
EOF

# lightningd upgrades its database by itself only in a release version, which
# a build of the fork's commit never is: without this, a node whose database is
# from an older image refuses to start. An older image can't open an upgraded
# database; `lightning-downgrade` (in this image) takes it back first.
echo "database-upgrade=true" >> "${conf_file}"

# How many blocks a peer that force-closes waits for its funds, i.e. how long
# this node has to answer if it broadcast an old state. lightningd's default
# (144, or 6 on testnets) assumes Bitcoin's 10-minute blocks and a node that is
# always up; Liquid's take a minute, and ember stops idle nodes, syncing them
# once or twice a day. 2016 (~33 hours) is the most a CLN peer accepts.
# Applies to channels opened from now on.
echo "watchtime-blocks=${CLN_WATCHTIME_BLOCKS}" >> "${conf_file}"

# The node's public name in gossip (what wallets/explorers show for it);
# unset = lightningd's own random adjective+noun. Max 32 bytes.
if [ -n "${CLN_ALIAS}" ]; then
    echo "alias=${CLN_ALIAS}" >> "${conf_file}"
fi

# Loaded unconditionally on every node, payer or provider: assetswap-plugin's
# htlc_accepted hook (cln-plugins' swap-plugin/src/htlc.rs) is what makes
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
# see the infra repo's cln-swap manifest). Written explicitly either way,
# never left to assetswap-plugin's own default, so which role a node
# plays is always visible in its rendered config, not implicit. See
# cln-plugins' swap-plugin/src/config.rs Mode doc comment for exactly
# what each one can and can't do.
case "${ASSETSWAP_MODE}" in
    client | server) ;;
    *) echo "ASSETSWAP_MODE must be \"client\" or \"server\", got ${ASSETSWAP_MODE@Q}" >&2; exit 1 ;;
esac
echo "assetswap-mode=${ASSETSWAP_MODE}" >> "${conf_file}"

# assetswap-plugin's own gRPC service (cln.assetswap.v1.AssetSwap), next to
# cln-grpc's on a port of its own and with the same mTLS certificates:
# ember-server's asset RPCs reach the node through it. Set to empty to turn
# it off.
if [ -n "${ASSETSWAP_GRPC_PORT}" ]; then
    echo "assetswap-grpc-host=0.0.0.0" >> "${conf_file}"
    echo "assetswap-grpc-port=${ASSETSWAP_GRPC_PORT}" >> "${conf_file}"
fi

# The swap provider only: wakeup-plugin wakes a stopped user node through
# ember-server when an HTLC arrives for it. Loaded only where WAKEUP_URL is
# set, and declared before its options: lightningd autoloads just the plugins
# it was built with, and rejects options of a plugin it hasn't loaded. Not
# important-plugin: if it stops, HTLCs are forwarded as without it.
if [ -n "${WAKEUP_URL:-}" ]; then
    echo "plugin=${PLUGIN_DIR}/wakeup-plugin" >> "${conf_file}"
    echo "wakeup-url=${WAKEUP_URL}" >> "${conf_file}"
    echo "wakeup-cert-dir=${WAKEUP_CERT_DIR:-/certs}" >> "${conf_file}"
    echo "wakeup-timeout=${WAKEUP_TIMEOUT:-60}" >> "${conf_file}"
fi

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
# assetchan.py reuses this conf's bitcoin-rpc* creds for elementsd, which
# broadcasts for it and holds no keys: assets are in CLN's own wallet, next to
# the L-BTC that pays their fees.
#
# ASSETCHAN_ELEMENTS_WALLET names the elementsd wallet that held this node's
# assets before that, if it had one. With ASSETCHAN_MIGRATE_WALLET=1 (ember's
# scheduler sets it on users' nodes, whose wallet cln-<node-id> is theirs
# alone) assetchan.py moves everything in it to CLN's wallet and unloads it
# once it isn't needed. Never set it where the wallet is shared: cln-swap's is
# the one ember's faucet pays from. `assetchan-migrate <asset> <amount>` moves
# part of that one by hand.
if [ -n "${ASSETCHAN_ASSETS}" ]; then
    if [ -n "${ASSETCHAN_ELEMENTS_WALLET}" ]; then
        load_elements_wallet "${ASSETCHAN_ELEMENTS_WALLET}"
    fi
    {
        echo "important-plugin=${PLUGIN_DIR}/assetchan.py"
        old_ifs="${IFS}"
        IFS=','
        for asset in ${ASSETCHAN_ASSETS}; do
            echo "assetchan-asset=${asset}"
        done
        IFS="${old_ifs}"
        if [ -n "${ASSETCHAN_ELEMENTS_WALLET}" ]; then
            echo "assetchan-elements-wallet=${ASSETCHAN_ELEMENTS_WALLET}"
            if [ "${ASSETCHAN_MIGRATE_WALLET}" = "1" ]; then
                echo "assetchan-migrate-wallet"
            fi
        fi
    } >> "${conf_file}"
fi

# Dual-funded channels (open_channel2), on every node: a user's node opens
# its channels to the swap service this way (fundchannel picks it whenever
# both sides offer it; assetchan-open with dual_fund), so the swap service
# can put funds in too. CLN_DUAL_FUND=0 turns it off.
if [ "${CLN_DUAL_FUND}" != "0" ]; then
    echo "experimental-dual-fund" >> "${conf_file}"
fi

# The swap service (cln-swap) only: put into a channel a user opens to it
# DUAL_FUND_MATCH_PERCENT percent of what the user puts in (100 = as much),
# so both sides can pay straight away. L-BTC channels: the funder plugin
# (match policy, no lease needed); asset channels: assetchan.py, in the
# channel's asset. Both from this node's CLN wallet.
# DUAL_FUND_MAX_SAT / DUAL_FUND_MAX_ASSET_UNITS cap one channel's share.
case "${DUAL_FUND_MATCH_PERCENT}" in
    '' | *[!0-9]*) echo "DUAL_FUND_MATCH_PERCENT must be a number, got ${DUAL_FUND_MATCH_PERCENT@Q}" >&2; exit 1 ;;
esac
if [ "${DUAL_FUND_MATCH_PERCENT}" -gt 0 ]; then
    {
        echo "funder-policy=match"
        echo "funder-policy-mod=${DUAL_FUND_MATCH_PERCENT}"
        echo "funder-fuzz-percent=0"
        echo "funder-lease-requests-only=false"
        [ -n "${DUAL_FUND_MAX_SAT}" ] && echo "funder-per-channel-max=${DUAL_FUND_MAX_SAT}sat"
        if [ -n "${ASSETCHAN_ASSETS}" ]; then
            echo "assetchan-dual-fund-match=${DUAL_FUND_MATCH_PERCENT}"
            [ -n "${DUAL_FUND_MAX_ASSET_UNITS}" ] && \
                echo "assetchan-dual-fund-max=${DUAL_FUND_MAX_ASSET_UNITS}"
        fi
        true
    } >> "${conf_file}"
fi

# Public address(es) advertised in gossip so outside peers can reach this
# node - bind-addr above is 0.0.0.0 (pod-internal), which lightningd never
# announces. Comma-separated list, e.g. "203.0.113.10:19735" or
# "dns:swap.example.com:19735,203.0.113.10:19735" (a hostname needs the
# "dns:" prefix, else lightningd won't gossip it). Unset (the default for
# every per-user node) = announce nothing. Only cln-swap sets it, and only
# when its p2p port is exposed outside the cluster.
if [ -n "${CLN_ANNOUNCE_ADDR}" ]; then
    IFS=',' read -r -a _announce <<< "${CLN_ANNOUNCE_ADDR}"
    for addr in "${_announce[@]}"; do
        echo "announce-addr=${addr}" >> "${conf_file}"
    done
fi

exec /entrypoint.sh --conf="${conf_file}" "$@"
