#!/usr/bin/env bash
# check-budgets.sh — gate the built static bundle against the paper §04/§15 size budgets.
#
#   scripts/check-budgets.sh [DIST_DIR]     (default: web/dist)
#
# Budgets (gzip -9 per file, summed):
#   app shell (html + js/mjs + css)  ≤ 300 KiB
#   WASM                             ≤ 1.5 MiB   (skipped cleanly when no .wasm is found)
#   total first load (all files)     ≤ 5 MiB
#
# Skips cleanly (exit 0) when the dist directory does not exist yet, so it can be called from
# CI before the web build exists.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dist="${1:-$repo_root/web/dist}"

if [ ! -d "$dist" ]; then
  echo "check-budgets: $dist not found — skipping size budgets"
  exit 0
fi

SHELL_LIMIT=$((300 * 1024))
WASM_LIMIT=$((1536 * 1024))
TOTAL_LIMIT=$((5 * 1024 * 1024))

gz_size() {
  gzip -9 -c "$1" | wc -c | tr -d ' '
}

human_kb() {
  awk -v b="$1" 'BEGIN { printf "%.1f KiB", b / 1024.0 }'
}

shell_raw=0; shell_gz=0; shell_files=0
wasm_raw=0; wasm_gz=0; wasm_files=0
total_raw=0; total_gz=0; total_files=0

while IFS= read -r -d '' f; do
  raw=$(wc -c < "$f" | tr -d ' ')
  gz=$(gz_size "$f")
  total_raw=$((total_raw + raw))
  total_gz=$((total_gz + gz))
  total_files=$((total_files + 1))
  case "$f" in
    *.html|*.js|*.mjs|*.css)
      shell_raw=$((shell_raw + raw))
      shell_gz=$((shell_gz + gz))
      shell_files=$((shell_files + 1))
      ;;
    *.wasm)
      wasm_raw=$((wasm_raw + raw))
      wasm_gz=$((wasm_gz + gz))
      wasm_files=$((wasm_files + 1))
      ;;
  esac
done < <(find "$dist" -type f -print0 | sort -z)

# When dist carries no WASM (early Phase 0 web workspace), fall back to the built pkg dir.
wasm_note=""
if [ "$wasm_files" -eq 0 ] && [ "$dist" = "$repo_root/web/dist" ] && [ -d "$repo_root/web/src/pkg" ]; then
  while IFS= read -r -d '' f; do
    raw=$(wc -c < "$f" | tr -d ' ')
    gz=$(gz_size "$f")
    wasm_raw=$((wasm_raw + raw))
    wasm_gz=$((wasm_gz + gz))
    wasm_files=$((wasm_files + 1))
  done < <(find "$repo_root/web/src/pkg" -maxdepth 1 -type f -name '*.wasm' -print0)
  if [ "$wasm_files" -gt 0 ]; then
    wasm_note=" (from web/src/pkg)"
  fi
fi

breaches=0
row() {
  local name="$1" files="$2" raw="$3" gz="$4" limit="$5" status="$6"
  printf '%-12s %5s %12s %12s %12s  %s\n' \
    "$name" "$files" "$(human_kb "$raw")" "$(human_kb "$gz")" "$(human_kb "$limit")" "$status"
}

echo "check-budgets: $dist"
printf '%-12s %5s %12s %12s %12s  %s\n' "category" "files" "raw" "gz" "limit" "status"

if [ "$shell_gz" -gt "$SHELL_LIMIT" ]; then
  shell_status="BREACH"
  breaches=$((breaches + 1))
else
  shell_status="ok"
fi
row "app-shell" "$shell_files" "$shell_raw" "$shell_gz" "$SHELL_LIMIT" "$shell_status"

if [ "$wasm_files" -eq 0 ]; then
  row "wasm" "0" "0" "0" "$WASM_LIMIT" "skip (no wasm found)"
elif [ "$wasm_gz" -gt "$WASM_LIMIT" ]; then
  row "wasm" "$wasm_files" "$wasm_raw" "$wasm_gz" "$WASM_LIMIT" "BREACH$wasm_note"
  breaches=$((breaches + 1))
else
  row "wasm" "$wasm_files" "$wasm_raw" "$wasm_gz" "$WASM_LIMIT" "ok$wasm_note"
fi

if [ "$total_gz" -gt "$TOTAL_LIMIT" ]; then
  row "total" "$total_files" "$total_raw" "$total_gz" "$TOTAL_LIMIT" "BREACH"
  breaches=$((breaches + 1))
else
  row "total" "$total_files" "$total_raw" "$total_gz" "$TOTAL_LIMIT" "ok"
fi

if [ "$breaches" -gt 0 ]; then
  echo "check-budgets: FAILED ($breaches budget breach(es))" >&2
  exit 1
fi
echo "check-budgets: ok"
