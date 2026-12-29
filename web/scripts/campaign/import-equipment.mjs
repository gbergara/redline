#!/usr/bin/env node
// Reproducible 2000 equipment and inventory baseline import for the 12 playable powers.
// Reads the vendored equipment-2000.json snapshot and writes formation equipment maps,
// country reserve stockpiles and the equipment-baseline source line into each country YAML.
//
//   node web/scripts/campaign/import-equipment.mjs [--check]

import { readFile, readdir, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const webRoot = resolve(here, '..', '..');
const snapshotPath = join(here, 'sources', 'equipment-2000.json');
const countriesDir = join(webRoot, 'public', 'campaign', 'countries');
const equipmentDir = join(webRoot, 'public', 'campaign', 'equipment');
const check = process.argv.includes('--check');
const SOURCE_REF = '2000 equipment baseline: public service-entry dates and inventories (estimated); quantities, costs and stats are projected';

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

const snapshot = JSON.parse(await readFile(snapshotPath, 'utf8'));
const countries = snapshot.countries ?? {};
if (Object.keys(countries).length !== 12) throw new Error(`expected 12 countries in equipment snapshot, found ${Object.keys(countries).length}`);

// Collect every model id declared in the equipment YAML files.
const knownModels = new Set();
for (const file of (await readdir(equipmentDir)).filter((f) => f.endsWith('.yaml') && f !== 'categories.yaml')) {
  const text = await readFile(join(equipmentDir, file), 'utf8');
  for (const m of text.matchAll(/^\s+-\s+id:\s+(equipment\.[a-z0-9_]+)\s*$/gm)) knownModels.add(m[1]);
}
function checkModels(tag, data, where) {
  for (const [cat, pairs] of data) {
    if (!Array.isArray(pairs) || pairs.length === 0) throw new Error(`${tag}: ${where} ${cat} has no models`);
    for (const [model, qty] of pairs) {
      if (!knownModels.has(model)) throw new Error(`${tag}: ${where} references unknown model ${model}`);
      if (!Number.isInteger(qty) || qty <= 0) throw new Error(`${tag}: ${where} ${model} quantity must be a positive integer`);
    }
  }
}
for (const [tag, c] of Object.entries(countries)) {
  for (const [model, qty] of Object.entries(c.stockpile ?? {})) {
    if (!knownModels.has(model)) throw new Error(`${tag}: stockpile references unknown model ${model}`);
    if (!Number.isInteger(qty) || qty < 0) throw new Error(`${tag}: stockpile ${model} must be a non-negative integer`);
  }
  for (const [fid, data] of Object.entries(c.formations ?? {})) checkModels(tag, data, fid);
}

function renderEquipment(data) {
  return `    equipment:\n${data.map(([cat, pairs]) => `      ${cat}: { ${pairs.map(([m, q]) => `${m}: ${q}`).join(', ')} }`).join('\n')}\n`;
}
function renderStockpile(stockpile) {
  return `inventory:\n  stockpile:\n${Object.entries(stockpile).map(([m, q]) => `    ${m}: ${q}`).join('\n')}\n`;
}

function apply(text, tag, c) {
  const fidList = Object.keys(c.formations ?? {});
  if (fidList.length === 0) throw new Error(`${tag}: no formations in snapshot`);
  let out = text;
  // Rewrite each formation equipment block, preserving id/name/template and training/supply/fuel.
  for (const fid of fidList) {
    const marker = `  - id: ${fid}\n`;
    const start = out.indexOf(marker);
    if (start < 0) throw new Error(`${tag}: missing formation ${fid} in YAML`);
    const after = out.indexOf('\n  - id: formation.', start + marker.length);
    const sourcesAt = out.indexOf('\nsources:\n', start + marker.length);
    const end = after >= 0 && (sourcesAt < 0 || after < sourcesAt) ? after + 1 : sourcesAt + 1;
    if (end <= 0) throw new Error(`${tag}: could not find end of formation ${fid}`);
    let block = out.slice(start, end);
    const eqRe = /    equipment:\n(?:      equipment\.[^\n]+\n)+/;
    if (!eqRe.test(block)) throw new Error(`${tag}: formation ${fid} has no equipment block`);
    block = block.replace(eqRe, renderEquipment(c.formations[fid]));
    out = out.slice(0, start) + block + out.slice(end);
  }
  // Check YAML has no formation absent from snapshot.
  const yamlFids = [...out.matchAll(/^\s+- id: (formation\.[a-z0-9_.]+)$/gm)].map((m) => m[1]);
  for (const fid of yamlFids) if (!Object.hasOwn(c.formations ?? {}, fid)) throw new Error(`${tag}: YAML formation ${fid} missing from equipment snapshot`);
  // Rewrite inventory stockpile block.
  const invRe = /inventory:\n  stockpile:\n(?:    equipment\.[^\n]+\n)+/;
  if (!invRe.test(out)) throw new Error(`${tag}: missing inventory stockpile block`);
  out = out.replace(invRe, renderStockpile(c.stockpile ?? {}));
  // Update the equipment baseline source line in canonical source order.
  const srcMarker = '\nsources:\n';
  const srcIdx = out.indexOf(srcMarker);
  if (srcIdx < 0) throw new Error(`${tag}: missing sources block`);
  const head = out.slice(0, srcIdx);
  const blockText = out.slice(srcIdx + srcMarker.length);
  const entries = [...blockText.matchAll(/^  - ref: "(.*)"\n    status: (\w+)\s*$/gm)].map((m) => ({ ref: m[1], status: m[2] }));
  const kept = entries.filter((e) => !e.ref.startsWith('2000 equipment baseline:'));
  kept.push({ ref: SOURCE_REF, status: 'estimated' });
  return `${head}${srcMarker}${renderSources(kept)}\n`;
}

const drift = [];
const seen = new Set();
for (const file of (await readdir(countriesDir)).filter((f) => f.endsWith('.yaml')).sort()) {
  const tag = file.slice(0, -5);
  if (!Object.hasOwn(countries, tag)) throw new Error(`equipment snapshot missing country ${tag}`);
  seen.add(tag);
  const path = join(countriesDir, file);
  const before = await readFile(path, 'utf8');
  const after = apply(before, tag, countries[tag]);
  if (check) {
    if (before !== after) drift.push(file);
  } else if (before !== after) await writeFile(path, after);
}
if (seen.size !== Object.keys(countries).length) throw new Error('equipment snapshot includes unknown country tag(s)');

if (check) {
  if (drift.length) {
    console.error(`✗ equipment baseline drift for: ${drift.join(', ')}`);
    process.exit(1);
  }
  const n = Object.values(countries).reduce((s, c) => s + Object.keys(c.formations ?? {}).length, 0);
  console.log(`✓ equipment baseline matches snapshot for ${seen.size} countries (${n} formations, ${knownModels.size} models)`);
} else {
  const n = Object.values(countries).reduce((s, c) => s + Object.keys(c.formations ?? {}).length, 0);
  console.log(`✓ updated equipment baseline for ${seen.size} countries (${n} formations, ${knownModels.size} models)`);
}
