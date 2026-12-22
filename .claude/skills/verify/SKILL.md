---
name: verify
description: Check that a change to ember (server, CLI, scheduler, domain crates) works before committing it. Use after editing Rust code or protos in this repo.
---

# Verify a change in ember

Tool needed: Rust stable and `task` (go-task). For the running stack, Docker.

## Checks

- `task ci` runs what CI runs: `cargo fmt --all -- --check`, clippy with `-D warnings`, a workspace build and `cargo test --workspace`. It needs no services.
- To see the server run: `task build` the first time (it copies `dev/.env.example` to `dev/.env`, builds the compose images and the server, then starts everything), afterwards `task up`. Stop with `task down`. Do not read or print `dev/.env`.
- End-to-end tests (`task e2e`) need a local Kubernetes context and the sibling `ember-client` checkout. Run them only for changes to the gRPC API or the swap flow, and only when that cluster is available; see `tests/e2e/README.md`.

## For each change

- Run the check for the part you changed, once, and run the repo-wide check once at the end. Run more than that only for a risky change (a migration, consensus or money-handling code, a hard-to-reproduce bug).
- Exercise the changed behavior directly, not only through unit tests: call the endpoint, run the binary, or drive the flow it affects.
- Try one input that should fail and confirm it fails the way it should.
- Report the real command output (trimmed to the relevant lines). A report without output does not count as verified.
- If a step here is wrong, slow or flaky, say so in your report so this file gets fixed.
