#!/usr/bin/env bash
# Funds the local swap-service CLN node (dev/docker-compose.yml's cln-swap
# service) with on-chain L-BTC on this disposable liquid-regtest chain, so
# it has something to open asset channels with for testing
# infra/k8s/cln-swap's assetswap/pricetiers plugins.
#
# liquid-regtest, like real Liquid, has zero block-mining subsidy (verified
# directly: generatetoaddress mines blocks fine, but every coinbase output
# is worth 0 - mining alone never funds anyone here). The chain's entire
# supply instead comes from elementsd's own -initialfreecoins (see this
# directory's docker-compose.yml), minted at genesis into a single bare
# "anyone can spend" (OP_TRUE) output - nobody's private key, spendable by
# constructing a raw transaction against it directly. This script claims
# that output once into a throwaway "faucet" wallet inside the elementsd
# container (idempotent - skips the claim if the wallet's already funded),
# then sends from it like any normal wallet from then on.
#
# elementsd has no persistent volume in docker-compose.yml (disposable
# chain, by design) - recreating that container (not just restarting it)
# resets all of this, including the faucet wallet, back to zero. If you do
# that, the `cln`/`cln-swap` containers' own volumes will still point at the
# old (now-gone) chain and need `docker compose down -v` to match.
#
# Usage: dev/fund-swap.sh [amount-in-L-BTC]  (default: 10)
set -euo pipefail

AMOUNT="${1:-10}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
COMPOSE=(docker compose -f "${SCRIPT_DIR}/docker-compose.yml")
RPCARGS=(-rpcuser=ember -rpcpassword=embertest -rpcport=7041)

elements() { "${COMPOSE[@]}" exec -T elementsd elements-cli "${RPCARGS[@]}" "$@"; }
faucet() { "${COMPOSE[@]}" exec -T elementsd elements-cli "${RPCARGS[@]}" -rpcwallet=faucet "$@"; }
cln_swap() { "${COMPOSE[@]}" exec -T cln-swap lightning-cli --network=liquid-regtest "$@"; }

echo "--- ensuring faucet wallet exists ---"
faucet getwalletinfo >/dev/null 2>&1 || elements createwallet faucet >/dev/null

BALANCE="$(faucet getbalance | python3 -c 'import json,sys; print(json.load(sys.stdin)["bitcoin"])')"

if python3 -c "import sys; sys.exit(0 if float('${BALANCE}') > 0 else 1)"; then
    echo "--- faucet already funded (${BALANCE}) ---"
else
    echo "--- claiming genesis free-coins output into the faucet wallet ---"
    GENESIS_HASH="$(elements getblockhash 0)"
    GENESIS_OUTPUT="$(elements getblock "${GENESIS_HASH}" 2 | python3 -c '
import json, sys
block = json.load(sys.stdin)
for tx in block["tx"]:
    for vout in tx["vout"]:
        if vout["scriptPubKey"].get("type") == "true":
            print(tx["txid"], vout["n"], vout["value"], vout["asset"])
            sys.exit(0)
sys.exit("no anyone-can-spend genesis output found - did -initialfreecoins change?")
')"
    read -r G_TXID G_VOUT G_VALUE G_ASSET <<<"${GENESIS_OUTPUT}"

    # getnewaddress returns a confidential address; createrawtransaction
    # can't pay a confidential output without blinding the tx, which this
    # one-off bootstrap doesn't need - grab the plain/unconfidential form.
    FAUCET_CONF_ADDR="$(faucet getnewaddress)"
    FAUCET_ADDR="$(faucet getaddressinfo "${FAUCET_CONF_ADDR}" | python3 -c 'import json,sys; print(json.load(sys.stdin)["unconfidential"])')"

    FEE=0.00001000
    CLAIM_AMOUNT="$(python3 -c "print(f'{${G_VALUE} - ${FEE}:.8f}')")"

    RAW="$(elements createrawtransaction \
        "[{\"txid\":\"${G_TXID}\",\"vout\":${G_VOUT}}]" \
        "[{\"${FAUCET_ADDR}\":${CLAIM_AMOUNT},\"asset\":\"${G_ASSET}\"},{\"fee\":${FEE},\"asset\":\"${G_ASSET}\"}]")"
    elements sendrawtransaction "${RAW}" >/dev/null
    elements generatetoaddress 1 "${FAUCET_ADDR}" >/dev/null
fi

echo "--- sending ${AMOUNT} L-BTC to cln-swap ---"
DEST="$(cln_swap newaddr | python3 -c 'import json,sys; print(json.load(sys.stdin)["bech32"])')"
faucet sendtoaddress "${DEST}" "${AMOUNT}" >/dev/null
# Mined to the faucet's own address, not DEST - this chain's subsidy is 0
# (see the header comment above), but mining straight to DEST still adds a
# stray dust-sized immature coinbase entry to cln-swap's own listfunds for
# no reason.
FAUCET_MINE_ADDR="$(faucet getaddressinfo "$(faucet getnewaddress)" | python3 -c 'import json,sys; print(json.load(sys.stdin)["unconfidential"])')"
elements generatetoaddress 1 "${FAUCET_MINE_ADDR}" >/dev/null

echo "--- cln-swap on-chain funds ---"
cln_swap listfunds
