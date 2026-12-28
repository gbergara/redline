#!/usr/bin/env node
// Reproducible regional baseline import for the 12 playable powers. Reads the vendored
// regions-2000.json snapshot and writes `regions:` + data_status.regions + source into each
// country YAML. All values are explicitly estimated gameplay baselines.
//
//   node web/scripts/campaign/import-regions.mjs [--check]

import { readFile, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const webRoot = resolve(here, '..', '..');
const snapshotPath = join(here, 'sources', 'regions-2000.json');
const countriesDir = join(webRoot, 'public', 'campaign', 'countries');
const check = process.argv.includes('--check');
const SOURCE_REF = 'Regional baselines: public census/statistical yearbook estimates (2000) and rounded scenario allocations — estimated, not verified';


function removeTopBlock(text, header) {
  const marker = `\n${header}:\n`;
  const start = text.indexOf(marker);
  if (start < 0) return text;
  let pos = start + marker.length;
  while (pos < text.length) {
    const nl = text.indexOf('\n', pos);
    if (nl < 0) return text.slice(0, start);
    const line = text.slice(pos, nl);
    if (line.length > 0 && !line.startsWith(' ')) {
      return text.slice(0, start) + '\n' + text.slice(pos);
    }
    pos = nl + 1;
  }
  return text.slice(0, start);
}
function insertBeforeTopBlock(text, nextHeader, block) {
  const marker = `\n${nextHeader}:\n`;
  const idx = text.indexOf(marker);
  if (idx < 0) throw new Error(`missing ${nextHeader} block`);
  return text.slice(0, idx + 1) + block + text.slice(idx + 1);
}

function yamlList(items) {
  return `[${items.join(', ')}]`;
}

function regionBlock(regions) {
  return `regions:\n${regions.map((r) => [
    `  - name_key: ${r.name_key}`,
    `    type_key: ${r.type_key}`,
    `    population: ${r.population}`,
    `    gdp_share_bps: ${r.gdp_share_bps}`,
    `    industry: ${yamlList(r.industry)}`,
    `    energy: ${yamlList(r.energy)}`,
    `    resources: ${yamlList(r.resources)}`,
    `    agriculture: ${yamlList(r.agriculture)}`,
    `    ports: ${r.ports}`,
    `    airports: ${r.airports}`,
    `    rail_km: ${r.rail_km}`,
    `    supply_hubs: ${r.supply_hubs}`,
    `    army_bases: ${r.army_bases}`,
    `    air_bases: ${r.air_bases}`,
    `    naval_bases: ${r.naval_bases}`,
  ].join('\n')).join('\n')}\n`;
}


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

function apply(text, tag, regions) {
  let out = text;
  const statusIdx = out.indexOf('\ndata_status:\n');
  const startIdx = out.indexOf('\nstart:\n');
  if (statusIdx < 0 || startIdx < 0) throw new Error(`${tag}: missing data_status/start`);
  let block = out.slice(statusIdx, startIdx);
  if (/^  regions: \w+$/m.test(block)) block = block.replace(/^  regions: \w+$/m, '  regions: estimated');
  else block = `${block.trimEnd()}\n  regions: estimated\n`;
  out = out.slice(0, statusIdx) + block + out.slice(startIdx);
  // canonical block order: parties -> regions -> indicators -> military (no blank separators)
  out = removeTopBlock(out, 'regions');
  out = insertBeforeTopBlock(out, 'indicators', regionBlock(regions));
  const parsedSourcesAt = out.indexOf('\nsources:\n');
  if (parsedSourcesAt < 0) throw new Error(`${tag}: missing sources`);
  const before = out.slice(0, parsedSourcesAt);
  const blockText = out.slice(parsedSourcesAt + '\nsources:\n'.length);
  const entries = [...blockText.matchAll(/^  - ref: "(.*)"\n    status: (\w+)\s*$/gm)].map((m) => ({ ref: m[1], status: m[2] }));
  const kept = entries.filter((e) => !e.ref.startsWith('Regional baselines:'));
  kept.push({ ref: SOURCE_REF, status: 'estimated' });
  return `${before}\nsources:\n${renderSources(kept)}\n`;
}

const snapshot = JSON.parse(await readFile(snapshotPath, 'utf8'));
const drift = [];
for (const [tag, regions] of Object.entries(snapshot.countries)) {
  if (!Array.isArray(regions) || regions.length !== 5) throw new Error(`${tag}: expected 5 regions`);
  const path = join(countriesDir, `${tag}.yaml`);
  const before = await readFile(path, 'utf8');
  const after = apply(before, tag, regions);
  if (check) {
    if (before !== after) drift.push(tag);
  } else if (before !== after) await writeFile(path, after);
}
if (check) {
  if (drift.length) { console.error(`✗ regional baseline drift for: ${drift.join(', ')}`); process.exit(1); }
  console.log(`✓ regional baseline matches snapshot for ${Object.keys(snapshot.countries).length} countries`);
} else {
  console.log(`✓ updated regional baselines for ${Object.keys(snapshot.countries).length} countries (${Object.values(snapshot.countries).reduce((s, r) => s + r.length, 0)} regions)`);
}
