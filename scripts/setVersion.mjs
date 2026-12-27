#!/usr/bin/env node
// The only place that writes a version number (paper §04, release engineering).
//
// Called by @semantic-release/exec as:
//   node scripts/setVersion.mjs ${nextRelease.version}
//
// Updates:
//   - package.json                     (root) and its package-lock.json
//   - web/package.json                 (when the web workspace exists) and web/package-lock.json
//   - Cargo.toml                       [workspace.package] version
//   - Cargo.lock                       version of every workspace/path package (no `source` line)
//
// No network access, no dependency re-resolution: deterministic text edits so the release
// commit contains exactly the version bump.

import { existsSync, readFileSync, writeFileSync } from 'node:fs';

const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;

const version = process.argv[2];
if (!version || !SEMVER.test(version)) {
  console.error(`setVersion: expected a semver version, got ${JSON.stringify(version ?? '')}`);
  process.exit(1);
}

const changed = [];

function rewrite(path, fn) {
  if (!existsSync(path)) return false;
  const before = readFileSync(path, 'utf8');
  const after = fn(before);
  if (after === before) return false;
  writeFileSync(path, after);
  changed.push(path);
  return true;
}

// --- npm manifests + lockfiles ---------------------------------------------------------------
function bumpNpmManifest(path) {
  rewrite(path, (text) => {
    const pkg = JSON.parse(text);
    pkg.version = version;
    return `${JSON.stringify(pkg, null, 2)}\n`;
  });
}

function bumpNpmLock(path) {
  rewrite(path, (text) => {
    const lock = JSON.parse(text);
    if (typeof lock.version === 'string') lock.version = version;
    if (lock.packages && lock.packages[''] && typeof lock.packages[''].version === 'string') {
      lock.packages[''].version = version;
    }
    // Workspace links (e.g. "web": { "version": ... }) follow the root version.
    if (lock.packages) {
      for (const [key, entry] of Object.entries(lock.packages)) {
        if (key !== '' && entry && typeof entry.version === 'string' && !entry.resolved) {
          entry.version = version;
        }
      }
    }
    return `${JSON.stringify(lock, null, 2)}\n`;
  });
}

bumpNpmManifest('package.json');
bumpNpmLock('package-lock.json');
bumpNpmManifest('web/package.json');
bumpNpmLock('web/package-lock.json');

// --- Cargo.toml: only the [workspace.package] version ----------------------------------------
rewrite('Cargo.toml', (text) => {
  let inWorkspacePackage = false;
  return text
    .split('\n')
    .map((line) => {
      const header = line.match(/^\s*\[([^\]]+)\]\s*$/);
      if (header) {
        inWorkspacePackage = header[1].trim() === 'workspace.package';
        return line;
      }
      if (inWorkspacePackage && /^\s*version\s*=\s*"[^"]*"\s*$/.test(line)) {
        return `version = "${version}"`;
      }
      return line;
    })
    .join('\n');
});

// --- Cargo.lock: workspace/path packages carry no `source` line ------------------------------
rewrite('Cargo.lock', (text) => {
  const lines = text.split('\n');
  let inPackage = false;
  let hasSource = false;
  let versionLine = -1;
  const flush = () => {
    if (inPackage && !hasSource && versionLine >= 0) {
      lines[versionLine] = `version = "${version}"`;
    }
  };
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    if (line.trim() === '[[package]]') {
      flush();
      inPackage = true;
      hasSource = false;
      versionLine = -1;
      continue;
    }
    if (!inPackage) continue;
    if (/^\s*source\s*=/.test(line)) hasSource = true;
    if (/^\s*version\s*=/.test(line)) versionLine = i;
  }
  flush();
  return lines.join('\n');
});

console.log(`setVersion: ${version} -> ${changed.length ? changed.join(', ') : 'nothing changed'}`);
