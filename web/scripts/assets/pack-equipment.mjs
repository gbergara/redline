#!/usr/bin/env node
// Pack high-resolution equipment hero renders into runtime WebP assets and an art manifest.
// Usage: node web/scripts/assets/pack-equipment.mjs [--src DIR] [--out DIR] [--quality 82]
import { readFile, writeFile, mkdir, stat } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import sharp from 'sharp';

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, '..', '..', '..');
const args = process.argv.slice(2);
function arg(name, def) {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : def;
}
const srcDir = resolve(arg('--src', join(ROOT, 'art', 'military', 'renders')));
const outDir = resolve(arg('--out', join(ROOT, 'web', 'public', 'assets', 'military')));
const quality = Number(arg('--quality', '82'));

const TYPES = [
  { key: 'mbt', family: 'ground', label: 'Main Battle Tank', categories: ['equipment.mbt'], branch: 'army' },
  { key: 'ifv', family: 'ground', label: 'Infantry Fighting Vehicle', categories: ['equipment.ifv', 'equipment.apc'], branch: 'army' },
  { key: 'spg', family: 'ground', label: 'Self-Propelled Artillery', categories: ['equipment.spg', 'equipment.mlrs'], branch: 'army' },
  { key: 'mlrs', family: 'ground', label: 'Rocket Artillery', categories: [], branch: 'army' },
  { key: 'sam', family: 'ground', label: 'Mobile Air Defence', categories: ['equipment.sam'], branch: 'army' },
  { key: 'truck', family: 'ground', label: 'Logistics Truck', categories: ['equipment.truck'], branch: 'army' },
  { key: 'fighter', family: 'air', label: 'Multirole Fighter', categories: ['equipment.fighter'], branch: 'air' },
  { key: 'heli', family: 'air', label: 'Attack Helicopter', categories: ['equipment.helicopter'], branch: 'air' },
  { key: 'frigate', family: 'naval', label: 'Guided-Missile Frigate', categories: ['equipment.frigate'], branch: 'navy' },
  { key: 'carrier', family: 'naval', label: 'Aircraft Carrier', categories: ['equipment.carrier'], branch: 'navy' },
  { key: 'submarine', family: 'naval', label: 'Attack Submarine', categories: ['equipment.submarine'], branch: 'navy' },
  { key: 'rifle', family: 'ground', label: 'Infantry Weapons & Supplies', categories: ['equipment.rifle'], branch: 'army' },
];

await mkdir(outDir, { recursive: true });
const manifest = { schema: 1, source: 'procedural Blender renders (render-equipment.py + render-units.py models)', types: {} };
let total = 0;
for (const t of TYPES) {
  const src = join(srcDir, `${t.key}.png`);
  if (!existsSync(src)) { console.error(`missing ${src}`); process.exitCode = 1; continue; }
  const out = join(outDir, `${t.key}.webp`);
  await sharp(src)
    .resize({ width: 1024, height: 576, fit: 'contain', background: { r: 0, g: 0, b: 0, alpha: 0 } })
    .webp({ quality, alphaQuality: 90, effort: 6 })
    .toFile(out);
  const meta = await stat(out);
  total += meta.size;
  manifest.types[t.key] = { file: `${t.key}.webp`, family: t.family, label: t.label, branch: t.branch, categories: t.categories, width: 1024, height: 576 };
  console.log(`✓ ${t.key}.webp ${(meta.size / 1024).toFixed(1)} KiB`);
}
await writeFile(join(outDir, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
console.log(`packed ${Object.keys(manifest.types).length} equipment renders (${(total / 1024).toFixed(1)} KiB)`);
