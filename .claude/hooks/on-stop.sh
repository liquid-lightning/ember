#!/usr/bin/env bash
# Stop hook: when Rust sources changed and are uncommitted, check formatting and
# run the unit tests before Claude may finish. Exit 2 sends stderr back to
# Claude to fix; any other non-zero code would let it stop anyway.
# Gives up after 3 failed tries per session so an impossible check can't hold
# the session; CI still runs the same checks.
set -u
input=$(cat)
cd "${CLAUDE_PROJECT_DIR:-.}" || exit 0

# Nothing to check if no Rust source, manifest or proto is uncommitted.
if [ -z "$(git status --porcelain -- '*.rs' '*.proto' '*Cargo.toml' Cargo.lock 2>/dev/null)" ]; then
  exit 0
fi

session=$(printf '%s' "$input" | python3 -I -c 'import json,sys; print(json.load(sys.stdin).get("session_id","unknown"))' 2>/dev/null || echo unknown)
counter="${TMPDIR:-/tmp}/claude-stop-hook-ember-$session"
tries=$(cat "$counter" 2>/dev/null || echo 0)
if [ "$tries" -ge 3 ]; then
  rm -f "$counter"
  echo "Stop hook: checks still failing after 3 tries; stopping anyway. Say so in your report." >&2
  exit 0
fi

if cargo fmt --all -- --check >&2 && cargo test --workspace >&2; then
  rm -f "$counter"
  exit 0
fi

echo $((tries + 1)) > "$counter"
echo "Stop hook: cargo fmt --check or cargo test --workspace failed (output above). Fix the cause, not the test." >&2
exit 2
