#!/usr/bin/env node
// Reproducible World Bank import for the 2000 campaign baseline.
//
//   node web/scripts/campaign/import-worldbank.mjs --refresh   # fetch API, refresh local snapshot, update YAML
//   node web/scripts/campaign/import-worldbank.mjs             # update YAML from the vendored snapshot (offline)
//   node web/scripts/campaign/import-worldbank.mjs --check     # verify YAML matches snapshot/source metadata
//
// Source: World Bank Open Data API v2 (CC BY 4.0), year 2000. Raw values are retained in the
// vendored snapshot; conversion to fixed-point integer fields happens deterministically here.

import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const webRoot = resolve(here, '..', '..');
const countriesDir = join(webRoot, 'public', 'campaign', 'countries');
const snapshotPath = join(here, 'sources', 'worldbank-2000.json');
const trendsPath = join(webRoot, 'public', 'campaign', 'trends', 'worldbank-1990-2000.json');
const TREND_START = 1990;
const YEAR = 2000;

const CORE_INDICATORS = {
  gdp: 'NY.GDP.MKTP.CD',
  population: 'SP.POP.TOTL',
};

// key => [World Bank indicator id, pack conversion]
const INDICATORS = [
  { key: 'gdp_per_capita_usd', id: 'NY.GDP.PCAP.CD', pack: (v) => Math.round(v) },
  { key: 'inflation_annual_bps', id: 'FP.CPI.TOTL.ZG', pack: (v) => Math.round(v * 100) },
  { key: 'unemployment_bps', id: 'SL.UEM.TOTL.ZS', pack: (v) => Math.round(v * 100) },
  { key: 'military_spend_bps_gdp', id: 'MS.MIL.XPND.GD.ZS', pack: (v) => Math.round(v * 100) },
  { key: 'armed_forces_personnel', id: 'MS.MIL.TOTL.P1', pack: (v) => Math.round(v) },
  { key: 'trade_openness_bps_gdp', id: 'NE.TRD.GNFS.ZS', pack: (v) => Math.round(v * 100) },
  { key: 'electricity_access_bps', id: 'EG.ELC.ACCS.ZS', pack: (v) => Math.round(v * 100) },
  { key: 'energy_use_kg_oe_pc', id: 'EG.USE.PCAP.KG.OE', pack: (v) => Math.round(v) },
  { key: 'urban_population_bps', id: 'SP.URB.TOTL.IN.ZS', pack: (v) => Math.round(v * 100) },
  { key: 'internet_users_bps', id: 'IT.NET.USER.ZS', pack: (v) => Math.round(v * 100) },
  { key: 'life_expectancy_centi_years', id: 'SP.DYN.LE00.IN', pack: (v) => Math.round(v * 100) },
  { key: 'electricity_use_kwh_pc', id: 'EG.USE.ELEC.KH.PC', pack: (v) => Math.round(v) },
];

