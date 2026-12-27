#!/usr/bin/env bash
# Build redline-wasm with wasm-pack into an absolute output directory.
#
#   scripts/build-wasm.sh [web|nodejs|bundler] [OUT_DIR]
#
# wasm-pack resolves a relative --out-dir against the crate directory, not the current working
# directory, so this wrapper always passes an absolute path. Default: --target web into
# web/src/pkg (the path the worker smoke and the Phase 1 web app import from).
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target="${1:-web}"
out="${2:-$repo_root/web/src/pkg}"

case "$out" in
  /*) ;;
  *) out="$repo_root/$out" ;;
esac

cd "$repo_root"
wasm-pack build crates/redline-wasm \
  --target "$target" \
  --release \
  --out-dir "$out" \
  --out-name redline_wasm
