#!/usr/bin/env node
// Builds the original Redline character portrait collection.
//
// Pipeline:
//   1. Read the fictional roster from portrait-specs.mjs and build a consistent art-direction
//      prompt per character (template: head-and-shoulders, 4:5, painterly realism).
//   2. Fetch the master artwork from Pollinations.ai (FLUX) with a deterministic seed; cached
//      masters live in art/portraits/raw so reruns never re-request a finished portrait.
//   3. Crop the generator's bottom strip, normalise to 768x960, colour-grade, save the master
//      WebP under art/portraits/master/, then emit shipped responsive variants under
//      web/public/portraits/ (192x240, 96x120, 48x60 for everyone; 384x480 for leader/general).
//   4. Write web/src/campaign/roster.json (runtime game data) and a provenance manifest.
//
// Usage: node web/scripts/assets/build-portraits.mjs [--only id,id] [--force] [--concurrency 4]

import { createHash } from 'node:crypto';
import { mkdir, readFile, stat, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import sharp from 'sharp';
import { COUNTRIES, ROLE_KEYS } from './portrait-specs.mjs';
import { refreshPortraitManifest } from './refresh-portrait-manifest.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, '..', '..', '..');
const rawDir = join(repoRoot, 'art', 'portraits', 'raw');
const masterDir = join(repoRoot, 'art', 'portraits', 'master');
const pubDir = join(repoRoot, 'web', 'public', 'portraits');
const rosterPath = join(repoRoot, 'web', 'src', 'campaign', 'roster.json');
const manifestPath = join(repoRoot, 'art', 'portraits', 'portrait-manifest.json');

const args = process.argv.slice(2);
const onlyArg = args.includes('--only') ? args[args.indexOf('--only') + 1] : null;
const only = onlyArg ? new Set(onlyArg.split(',')) : null;
const force = args.includes('--force');
const paced = args.includes('--paced');
const rosterOnly = args.includes('--roster-only');
const concurrency = paced ? 1 : args.includes('--concurrency') ? Math.max(1, Number(args[args.indexOf('--concurrency') + 1]) || 4) : 4;
let nextSlotAt = 0;

const ART_DIRECTION = `ART DIRECTION
An exceptionally detailed, realistic digitally painted portrait with the refined craftsmanship of premium grand strategy game character artwork. Believable facial anatomy, distinctive facial features, natural skin texture, subtle age lines, individually rendered hair, expressive eyes and a psychologically convincing expression. The subject possesses authority, intelligence and a distinct political or military personality. Slight three-quarter view, shoulders visible, natural posture, eyes directed toward the viewer. Soft cinematic key light from the upper left, restrained rim lighting, subtle ambient shadows and warm natural skin tones. Deep desaturated charcoal and olive textured studio background. Sophisticated painterly realism with subtle visible brushwork, crisp facial details, softer clothing edges and atmospheric depth. Modern geopolitical setting, contemporary clothing appropriate to the character's position and nationality. Consistent portrait composition suitable for a collection of political and military characters. Vertical 4:5 composition. No text, no interface, no border, no watermark, no decorative frame, no typography, no exaggerated expression. Original fictional person; not a likeness of any real person or politician.`;

function seedOf(id) {
  const h = createHash('sha256').update(`redline-portrait-v1:${id}`).digest();
  return h.readUInt32BE(0) % 2_000_000_000;
}

function buildPrompt(entry) {
  return `Create a premium character portrait for REDLINE, a modern geopolitical grand strategy video game.

CHARACTER
Name: ${entry.name}
Country: ${entry.country}
Position: ${entry.title}
Age: ${entry.age}
Appearance: ${entry.appearance}
Personality: ${entry.personality}
Clothing: ${entry.clothing}

${ART_DIRECTION}`;
}

function buildRoster() {
  const out = [];
  COUNTRIES.forEach((country, slot) => {
    country.people.forEach((p, idx) => {
      const role = ROLE_KEYS[idx];
      const id = `${country.tag}-${role}`;
      const look = p.look;
      out.push({
        id,
        tag: country.tag,
        slot,
        role,
        name: p.name,
        title: p.title,
        age: p.age,
        sex: p.sex,
        country: country.name,
        demonym: country.demonym,
        traits: p.traits,
        stats: p.stats,
        key: role === 'leader' || role === 'general',
        portrait: id,
        appearance: look.appearance,
        personality: look.personality,
        clothing: look.clothing,
      });
    });
  });
  return out;
}

async function requestImage(entry, attempt = 0) {
  const prompt = buildPrompt(entry);
  const seed = seedOf(entry.id);
  const params = new URLSearchParams({
    width: '768',
    height: '960',
    seed: String(seed),
    model: 'flux',
    nologo: 'true',
    enhance: 'false',
    private: 'true',
  });
  const url = `https://image.pollinations.ai/prompt/${encodeURIComponent(prompt)}?${params.toString()}`;
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 150_000);
  try {
    if (paced) {
      const wait = nextSlotAt - Date.now();
      if (wait > 0) await new Promise((r) => setTimeout(r, wait));
    }
    const res = await fetch(url, { signal: ctrl.signal, headers: { accept: 'image/jpeg,image/webp,image/png' } });
    if (!res.ok) {
      const text = await res.text().catch(() => '');
      const retry = /Retry after (\d+)s/i.exec(text);
      if (res.status === 402 && retry && attempt < 12) {
        const wait = (Number(retry[1]) + 3) * 1000;
        nextSlotAt = 0;
        await new Promise((r) => setTimeout(r, wait));
        return requestImage(entry, attempt + 1);
      }
      throw new Error(`HTTP ${res.status}`);
    }
    const type = res.headers.get('content-type') || '';
    if (!type.startsWith('image/')) throw new Error(`unexpected content-type ${type}`);
    const buf = Buffer.from(await res.arrayBuffer());
    if (buf.length < 6000) throw new Error(`image too small (${buf.length} B)`);
    if (paced) nextSlotAt = Date.now() + 48_000;
    return { buf, prompt, seed, url };
  } catch (err) {
    if (attempt >= (paced ? 3 : 4)) throw err;
    const wait = paced ? 8000 : 2500 * (attempt + 1);
    await new Promise((r) => setTimeout(r, wait));
    return requestImage(entry, attempt + 1);
  } finally {
    clearTimeout(timer);
  }
}