const SOURCE_REF_INDICATORS = (tag) =>
  `World Bank API v2 indicators SP.POP.TOTL, NY.GDP.MKTP.CD, ${INDICATORS.map((i) => i.id).join(', ')} (${YEAR}) — https://api.worldbank.org/v2/country/${tag}/indicator?date=${YEAR}`;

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
  const tags = await loadTags();
  const ids = [CORE_INDICATORS.gdp, CORE_INDICATORS.population, ...INDICATORS.map((i) => i.id)];
  const results = await Promise.all(ids.map((id) => fetchIndicator(id)));
  const byId = Object.fromEntries(ids.map((id, i) => [id, results[i]]));
  const countries = {};
  for (const tag of tags) {
    const raw = {};
    for (const i of INDICATORS) raw[i.key] = byId[i.id][tag];
    const gdpUsd = Math.round(byId[CORE_INDICATORS.gdp][tag]);
    countries[tag] = {
      iso3: tag,
      gdpUsd,
      gdpMusd: Math.round(gdpUsd / 1_000_000),
      population: Math.round(byId[CORE_INDICATORS.population][tag]),
      raw,
      packed: Object.fromEntries(INDICATORS.map((i) => [i.key, i.pack(byId[i.id][tag])])),
    };
  }
  const snapshot = {
    schema: 2,
    source: 'World Bank Open Data API v2 (https://api.worldbank.org/v2/)',
    license: 'CC BY 4.0',
    year: YEAR,
    indicators: {
      population: CORE_INDICATORS.population,
      gdp: CORE_INDICATORS.gdp,
      ...Object.fromEntries(INDICATORS.map((i) => [i.key, i.id])),
    },
    conversions: {
      bps: 'percentage points × 100 (10,000 = 100%)',
      life_expectancy_centi_years: 'years × 100',
      gdp_per_capita_usd: 'current US$ rounded to integer',
      armed_forces_personnel: 'persons rounded to integer',
      energy_use_kg_oe_pc: 'kg of oil equivalent per capita rounded to integer',
      electricity_use_kwh_pc: 'kWh per capita rounded to integer',
      gdp_musd: 'current US$ rounded to integer millions',
    },
    retrieved: '2026-12-28',
    note: 'Raw World Bank values and deterministic pack conversions are retained per country; snapshot schema 2 supersedes the schema 1 population/GDP-only file.',
    countries,
  };
  await writeFile(snapshotPath, `${JSON.stringify(snapshot, null, 2)}\n`);
  return snapshot;
}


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

async function fetchTrendIndicator(indicator) {
  const tags = await loadTags();
  const codes = tags.join(';');
  const url = `https://api.worldbank.org/v2/country/${codes}/indicator/${indicator.id}?date=${TREND_START}:${YEAR}&format=json&per_page=1000`;
  const res = await fetch(url);
  if (!res.ok) throw new Error(`World Bank trends HTTP ${res.status} for ${indicator.id}`);
  const json = await res.json();
  if (!Array.isArray(json) || !Array.isArray(json[1])) throw new Error(`World Bank malformed trends response for ${indicator.id}`);
  const out = Object.fromEntries(tags.map((t) => [t, []]));
  for (const row of json[1]) {
    const tag = row.countryiso3code;
    if (!(tag in out) || row.value === null) continue;
    const year = Number(row.date);
    if (year < TREND_START || year > YEAR) continue;
    out[tag].push([year, indicator.pack(Number(row.value))]);
  }
  for (const tag of tags) out[tag].sort((a, b) => a[0] - b[0]);
  return out;
}

async function refreshTrends() {
  const tags = await loadTags();
  const results = await Promise.all(INDICATORS.map((i) => fetchTrendIndicator(i)));
  const byKey = Object.fromEntries(INDICATORS.map((i, idx) => [i.key, results[idx]]));
  const countries = {};
  for (const tag of tags) {
    countries[tag] = Object.fromEntries(INDICATORS.map((i) => [i.key, byKey[i.key][tag]]));
  }
  const doc = {
    schema: 1,
    source: 'World Bank Open Data API v2 (https://api.worldbank.org/v2/)',
    license: 'CC BY 4.0',
    years: Array.from({ length: YEAR - TREND_START + 1 }, (_, i) => TREND_START + i),
    indicators: Object.fromEntries(INDICATORS.map((i) => [i.key, i.id])),
    retrieved: '2026-12-28',
    note: 'Historical annual time series 1990–2000 in the same packed units as the 2000 indicators. Used for trend context charts only.',
    countries,
  };
  await mkdir(dirname(trendsPath), { recursive: true });
  await writeFile(trendsPath, `${JSON.stringify(doc)}\n`);
  return doc;
}

function verifyTrends(doc) {
  if (doc?.schema !== 1 || !doc.countries) throw new Error('trends snapshot missing schema/countries');
  const tags = Object.keys(doc.countries);
  if (tags.length !== 12) throw new Error(`trends snapshot has ${tags.length} countries`);
  for (const tag of tags) {
    for (const i of INDICATORS) {
      const series = doc.countries[tag]?.[i.key];
      if (!Array.isArray(series) || !series.some(([y]) => y === YEAR)) throw new Error(`trends snapshot missing ${tag}/${i.key}/${YEAR}`);
    }
  }
}

