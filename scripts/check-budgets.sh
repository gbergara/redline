#!/usr/bin/env bash
# check-budgets.sh — gate the built static bundle and compiled packs against the paper §04/§15
# size budgets.
#
#   scripts/check-budgets.sh [DIST_DIR] [PACKS_DIR]     (defaults: web/dist, packs)
#
# Budgets (gzip -9 per file, summed):
#   app shell (index.html + entry JS/CSS referenced by it + sim.worker-*.js) ≤ 300 KiB
#   WASM                                                                     ≤ 1.5 MiB
#   packs (lazy, *.rlpack + packset.json under PACKS_DIR when present)       ≤ 7 MiB
#   total first load (all files under DIST_DIR)                              ≤ 5 MiB
#
# Skips cleanly (exit 0) when DIST_DIR does not exist yet, so it can be called from CI before
# the web build is available. A missing PACKS_DIR is reported as skipped, not a failure.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dist="${1:-$repo_root/web/dist}"
packs_dir="${2:-$repo_root/packs}"

if [ ! -d "$dist" ]; then
  echo "check-budgets: $dist not found — skipping size budgets"
  exit 0
fi

SHELL_LIMIT=$((300 * 1024))
WASM_LIMIT=$((1536 * 1024))
PACKS_LIMIT=$((7 * 1024 * 1024))
TOTAL_LIMIT=$((5 * 1024 * 1024))

gz_size() {
  gzip -9 -c "$1" | wc -c | tr -d ' '
}

human_kb() {
  awk -v b="$1" 'BEGIN { printf "%.1f KiB", b / 1024.0 }'
}

all_list=$(mktemp)
shell_list=$(mktemp)
trap 'rm -f "$all_list" "$shell_list"' EXIT

find "$dist" -type f | LC_ALL=C sort > "$all_list"

wasm_raw=0; wasm_gz=0; wasm_files=0
total_raw=0; total_gz=0; total_files=0

while IFS= read -r f; do
  raw=$(wc -c < "$f" | tr -d ' ')
  gz=$(gz_size "$f")
  total_raw=$((total_raw + raw))
  total_gz=$((total_gz + gz))
  total_files=$((total_files + 1))
  case "$f" in
    *.wasm)
      wasm_raw=$((wasm_raw + raw))
      wasm_gz=$((wasm_gz + gz))
      wasm_files=$((wasm_files + 1))
      ;;
  esac
done < "$all_list"

# App shell = index.html + the entry JS/CSS referenced by it + the simulation worker chunk(s).
# Lazy chunks (e.g. PixiJS) count toward first-load total but not the shell, matching the
# exit-audit harness definition.
if [ -f "$dist/index.html" ]; then
  printf '%s\n' "$dist/index.html" >> "$shell_list"
  while IFS= read -r ref; do
    rel="${ref#./}"
    rel="${rel%%\?*}"
    if [ -f "$dist/$rel" ]; then
      printf '%s\n' "$dist/$rel" >> "$shell_list"
    fi
  done < <(grep -oE '(src|href)="\./[^"]+"' "$dist/index.html" | sed -E 's/^[^"]*"//; s/"$//' || true)
  find "$dist" -type f -name 'sim.worker-*.js' >> "$shell_list"
  if ! grep -qE '\.(js|mjs|css)$' "$shell_list"; then
    find "$dist" -type f \( -name '*.html' -o -name '*.js' -o -name '*.mjs' -o -name '*.css' \) >> "$shell_list"
  fi
else
  find "$dist" -type f \( -name '*.html' -o -name '*.js' -o -name '*.mjs' -o -name '*.css' \) >> "$shell_list"
fi
LC_ALL=C sort -u "$shell_list" -o "$shell_list"

shell_raw=0; shell_gz=0; shell_files=0
while IFS= read -r f; do
  [ -f "$f" ] || continue
  raw=$(wc -c < "$f" | tr -d ' ')
  gz=$(gz_size "$f")
  shell_raw=$((shell_raw + raw))
  shell_gz=$((shell_gz + gz))
  shell_files=$((shell_files + 1))
done < "$shell_list"

packs_raw=0; packs_gz=0; packs_files=0
if [ -d "$packs_dir" ]; then
  while IFS= read -r f; do
    raw=$(wc -c < "$f" | tr -d ' ')
    gz=$(gz_size "$f")
    packs_raw=$((packs_raw + raw))
    packs_gz=$((packs_gz + gz))
    packs_files=$((packs_files + 1))
  done < <(find "$packs_dir" -type f | LC_ALL=C sort)
fi

# When dist carries no WASM (early Phase 0 web workspace), fall back to the built pkg dir.
wasm_note=""
if [ "$wasm_files" -eq 0 ] && [ "$dist" = "$repo_root/web/dist" ] && [ -d "$repo_root/web/src/pkg" ]; then
  while IFS= read -r f; do
    raw=$(wc -c < "$f" | tr -d ' ')
    gz=$(gz_size "$f")
    wasm_raw=$((wasm_raw + raw))
    wasm_gz=$((wasm_gz + gz))
    wasm_files=$((wasm_files + 1))
  done < <(find "$repo_root/web/src/pkg" -maxdepth 1 -type f -name '*.wasm' -print | LC_ALL=C sort)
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

echo "check-budgets: dist=$dist packs=$packs_dir"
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

if [ "$packs_files" -eq 0 ]; then
  row "packs(lazy)" "0" "0" "0" "$PACKS_LIMIT" "skip (no packs dir)"
elif [ "$packs_gz" -gt "$PACKS_LIMIT" ]; then
  row "packs(lazy)" "$packs_files" "$packs_raw" "$packs_gz" "$PACKS_LIMIT" "BREACH"
  breaches=$((breaches + 1))
else
  row "packs(lazy)" "$packs_files" "$packs_raw" "$packs_gz" "$PACKS_LIMIT" "ok"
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
