#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
BIN="$ROOT/target/release/praxis-workstation"
if [ ! -x "$BIN" ]; then
  "$ROOT/build.sh"
fi
exec "$BIN" --vault "${PRAXIS_VAULT:-$ROOT/Starter-Vault}" --port "${PRAXIS_PORT:-3240}" --bind "${PRAXIS_BIND:-127.0.0.1}" "$@"
