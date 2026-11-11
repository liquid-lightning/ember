# infra

Everything needed to build and run `ember` outside `cargo run`.

```
images/
  cln/      Dockerfile for the CLN pods (thin wrapper on elementsproject/lightningd)
  server/   Dockerfile for ember-server itself
k8s/        namespace, RBAC, Deployment, and secret templates
```

See the repo root `README.md` for the actual build/deploy commands.
