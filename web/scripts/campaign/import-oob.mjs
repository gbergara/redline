#!/usr/bin/env node
// Reproducible 2000 order-of-battle designation import for the 12 playable powers.
// Reads the vendored formations-2000.json snapshot and writes the historical formation
// designations into the en/es i18n catalogues plus a projected source line into each country YAML.
//
//   node web/scripts/campaign/import-oob.mjs [--check]

import { readFile, readdir, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const webRoot = resolve(here, '..', '..');
const snapshotPath = join(here, 'sources', 'formations-2000.json');
const countriesDir = join(webRoot, 'public', 'campaign', 'countries');
const locDir = join(webRoot, 'src', 'i18n', 'loc');
const check = process.argv.includes('--check');
const SOURCE_REF = '2000 order of battle: public unit designations (estimated); strengths, equipment and readiness are projected scenario values';

function sourceRank(ref) {
  if (/Natural Earth/.test(ref)) return 0;
  if (/Heads of state/.test(ref)) return 1;
  if (/World Bank API/.test(ref)) return 2;
  if (/Regional baselines/.test(ref)) return 3;
  if (/Gameplay ledger/.test(ref)) return 4;
  return 5;
}
function renderSources(entries) {
  const sorted = [...entries].sort((a, b) => sourceRank(a.ref) - sourceRank(b.ref) || a.ref.localeCompare(b.ref));
  return sorted.map((e) => `  - ref: ${JSON.stringify(e.ref)}\n    status: ${e.status}`).join('\n');
}

function applySource(text, tag) {
  const marker = '\nsources:\n';
  const idx = text.indexOf(marker);
  if (idx < 0) throw new Error(`${tag}: missing sources block`);
  const head = text.slice(0, idx);
  const blockText = text.slice(idx + marker.length);
  const entries = [...blockText.matchAll(/^  - ref: "(.*)"\n    status: (\w+)\s*$/gm)].map((m) => ({ ref: m[1], status: m[2] }));
  const kept = entries.filter((e) => !e.ref.startsWith('2000 order of battle:'));
  kept.push({ ref: SOURCE_REF, status: 'estimated' });
  return `${head}${marker}${renderSources(kept)}\n`;
}

const snapshot = JSON.parse(await readFile(snapshotPath, 'utf8'));
const names = snapshot.formations ?? {};
const ids = Object.keys(names);
if (ids.length === 0) throw new Error('formations snapshot is empty');

const drift = [];
const used = new Set();
for (const file of (await readdir(countriesDir)).filter((f) => f.endsWith('.yaml')).sort()) {
  const tag = file.slice(0, -5);
  const path = join(countriesDir, file);
  const before = await readFile(path, 'utf8');
  const found = [...before.matchAll(/^\s+name_key: (formation\.[a-z0-9_.]+)$/gm)].map((m) => m[1]);
  if (found.length === 0) throw new Error(`${tag}: no formation name_key entries`);
  for (const id of found) {
    if (!Object.hasOwn(names, id)) throw new Error(`${tag}: formation ${id} missing from formations-2000.json`);
    used.add(id);
  }
  const after = applySource(before, tag);
  if (check) {
    if (before !== after) drift.push(`${file} (source)`);
  } else if (before !== after) await writeFile(path, after);
}
const unused = ids.filter((id) => !used.has(id));
if (unused.length) throw new Error(`formations-2000.json lists unused formation(s): ${unused.join(', ')}`);

for (const lang of ['en', 'es']) {
  const path = join(locDir, `${lang}.json`);
  const before = await readFile(path, 'utf8');
  const catalog = JSON.parse(before);
  let changed = false;
  for (const [id, entry] of Object.entries(names)) {
    const value = entry[lang];
    if (typeof value !== 'string' || !value) throw new Error(`${id}: missing ${lang} designation`);
    if (catalog[id] !== value) {
      catalog[id] = value;
      changed = true;
    }
  }
  const after = `${JSON.stringify(Object.fromEntries(Object.entries(catalog).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))), null, 2)}\n`;
  if (check) {
    if (changed || before !== after) drift.push(`${lang}.json`);
  } else if (before !== after) await writeFile(path, after);
}

if (check) {
  if (drift.length) {
    console.error(`✗ order-of-battle drift for: ${drift.join(', ')}`);
    process.exit(1);
  }
  console.log(`✓ order-of-battle designations match snapshot for ${ids.length} formations across 12 countries`);
} else {
  console.log(`✓ updated order-of-battle designations (${ids.length} formations across 12 countries)`);
}
