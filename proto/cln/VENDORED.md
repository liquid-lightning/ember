Vendored verbatim from https://github.com/ElementsProject/lightning at tag `v26.06.10`:

- `cln-grpc/proto/node.proto`
- `cln-grpc/proto/primitives.proto`

Do not hand-edit these files. To update, re-fetch both files at a newer tag and update this note.

`assetswap.proto` is NOT vendored from upstream - it's a small, separate
`cln.assetswap.v1.AssetSwap` grpc service ember adds to the fork's own
`cln-grpc` at image-build time (`infra/images/cln/patches/cln-grpc/`, see
that directory's and the Dockerfile's comments), reaching
`assetswap-plugin`'s plugin-registered RPCs. Copy here and
`infra/images/cln/patches/cln-grpc/assetswap.proto` must stay identical -
this is what the per-node pod actually serves.