function parseSources(text) {
  const idx = text.indexOf('\nsources:\n');
  if (idx < 0) return null;
  const head = text.slice(0, idx);
  const block = text.slice(idx + '\nsources:\n'.length);
  const entries = [...block.matchAll(/^  - ref: "(.*)"\n    status: (\w+)\s*$/gm)].map((m) => ({ ref: m[1], status: m[2] }));
  return { head, entries };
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

function applyToYaml(text, tag, row) {
  const packed = row.packed ?? {};
  if (!row.raw || Object.keys(packed).length !== INDICATORS.length) {
    throw new Error(`${tag}: snapshot missing packed indicators; run --refresh`);
  }
  let out = text;
  // start block values
  out = out.replace(/(^start:\n(?:  [^\n]+\n)*?  population:) \d+/m, `$1 ${row.population}`);
  out = out.replace(/(^start:\n(?:  [^\n]+\n)*?  gdp_musd:) \d+/m, `$1 ${row.gdpMusd}`);
  // data_status values (between data_status and start)
  const statusIdx = out.indexOf('\ndata_status:\n');
  const startIdx = out.indexOf('\nstart:\n');
  if (statusIdx < 0 || startIdx < 0) throw new Error(`${tag}: missing data_status/start blocks`);
  let block = out.slice(statusIdx, startIdx);
  block = block.replace(/^  population: \w+$/m, '  population: verified');
  block = block.replace(/^  gdp_musd: \w+$/m, '  gdp_musd: verified');
  if (/^  indicators: \w+$/m.test(block)) block = block.replace(/^  indicators: \w+$/m, '  indicators: verified');
  else block = `${block.trimEnd()}\n  indicators: verified\n`;
  out = out.slice(0, statusIdx) + block + out.slice(startIdx);
  // indicators block before military (canonical: no blank line between party/region/indicator/military blocks)
  out = removeTopBlock(out, 'indicators');
  const indBlock = `indicators:\n${INDICATORS.map((i) => `  ${i.key}: ${packed[i.key]}`).join('\n')}\n`;
  out = insertBeforeTopBlock(out, 'military', indBlock);
  // sources: keep non-World-Bank/Census provenance, append verified World Bank API reference
  const parsed = parseSources(out);
  if (!parsed) throw new Error(`${tag}: missing sources block`);
  const kept = parsed.entries.filter((e) => !/World Bank|Rosstat|US Census Bureau/i.test(e.ref));
  kept.push({ ref: SOURCE_REF_INDICATORS(tag), status: 'verified' });
  return `${parsed.head}\nsources:\n${renderSources(kept)}\n`;
}

async function main() {
  let snapshot;
  if (refresh) {
    snapshot = await refreshSnapshot();
    console.log(`✓ refreshed World Bank snapshot (${Object.keys(snapshot.countries).length} countries × ${INDICATORS.length + 2} indicators)`);
    const trends = await refreshTrends();
    const points = Object.values(trends.countries).reduce((s, c) => s + Object.values(c).reduce((a, series) => a + series.length, 0), 0);
    console.log(`✓ refreshed World Bank trends 1990–${YEAR} (${points} annual observations)`);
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
  verifyTrends(JSON.parse(await readFile(trendsPath, 'utf8')));
  if (check) {
    if (drift.length > 0) {
      console.error(`✗ World Bank baseline drift for: ${drift.join(', ')} (run node web/scripts/campaign/import-worldbank.mjs)`);
      process.exit(1);
    }
    console.log(`✓ World Bank baseline matches snapshot for ${tags.length} countries`);
    console.log(`✓ World Bank trends 1990–${YEAR} snapshot verified`);
  } else {
    console.log(`✓ updated World Bank baseline values/sources/indicators for ${tags.length} countries`);
  }
}

main().catch((err) => { console.error(`✗ ${err.message}`); process.exit(1); });
