# Review guide

## What counts as Important here

Anything that can lose or lock user funds, leave a swap in an inconsistent state after a crash or restart, or ship a database migration that can't run on existing data. A breaking change to the gRPC API that ember-client or poker use is also Important. Secrets in logs or committed config are Important.

## How to report

- A claim about behavior needs a file and line as evidence. If you can't point to one, leave the claim out.
- When a problem is a pattern, say so and list every instance, so all of them get fixed in one pass.
- Skip lockfiles, generated code, and anything CI already checks (formatting, clippy warnings, the test suite passing).
- Style and naming are Nit. Report five of those at most.
