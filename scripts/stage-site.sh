#!/usr/bin/env bash
# Stage the static site into the directory given as $1 (default: site).
#
# When web/dist exists (the built React + Vite app from `npm run build --workspace web`),
# it takes the site root and the docs stay under /initial-design/ and /worklog/. Otherwise
# the landing page in docs/ is the root (Phase 0 fallback). Both release.yml (tarball
# attached to the GitHub Release) and deploy-pages.yml (stable / latest staging) call this
# one script so the two paths can never drift.
set -euo pipefail

out="${1:-site}"
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

rm -rf "$out"
mkdir -p "$out/initial-design" "$out/worklog" "$out/engine-report"

if [ -f web/dist/index.html ]; then
  for need in sw.js manifest.webmanifest pwa-precache.json; do
    if [ ! -f "web/dist/$need" ]; then
      echo "::error::missing web/dist/$need — run npm run build --workspace web (PWA post-build step)" >&2
      exit 1
    fi
  done
  cp -R web/dist/. "$out/"
  cp -R docs/initial-design/. "$out/initial-design/"
  if [ -d docs/worklog ]; then
    cp -R docs/worklog/. "$out/worklog/"
  fi
  if [ -d docs/engine-report ]; then
    cp -R docs/engine-report/. "$out/engine-report/"
  fi
else
  cp docs/index.html "$out/index.html"
  cp -R docs/initial-design/. "$out/initial-design/"
  if [ -d docs/worklog ]; then
    cp -R docs/worklog/. "$out/worklog/"
  fi
  if [ -d docs/engine-report ]; then
    cp -R docs/engine-report/. "$out/engine-report/"
  fi
fi

# Drop editor / OS noise.
find "$out" -name '.DS_Store' -delete

touch "$out/.nojekyll" "$out/initial-design/.nojekyll" "$out/engine-report/.nojekyll"

# Guard: root-absolute asset URLs break under /redline/latest/ and any other subpath.
if grep -Eq '(src|href)="/' "$out/index.html"; then
  echo "::error::absolute asset URL in $out/index.html — build with relative base './'" >&2
  exit 1
fi

echo "staged static site -> $out (root: $([ -f web/dist/index.html ] && echo web/dist || echo docs))"
