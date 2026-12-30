#!/usr/bin/env node
// Convert the YAML campaign pack into the JSON payload the Rust engine consumes:
//   { "manifest": {...}, "files": [ { "entry": "equipment/ground.yaml", "data": {...} } ] }
// Runtime: the simulation worker performs the same conversion in the browser (see sim.worker.js),
// so editing YAML changes the game without a rebuild. Tests/CLI use this script:
//   node web/scripts/campaign/pack-json.mjs [--root DIR] [--out FILE]

import { readFile, writeFile } from 'node:fs/promises';
import { join, resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parse } from 'yaml';

const here = dirname(fileURLToPath(import.meta.url));
const webRoot = resolve(here, '..', '..');
export const DEFAULT_ROOT = join(webRoot, 'public', 'campaign');

export async function packJson(root = DEFAULT_ROOT, startDate = null) {
  const manifest = parse(await readFile(join(root, 'manifest.yaml'), 'utf8'));
  const files = [];
  for (const entry of manifest.load_order ?? []) {
    const text = await readFile(join(root, entry), 'utf8');
    files.push({ entry, data: parse(text) });
  }
  // Roster characters ride with the pack envelope (not YAML files): the campaign engine uses
  // their traits for deterministic commander effects (movement speed; appointments in C3b).
  const roster = JSON.parse(await readFile(join(webRoot, 'src', 'campaign', 'roster.json'), 'utf8'));
  const leaders = JSON.parse(await readFile(join(webRoot, 'src', 'campaign', 'world-leaders.json'), 'utf8'));
  const characters = [...(roster.characters ?? []), ...(leaders.characters ?? [])].map((c) => ({
    id: c.id, tag: c.tag, role: c.role, traits: c.traits ?? [],
  }));
  return { manifest, start_date: startDate ?? manifest.start_date, files, characters };
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const args = process.argv.slice(2);
  const ri = args.indexOf('--root');
  const root = ri >= 0 ? resolve(args[ri + 1]) : DEFAULT_ROOT;
  const oi = args.indexOf('--out');
  const si = args.indexOf('--start');
  const startDate = si >= 0 ? args[si + 1] : null;
  const json = JSON.stringify(await packJson(root, startDate));
  if (oi >= 0) {
    await writeFile(resolve(args[oi + 1]), json);
    console.error(`wrote ${args[oi + 1]} (${json.length} bytes)`);
  } else {
    process.stdout.write(json);
  }
}
