Vendored verbatim from https://github.com/ElementsProject/lightning at tag `v26.06.10`:

- `cln-grpc/proto/node.proto`
- `cln-grpc/proto/primitives.proto`

Do not hand-edit these files. To update, re-fetch both files at a newer tag and update this note.

`assetswap.proto` is NOT from upstream CLN: it is the
`cln.assetswap.v1.AssetSwap` gRPC service that assetswap-plugin serves itself
(`swap-plugin/proto/assetswap.proto` in liquid-lightning/cln-plugins, on
port 19737 next to cln-grpc's 19736). Keep this copy identical to the one at
the cln-plugins commit the CLN image pins (`CLN_PLUGINS_COMMIT` in
`infra/images/cln/Dockerfile`).
