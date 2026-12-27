#!/usr/bin/env node
// Downloads and pins every upstream source used by the Redline map/terrain/unit asset pipeline.
// Sources are cached under web/scripts/assets/.cache (gitignored); sha256 digests are pinned in
// web/scripts/assets/sources.lock.json. Usage:
//   node web/scripts/assets/fetch-sources.mjs            # verify + download missing
//   node web/scripts/assets/fetch-sources.mjs --relock   # rewrite the lock (only when updating sources)

import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile, stat } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const cache = join(here, '.cache');
const lockPath = join(here, 'sources.lock.json');
const relock = process.argv.includes('--relock');

const NE = 'https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson/';
const SOURCES = [
  { id: 'ne_50m_admin_0_countries', url: NE + 'ne_50m_admin_0_countries.geojson', file: 'ne_50m_admin_0_countries.geojson', license: 'Natural Earth public domain' },
  { id: 'ne_50m_admin_1_states_provinces', url: NE + 'ne_50m_admin_1_states_provinces.geojson', file: 'ne_50m_admin_1_states_provinces.geojson', license: 'Natural Earth public domain' },
  { id: 'ne_50m_populated_places_simple', url: NE + 'ne_50m_populated_places_simple.geojson', file: 'ne_50m_populated_places_simple.geojson', license: 'Natural Earth public domain' },
  { id: 'ne_50m_urban_areas', url: NE + 'ne_50m_urban_areas.geojson', file: 'ne_50m_urban_areas.geojson', license: 'Natural Earth public domain' },
  { id: 'ne_50m_rivers_lake_centerlines', url: NE + 'ne_50m_rivers_lake_centerlines.geojson', file: 'ne_50m_rivers_lake_centerlines.geojson', license: 'Natural Earth public domain' },
  { id: 'ne_50m_lakes', url: NE + 'ne_50m_lakes.geojson', file: 'ne_50m_lakes.geojson', license: 'Natural Earth public domain' },
  { id: 'ne_10m_ports', url: NE + 'ne_10m_ports.geojson', file: 'ne_10m_ports.geojson', license: 'Natural Earth public domain' },
  { id: 'ne_10m_airports', url: NE + 'ne_10m_airports.geojson', file: 'ne_10m_airports.geojson', license: 'Natural Earth public domain' },
  { id: 'ne_10m_geography_regions_points', url: NE + 'ne_10m_geography_regions_points.geojson', file: 'ne_10m_geography_regions_points.geojson', license: 'Natural Earth public domain' },
  { id: 'ne_50m_geography_marine_polys', url: NE + 'ne_50m_geography_marine_polys.geojson', file: 'ne_50m_geography_marine_polys.geojson', license: 'Natural Earth public domain' },
  { id: 'blue_marble_2048', url: 'https://raw.githubusercontent.com/mrdoob/three.js/dev/examples/textures/planets/earth_atmos_2048.jpg', file: 'earth_atmos_2048.jpg', license: 'NASA Visible Earth Blue Marble (public domain), mirrored by three.js (MIT)' },
];

const TERRARIUM = { z: 4, url: (x, y) => `https://s3.amazonaws.com/elevation-tiles-prod/terrarium/4/${x}/${y}.png`, license: 'Mapzen / AWS Open Data terrain tiles (SRTM, ETOPO1, GMTED2010 public-domain sources)' };

async function sha256(buf) {
  return createHash('sha256').update(buf).digest('hex');
}

async function fetchBuf(url) {
  let lastErr;
  for (let attempt = 0; attempt < 4; attempt += 1) {
    try {
      const res = await fetch(url, { signal: AbortSignal.timeout(90000) });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return Buffer.from(await res.arrayBuffer());
    } catch (err) {
      lastErr = err;
      await new Promise((r) => setTimeout(r, 400 * (attempt + 1)));
    }
  }
  throw new Error(`${url}: ${lastErr}`);
}

async function main() {
  await mkdir(cache, { recursive: true });
  let lock = {};
  if (!relock) {
    try { lock = JSON.parse(await readFile(lockPath, 'utf8')); } catch { lock = {}; }
  }
  const nextLock = { sources: {}, terrarium: {} };
  for (const s of SOURCES) {
    const path = join(cache, s.file);
    let buf;
    const cached = await readFile(path).catch(() => null);
    const want = lock.sources?.[s.id]?.sha256;
    if (cached && (relock || !want || (await sha256(cached)) === want)) {
      buf = cached;
    } else {
      process.stdout.write(`fetch ${s.id} ... `);
      buf = await fetchBuf(s.url);
      const got = await sha256(buf);
      if (!relock && want && got !== want) throw new Error(`${s.id}: sha256 mismatch ${got} != ${want}`);
      await writeFile(path, buf);
      console.log(`${buf.length} B`);
    }
    nextLock.sources[s.id] = { url: s.url, file: s.file, sha256: await sha256(buf), bytes: buf.length, license: s.license };
  }
  for (let x = 0; x < 16; x += 1) {
    for (let y = 0; y < 16; y += 1) {
      const name = `terrarium-4-${x}-${y}.png`;
      const path = join(cache, name);
      const want = lock.terrarium?.[`${x}/${y}`]?.sha256;
      let buf = await readFile(path).catch(() => null);
      if (!buf || (relock && false)) {
        buf = await fetchBuf(TERRARIUM.url(x, y));
        await writeFile(path, buf);
      }
      const got = await sha256(buf);
      if (!relock && want && got !== want) throw new Error(`${name}: sha256 mismatch ${got} != ${want}`);
      nextLock.terrarium[`${x}/${y}`] = { file: name, sha256: got, bytes: buf.length, license: TERRARIUM.license };
    }
  }
  nextLock.terrariumSource = TERRARIUM.url('{x}', '{y}');
  await writeFile(lockPath, JSON.stringify(nextLock, null, 2) + '\n');
  const count = Object.keys(nextLock.sources).length + Object.keys(nextLock.terrarium).length;
  console.log(`sources.lock.json: ${count} files pinned (${Object.keys(nextLock.sources).length} vector/image + ${Object.keys(nextLock.terrarium).length} terrain tiles)`);
}
await main();
