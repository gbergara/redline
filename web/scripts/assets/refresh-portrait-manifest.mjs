#!/usr/bin/env node
// Writes web/public/portraits/available.json from the portrait files currently on disk so the UI
// never requests an ungenerated asset (no 404 noise; graceful painted fallback until ready).
import { readdir, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
const here = dirname(fileURLToPath(import.meta.url));
const dir = join(here, '..', '..', 'public', 'portraits');
export async function refreshPortraitManifest() {
  const files = await readdir(dir).catch(() => []);
  const ids = new Set();
  const key = new Set();
  for (const f of files) {
    let m = /^(.*)-192\.webp$/.exec(f);
    if (m) ids.add(m[1]);
    m = /^(.*)-384\.webp$/.exec(f);
    if (m) key.add(m[1]);
  }
  const out = { ids: [...ids].sort(), key: [...key].sort() };
  await writeFile(join(dir, 'available.json'), JSON.stringify(out) + '\n');
  return out;
}
if (process.argv[1] && process.argv[1].endsWith('refresh-portrait-manifest.mjs')) {
  const out = await refreshPortraitManifest();
  console.log(`portrait manifest: ${out.ids.length} ids, ${out.key.length} key portraits`);
}
