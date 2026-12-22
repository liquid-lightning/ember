# infra

Everything needed to build and run `ember` outside `cargo run`.

```
images/
  cln/        Dockerfile for the CLN pods (built from source from a pinned commit
               of a CLN fork that adds Liquid support - see its own header comment)
  server/     Dockerfile for ember-server itself
k8s/
  ember/      namespace, RBAC, Deployment, and secret templates for ember-server
  elementsd/  Dockerfile, StatefulSet, and secret template for the shared elementsd backend
```

See the root `README.md` for architecture and `dev/README.md` for what every
env var means - this doc only covers getting a real cluster running.

## Prerequisites

- A Kubernetes cluster you can `kubectl apply` to, with `kubectl config
  current-context` pointed at it.
- A container registry every node in that cluster can pull from. Not
  optional: a kind/Docker-Desktop-style cluster usually can't pull a
  locally-built, unpushed image tag (see the root `README.md`'s note on this).
- A reachable Postgres instance - ember doesn't deploy its own.
- A reachable `elementsd` with RPC enabled, for whichever network
  (`liquid-regtest`/`liquid-testnet`/`liquid`) you're running CLN nodes on.
- `docker` and `kubectl` on your machine. `cargo`/Rust only if you want to
  build `ember-cli` locally for the smoke test in step 6, instead of using a
  prebuilt binary.

## 1. Build and push images

Two images: the CLN node image (what every registered node's pod runs) and
`ember-server` itself. `<registry>` is wherever step 0's cluster can pull
from (ECR, GCR, a private registry, etc).

```bash
# CLN node image - build context is infra/images/cln itself. Builds CLN from
# source from a pinned fork commit (see the Dockerfile's header comment) -
# expect this to take several minutes, not seconds, unlike pulling a
# prebuilt tag.
docker build -t <registry>/ember-cln:liquid-evm-swap-5c8a825-defbee7 infra/images/cln
docker push <registry>/ember-cln:liquid-evm-swap-5c8a825-defbee7

# ember-server - build context is the REPO ROOT, not infra/images/server,
# since the Dockerfile's builder stage runs `cargo build` over the whole
# workspace (see infra/images/server/Dockerfile)
docker build -t <registry>/ember-server:latest -f infra/images/server/Dockerfile .
docker push <registry>/ember-server:latest
```

The CLN image's pinned commit should stay in sync with whatever `proto/cln/` is
vendored from (`proto/cln/VENDORED.md`) - don't bump one without checking the other,
or the wire format can drift from what the pod actually speaks.

## 2. Namespace and RBAC

```bash
kubectl apply -f infra/k8s/ember/namespace.yaml
kubectl apply -f infra/k8s/ember/rbac.yaml
```

Creates the `ember-nodes` namespace and a `ServiceAccount`/`Role`/
`RoleBinding` scoped to it: `get/list/watch/create/patch/delete` on
`secrets`/`services`/`persistentvolumeclaims`/`statefulsets`, nothing
cluster-wide (`infra/k8s/ember/rbac.yaml`). This is the only permission
`ember-server` needs - it never touches resources outside this namespace.

## 3. Secrets

Two plain-credential secrets, not certificates (certificates are step 4).
Either fill in `infra/k8s/ember/secrets.example.yaml` and `kubectl apply -f` it, or
create them imperatively so nothing with real credentials ever touches disk:

```bash
kubectl create secret generic ember-database -n ember-nodes \
  --from-literal=url="postgres://<user>:<password>@<host>:5432/<db>"

# Named "bitcoind-credentials" for historical reasons - CLN's own bcli plugin
# only ever knows "bitcoin-rpc*" config keys regardless of chain, so this
# secret's values point at the shared elementsd instance (see infra/k8s/elementsd/).
kubectl create secret generic bitcoind-credentials -n ember-nodes \
  --from-literal=rpcconnect=<elementsd-host> \
  --from-literal=rpcport=<elementsd-rpc-port> \
  --from-literal=rpcuser=<elementsd-rpc-user> \
  --from-literal=rpcpassword=<elementsd-rpc-password>
```

`ember-database`'s `url` key is what `infra/k8s/ember/deployment.yaml` wires into
`DATABASE_URL`. `bitcoind-credentials` is mounted into *every* node pod
ember-server creates (`BITCOIND_SECRET_NAME` in `dev/README.md`'s table) -
one shared `elementsd` backs every node, per the root README's architecture
note.

## 4. Certificates

This is the part worth reading closely: almost none of it is a command you
run. Three of the four certificate relationships here are generated
automatically by `ember-server` itself; the fourth doesn't exist yet and you
need to provide it separately if you need it.

### ember's own CA - automatic, nothing to generate

On first boot against a fresh `DATABASE_URL`, `ember-server` calls
`Registry::load_or_create_ca()` (`crates/domain/src/registry.rs`), which:

- generates a self-signed CA - an ECDSA P-256 keypair via `rcgen`
  (`CertificateAuthority::generate`, `crates/domain/src/ca.rs`)
- persists `ca_cert_pem`/`ca_key_pem` in Postgres's `ca` table (a
  single-row table, guarded by an advisory lock so concurrent replicas
  booting at once can't create two)
- every later boot, and every other replica, reads that same row back - the
  CA is stable for as long as that Postgres database is

So: no `openssl`/`rcgen` command to run by hand. What *is* your
responsibility:

- **Back up the `ca` table along with everything else in this database.**
  It's the trust root for every node ember has ever provisioned. If you
  restore Postgres from a backup taken before that row existed, or point
  `ember-server` at a different/fresh database, it generates a *new* CA -
  and every already-provisioned CLN pod still has the *old* CA baked into
  its `cln-<node_id>-certs` Secret and PVC. ember-server's client cert
  (issued from the new CA) then no longer chains to what those pods trust,
  so proxy calls to them start failing with TLS errors until they're
  re-provisioned. There's no rotation path for this yet - treat the `ca`
  table as the one piece of state you cannot regenerate from CLI tooling.
- To pull a read-only copy out for inspection or backup:

  ```bash
  psql "$DATABASE_URL" -t -A -c "select ca_cert_pem from ca" > ember-ca.pem
  openssl x509 -in ember-ca.pem -noout -subject -dates   # sanity check
  ```

### ember-server's client cert - automatic, re-issued every boot

`bin/server/src/main.rs` calls `ca.issue_client_cert()` on every startup. It's
never written to disk or Postgres - purely in-memory for that process's
lifetime, common name `ember-server`, 825-day validity, no SANs, because
`cln-grpc` only checks that a client cert chains to its trusted CA, not which
specific cert it is (verified against a real CLN container - see the root
`README.md`). Nothing to generate here either, on every boot or restart.

### Per-node server certs - automatic, issued once per `Register`/`Recover`

`SchedulerService::provision_node` (`bin/server/src/scheduler_service.rs`)
calls `ca.issue_server_cert(node_id, namespace)` for every newly registered
or recovered node, with a SAN matching that node's in-cluster DNS name
(`cln-<node_id>.<namespace>.svc.cluster.local`). The result ships to the pod
as the `cln-<node_id>-certs` Secret (`ca.pem`, `ca-key.pem`, `server.pem`,
`server-key.pem`, plus `hsm_secret`) - an init container copies all of it
into the PVC before `lightningd` starts (`crates/scheduler/src/manifests.rs`).
Nothing to generate by hand; this happens every time you call `Register` or
`Recover`, which `ember-cli register`/`ember-cli recover <mnemonic>` do for you.

### ember-server's own public listener

`bin/server/src/main.rs` now terminates mTLS itself: every caller must
present a certificate chaining to ember's own CA (the same
`domain::ca::CertificateAuthority` that signs node pods' certs, loaded via
`Registry::load_or_create_ca` - nothing extra to provision). There's no
bearer token or metadata header any more - see the root README's "Auth"
section for how `GetChallenge`/`Register`/`Recover`/everything-after
actually authenticate. `LISTENER_SANS` (comma-separated, default
`localhost`) controls which hostnames the listener's own certificate
covers - set it to whatever DNS name callers actually dial.

This means you can expose `ember-server`'s `Service` directly without a
TLS-terminating Ingress/proxy in front of it for auth's sake - mTLS is
already end to end. An Ingress/Gateway in front is still reasonable for
other reasons (rate limiting, DDoS protection, a stable public IP), just
make sure it passes TLS through rather than terminating and
re-originating it in plaintext, or `ember-server`'s own client-cert check
never sees the caller's certificate.

## 5. Deploy ember-server

```bash
kubectl apply -f infra/k8s/ember/deployment.yaml
kubectl rollout status deployment/ember-server -n ember-nodes
```

`infra/k8s/ember/deployment.yaml` hardcodes `image: ember/server:latest` and a few
env vars inline (`ENVIRONMENT`, `K8S_NAMESPACE`, `CLN_IMAGE`,
`LIGHTNING_NETWORK`, `RUST_LOG`) - before applying, edit `image:` to the tag
you actually pushed in step 1, and any of these (or add more from
`dev/README.md`'s variable table) to match your environment.

## 6. Verify

```bash
kubectl get pods -n ember-nodes -l app.kubernetes.io/name=ember-server
kubectl logs -n ember-nodes deploy/ember-server
```

Then a real round trip through `ember-cli` (`bin/cli`):

```bash
kubectl port-forward -n ember-nodes svc/ember-server 50051:50051 &

cargo build --package cli --bin ember-cli   # or use a prebuilt binary
EMBER_CLI=./target/debug/ember-cli

"$EMBER_CLI" --addr http://localhost:50051 --user-id smoke-test register
# note the node_id it prints, then:
"$EMBER_CLI" --addr http://localhost:50051 node-info <node_id>
# wait for `phase: Running`, then:
"$EMBER_CLI" --addr http://localhost:50051 --user-id smoke-test cln-getinfo
"$EMBER_CLI" --addr http://localhost:50051 delete-node <node_id>
```

## Operational notes

- `infra/k8s/ember/deployment.yaml` runs a single replica. Scaling to more should
  be safe - all persistent state lives in Postgres and the Kubernetes API;
  the only in-process state is `ChannelCache` (`bin/server/src/channel_cache.rs`),
  a per-replica gRPC connection cache with nothing shared across replicas -
  but it hasn't actually been run with >1 replica, so validate before
  relying on it.
- Prometheus metrics are served on `:9090` of the same pod
  (`METRICS_ADDR`); nothing in `infra/k8s/` wires up a `ServiceMonitor` or
  scrape config yet.
- Tearing down: `kubectl delete -f infra/k8s/ember/deployment.yaml -f
  infra/k8s/ember/rbac.yaml -f infra/k8s/ember/namespace.yaml` - deleting the namespace
  also deletes every node's StatefulSet/Service/Secret/PVC still in it.
