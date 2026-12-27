#!/usr/bin/env bash
# Stage the static site into the directory given as $1 (default: site).
#
# Today the static site is docs/ (landing, design paper, worklog). When the web/ workspace
# exists, its built dist/ takes the root and docs/ stays under /initial-design/ and /worklog/;
# both release.yml (tarball attached to the GitHub Release) and deploy-pages.yml (stable /
# latest staging) call this one script so the two paths can never drift.
set -euo pipefail

out="${1:-site}"
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

rm -rf "$out"
mkdir -p "$out/initial-design" "$out/worklog"
cp docs/index.html "$out/index.html"
cp -R docs/initial-design/. "$out/initial-design/"
if [ -d docs/worklog ]; then
  cp -R docs/worklog/. "$out/worklog/"
fi

# Drop editor / OS noise.
find "$out" -name '.DS_Store' -delete

touch "$out/.nojekyll" "$out/initial-design/.nojekyll"

# Guard: root-absolute asset URLs break under /redline/latest/ and any other subpath.
if grep -Eq '(src|href)="/' "$out/index.html"; then
  echo "::error::absolute asset URL in $out/index.html — build with relative base './'" >&2
  exit 1
fi

echo "staged static site -> $out"