async function processImage(entry, rawBuf) {
  // Remove the generator's bottom watermark strip and normalise to 4:5 (768x960).
  const meta = await sharp(rawBuf).metadata();
  const W = meta.width || 768;
  const H = meta.height || 960;
  const cropH = Math.max(100, Math.floor(H * 0.945));
  const base = sharp(rawBuf).extract({ left: 0, top: 0, width: W, height: cropH }).resize(768, 960, { fit: 'cover', position: 'centre' });
  const master = await base.clone().modulate({ saturation: 0.93, brightness: 0.98 }).sharpen({ sigma: 0.55 }).webp({ quality: 88, effort: 4 }).toFile(join(masterDir, `${entry.id}.webp`));
  // Shipped variants (lazy-loaded WebP).
  const src = sharp(rawBuf).extract({ left: 0, top: 0, width: W, height: cropH }).resize(768, 960, { fit: 'cover', position: 'centre' }).modulate({ saturation: 0.93, brightness: 0.98 }).sharpen({ sigma: 0.5 });
  await src.clone().resize(192, 240).webp({ quality: 80, effort: 4 }).toFile(join(pubDir, `${entry.id}-192.webp`));
  await src.clone().resize(96, 120).webp({ quality: 78, effort: 4 }).toFile(join(pubDir, `${entry.id}-96.webp`));
  await src.clone().resize(48, 60).webp({ quality: 76, effort: 4 }).toFile(join(pubDir, `${entry.id}-48.webp`));
  if (entry.key) {
    await src.clone().resize(384, 480).webp({ quality: 82, effort: 4 }).toFile(join(pubDir, `${entry.id}-384.webp`));
  }
  return { masterBytes: master.size, width: W, height: H };
}

async function sha256File(path) {
  try {
    return createHash('sha256').update(await readFile(path)).digest('hex');
  } catch {
    return null;
  }
}

