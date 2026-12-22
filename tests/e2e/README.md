# ember end-to-end tests

A real ember deployment on a local Kubernetes cluster, driven the way the app
drives it: through [`ember-client`](../../../ember-client) (register with a
mnemonic, then mTLS device identity for every CLN proxy and Assets call).

```bash
task e2e            # launch infra, run tests, tear down
KEEP=1 task e2e     # ...but leave the infra up afterwards
task e2e:up         # launch infra only
task e2e:test       # run tests against running infra (extra args: task e2e:test -- <filter>)
task e2e:down       # tear down
```

## Requirements

- A **local** cluster as the current `kubectl` context (Docker Desktop,
  kind, minikube, k3d, OrbStack, Rancher Desktop). Anything else is refused
  unless `EMBER_E2E_ALLOW_CONTEXT=<context>` is set.
- `docker`, `kubectl`, `cargo`, `python3`, `nc`.
- The `ember-client` repo checked out next to `ember` (`../ember-client`).
- The private `infra` repo, which has the Kubernetes manifests, checked out next
  to `ember` (`../infra`), or `EMBER_INFRA_DIR` set to where it is.
- Images: the CLN image ember-server defaults to (`CLN_IMAGE` in
  `bin/server/src/config.rs`) is built from `infra/images/cln` if missing,
  which takes a while the first time; override with `EMBER_E2E_CLN_IMAGE`.
  `ember/server` is always rebuilt from this checkout.

## What the infra is

`infra/up.sh` creates namespace `ember-e2e` (labelled `ember.dev/e2e=true`;
`down.sh` only ever deletes a namespace with that label) from the real
manifests in the infra repo, rewritten to that namespace:

- Postgres (throwaway, `infra/postgres.yaml`) and elementsd (liquid-regtest)
  with a funded `faucet` wallet and one issued test asset (`TKNB`)
- ember-server built from this checkout, `SUPPORTED_ASSETS` = L-BTC + TKNB
- `cln-swap`, the swap provider (assetswap `server` mode)

It then configures ember like an operator would: `ember-cli gen-app-cert`
(the tests' app identity, from this deployment's own CA), `set-swap-service`
pointing at `cln-swap`'s Service DNS name, and a 1:1 `set-price-pair`.
ember-server's gRPC is port-forwarded to `localhost:50151`, Postgres to
`localhost:15433`. Everything the tests need is written to `.state/env`.

## What the test covers

`tests/full_flow.rs`, one sequential journey:

```
dave --L-BTC--> alice --L-BTC--> swap <--L-BTC-- bob
                alice <--asset-- swap --asset--> bob
```

1. Register three users through ember; each reaches `Running` and is
   peer-connected to the swap service by default.
2. Fund on-chain wallets, open channels (incl. asset channels from the swap
   service), wait for gossip.
3. Plain L-BTC payment alice -> bob.
4. `ListAssets` offers TKNB with its price; `GetSwapService` returns the
   swap node by DNS name.
5. **Asset paid in the asset**: bob's TKNB invoice, alice pays in TKNB.
6. **Asset paid in L-BTC (swap)**: alice pays bob's TKNB invoice in L-BTC;
   checks both legs share the preimage and alice spent what she was quoted
   (+ at most the 1% routing budget).
7. **Swap without a channel to the swap service**: dave (only a channel to
   alice) pays bob's TKNB invoice in L-BTC.
8. **Live price change**: `ember-cli set-price-pair` shows up in
   `ListAssets` and in a node's own quote within one poll interval.

`tests/wake_flow.rs`: paying a user whose node ember stopped for being idle.
cln-swap holds the HTLC and asks ember-server's Wake service to start the
node; the payment must finish within 60s. It also checks that five parallel
payments cause one scale-up, and that a node that can't start makes the
payment fail at about 60s instead of hanging. It needs a CLN image that
includes cln-plugins' `wakeup-plugin` (`CLN_PLUGINS_COMMIT` in
`infra/images/cln/Dockerfile`).

A full run takes a few minutes once images exist.
