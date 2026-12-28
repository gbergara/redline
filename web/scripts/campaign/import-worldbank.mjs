#!/usr/bin/env node
// Reproducible World Bank import for the 2000 campaign baseline.
//
//   node web/scripts/campaign/import-worldbank.mjs --refresh   # fetch API, refresh local snapshot, update YAML
//   node web/scripts/campaign/import-worldbank.mjs             # update YAML from the vendored snapshot (offline)
//   node web/scripts/campaign/import-worldbank.mjs --check     # verify YAML matches snapshot/source metadata
//
// Indicators: NY.GDP.MKTP.CD (GDP, current US$) and SP.POP.TOTL (population, total), year 2000.
// Values are public World Bank Open Data (CC BY 4.0); GDP is stored as integer millions USD.

import { readFile, readdir, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const webRoot = resolve(here, '..', '..');
const countriesDir = join(webRoot, 'public', 'campaign', 'countries');
const snapshotPath = join(here, 'sources', 'worldbank-2000.json');
const YEAR = 2000;
const INDICATORS = { gdp: 'NY.GDP.MKTP.CD', population: 'SP.POP.TOTL' };
const SOURCE_REF_GDP = (tag) => `World Bank API ${INDICATORS.gdp} (GDP, current US$), ${YEAR} — https://api.worldbank.org/v2/country/${tag}/indicator/${INDICATORS.gdp}?date=${YEAR}`;
const SOURCE_REF_POP = (tag) => `World Bank API ${INDICATORS.population} (population, total), ${YEAR} — https://api.worldbank.org/v2/country/${tag}/indicator/${INDICATORS.population}?date=${YEAR}`;

const args = new Set(process.argv.slice(2));
const refresh = args.has('--refresh');
const check = args.has('--check');

async function loadTags() {
  const manifest = await readFile(join(webRoot, 'public', 'campaign', 'manifest.yaml'), 'utf8');
  return [...manifest.matchAll(/^\s*-\s+countries\/([A-Z]{3})\.yaml\s*$/gm)].map((m) => m[1]).sort();
}

async function fetchIndicator(indicator) {
  const tags = await loadTags();
  const codes = tags.join(';');
  const url = `https://api.worldbank.org/v2/country/${codes}/indicator/${indicator}?date=${YEAR}&format=json&per_page=100`;
  const res = await fetch(url);
  if (!res.ok) throw new Error(`World Bank HTTP ${res.status} for ${indicator}`);
  const json = await res.json();
  if (!Array.isArray(json) || !Array.isArray(json[1])) throw new Error(`World Bank malformed response for ${indicator}`);
  const out = {};
  for (const row of json[1]) {
    if (row.date !== String(YEAR) || row.value === null) continue;
    const tag = row.countryiso3code;
    if (tags.includes(tag)) out[tag] = Number(row.value);
  }
  for (const tag of tags) if (!(tag in out)) throw new Error(`World Bank missing ${tag} for ${indicator}`);
  return out;
}

async function refreshSnapshot() {
  const [gdp, population] = await Promise.all([
    fetchIndicator(INDICATORS.gdp),
    fetchIndicator(INDICATORS.population),
  ]);
  const tags = await loadTags();
  const countries = {};
  for (const tag of tags) {
    countries[tag] = {
      iso3: tag,
      gdpUsd: Math.round(gdp[tag]),
      gdpMusd: Math.round(gdp[tag] / 1_000_000),
      population: Math.round(population[tag]),
    };
  }
  const snapshot = {
    schema: 1,
    source: 'World Bank Open Data API v2 (https://api.worldbank.org/v2/)',
    license: 'CC BY 4.0',
    year: YEAR,
    indicators: INDICATORS,
    retrieved: new Date().toISOString().slice(0, 10),
    note: 'GDP is rounded to integer millions USD for the campaign pack; raw USD is retained in gdpUsd.',
    countries,
  };
  await writeFile(snapshotPath, `${JSON.stringify(snapshot, null, 2)}\n`);
  return snapshot;
}

function parseSources(text) {
  const idx = text.indexOf('\nsources:\n');
  if (idx < 0) return null;
  const head = text.slice(0, idx);
  const block = text.slice(idx + '\nsources:\n'.length);
  const entries = [...block.matchAll(/^  - ref: "(.*)"\n    status: (\w+)\s*$/gm)].map((m) => ({ ref: m[1], status: m[2] }));
  return { head, entries };
}

function applyToYaml(text, tag, row) {
  let out = text;
  // start block values
  out = out.replace(/(^start:\n(?:  [^\n]+\n)*?  population:) \d+/m, `$1 ${row.population}`);
  out = out.replace(/(^start:\n(?:  [^\n]+\n)*?  gdp_musd:) \d+/m, `$1 ${row.gdpMusd}`);
  // data_status values (only in the top data_status block; the first occurrences)
  const statusIdx = out.indexOf('\ndata_status:\n');
  const startIdx = out.indexOf('\nstart:\n');
  if (statusIdx < 0 || startIdx < 0) throw new Error(`${tag}: missing data_status/start blocks`);
  let block = out.slice(statusIdx, startIdx);
  block = block.replace(/^  population: \w+$/m, '  population: verified');
  block = block.replace(/^  gdp_musd: \w+$/m, '  gdp_musd: verified');
  out = out.slice(0, statusIdx) + block + out.slice(startIdx);
  // sources: keep non-World-Bank/Census provenance, append verified API references
  const parsed = parseSources(out);
  if (!parsed) throw new Error(`${tag}: missing sources block`);
  const kept = parsed.entries.filter((e) => !/World Bank|Rosstat|US Census Bureau/i.test(e.ref));
  kept.push({ ref: SOURCE_REF_GDP(tag), status: 'verified' });
  kept.push({ ref: SOURCE_REF_POP(tag), status: 'verified' });
  return `${parsed.head}\nsources:\n${kept.map((e) => `  - ref: ${JSON.stringify(e.ref)}\n    status: ${e.status}`).join('\n')}\n`;
}

async function main() {
  let snapshot;
  if (refresh) {
    snapshot = await refreshSnapshot();
    console.log(`✓ refreshed World Bank snapshot (${Object.keys(snapshot.countries).length} countries, retrieved ${snapshot.retrieved})`);
  } else {
    snapshot = JSON.parse(await readFile(snapshotPath, 'utf8'));
  }
  if (check && refresh) throw new Error('use either --refresh or --check');
  const tags = await loadTags();
  const drift = [];
  for (const tag of tags) {
    const row = snapshot.countries?.[tag];
    if (!row) throw new Error(`snapshot missing ${tag}`);
    const path = join(countriesDir, `${tag}.yaml`);
    const before = await readFile(path, 'utf8');
    const after = applyToYaml(before, tag, row);
    if (check) {
      if (before !== after) drift.push(tag);
    } else if (before !== after) {
      await writeFile(path, after);
    }
  }
  if (check) {
    if (drift.length > 0) {
      console.error(`✗ World Bank baseline drift for: ${drift.join(', ')} (run node web/scripts/campaign/import-worldbank.mjs)`);
      process.exit(1);
    }
    console.log(`✓ World Bank baseline matches snapshot for ${tags.length} countries`);
  } else {
    console.log(`✓ updated World Bank baseline values/sources for ${tags.length} countries`);
  }
}

main().catch((err) => { console.error(`✗ ${err.message}`); process.exit(1); });