async function main() {
  await Promise.all([mkdir(rawDir, { recursive: true }), mkdir(masterDir, { recursive: true }), mkdir(pubDir, { recursive: true }), mkdir(dirname(rosterPath), { recursive: true })]);
  const roster = buildRoster();
  const priority = { leader: 0, general: 1, finance: 2, foreign: 3, defence: 4, deputy: 5, opposition: 6 };
  const targets = roster.filter((r) => !only || only.has(r.id));
  if (paced) targets.sort((a, b) => (priority[a.role] - priority[b.role]) || (a.slot - b.slot));
  if (rosterOnly) {
    await writeFile(rosterPath, JSON.stringify({ schema: 1, collection: 'redline-portraits-v1', characters: roster }, null, 2) + '\n');
    console.log(`roster written: ${roster.length} characters -> ${rosterPath}`);
    return;
  }
  console.log(`portraits: ${targets.length} target(s), concurrency ${concurrency}${paced ? ' (paced 46s)' : ''}`);

  let done = 0;
  const manifest = [];
  const queue = [...targets];
  const runWorker = async () => {
    while (queue.length) {
      const entry = queue.shift();
      if (!entry) break;
      const rawPath = join(rawDir, `${entry.id}.${entry.srcExt || 'jpg'}`);
      const masterOk = await stat(join(masterDir, `${entry.id}.webp`)).then(() => true).catch(() => false);
      const varsOk = await stat(join(pubDir, `${entry.id}-48.webp`)).then(() => true).catch(() => false);
      let meta = { prompt: buildPrompt(entry), seed: seedOf(entry.id), url: `https://image.pollinations.ai/seed/${seedOf(entry.id)}`, model: 'flux' };
      try {
        let raw = null;
        try { raw = await readFile(rawPath); } catch { raw = null; }
        if (!raw) {
          // try cached alternate extensions
          for (const ext of ['jpg', 'png', 'webp', 'jpeg']) {
            try { raw = await readFile(join(rawDir, `${entry.id}.${ext}`)); break; } catch { /* next */ }
          }
        }
        const needFetch = !raw || force;
        if (needFetch) {
          const res = await requestImage(entry);
          raw = res.buf;
          meta = { prompt: res.prompt, seed: res.seed, url: res.url, model: 'flux' };
          await writeFile(rawPath, raw);
        } else {
          // Re-derive URL for the manifest deterministically.
          const prompt = buildPrompt(entry);
          const seed = seedOf(entry.id);
          const params = new URLSearchParams({ width: '768', height: '960', seed: String(seed), model: 'flux', nologo: 'true', enhance: 'false', private: 'true' });
          meta = { prompt, seed, url: `https://image.pollinations.ai/prompt/${encodeURIComponent(prompt)}?${params.toString()}`, model: 'flux' };
        }
        if (!masterOk || !varsOk || force) {
          await processImage(entry, raw);
        }
        await refreshPortraitManifest();
        done += 1;
        console.log(`[${done}/${targets.length}] ${entry.id} ok`);
        manifest.push({ id: entry.id, ...meta, sourceImageSha256: createHash('sha256').update(raw).digest('hex') });
      } catch (err) {
        console.error(`[fail] ${entry.id}: ${err instanceof Error ? err.message : String(err)}`);
        manifest.push({ id: entry.id, ...meta, error: err instanceof Error ? err.message : String(err) });
      }
    }
  };
  await Promise.all(Array.from({ length: concurrency }, () => runWorker()));

  if (!only) {
    // Write runtime roster (portraits + metadata).
    await writeFile(rosterPath, JSON.stringify({ schema: 1, collection: 'redline-portraits-v1', characters: roster }, null, 2) + '\n');
    const prev = await readFile(manifestPath, 'utf8').then((s) => JSON.parse(s)).catch(() => ({ entries: [] }));
    const byId = new Map((prev.entries || []).map((e) => [e.id, e]));
    for (const m of manifest) byId.set(m.id, m);
    const entries = roster.map((r) => byId.get(r.id)).filter(Boolean);
    await writeFile(manifestPath, JSON.stringify({
      schema: 1,
      collection: 'redline-portraits-v1',
      generator: 'Pollinations.ai image API (FLUX), deterministic seeds; masters cropped/normalised locally with sharp',
      licence: 'AI-generated original artwork created for this project from original prompts; fictional characters, not real persons.',
      variants: { master: '768x960 WebP (art/portraits/master)', key: '384x480', standard: ['192x240', '96x120', '48x60'] },
      entries,
    }, null, 2) + '\n');
  }
  const fails = manifest.filter((m) => m.error).length;
  console.log(`portraits done: ${done} ok, ${fails} failed`);
  if (fails > 0) process.exitCode = 1;
}

await main();
