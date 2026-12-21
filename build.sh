#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
echo "==> Building Praxis Workstation web UI (MIT)..."
cd "$ROOT/web"
if [ ! -d node_modules ]; then
  npm install
fi
npm run build
echo "==> Building Praxis Workstation Rust binary (MIT)..."
cd "$ROOT"
cargo build --release
echo "==> Done: $ROOT/target/release/praxis-workstation"
