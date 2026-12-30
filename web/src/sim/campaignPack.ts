// Loads the editable YAML campaign pack in the UI thread (lazy `yaml` chunk, fetched at startup)
// and hands the JSON payload to the simulation worker, which passes it to the Rust engine. Editing
// any YAML file changes the game on the next load — no rebuild.
//
// Files are fetched and parsed in parallel (the manifest is the only sequential step), with real
// progress reported to the startup screen.

import { CHARACTERS } from '../campaign/roster';
import { dayOffsetFromEpoch } from '../campaign/dates';

export interface PackLoadProgress {
  phase: 'manifest' | 'files' | 'parse';
  loaded: number;
  total: number;
}

let cache: Promise<string> | null = null;
const listeners = new Set<(p: PackLoadProgress) => void>();

function emit(p: PackLoadProgress): void {
  for (const fn of listeners) {
    try { fn(p); } catch { /* progress reporting must never break loading */ }
  }
}

function loadBasePack(onProgress?: (p: PackLoadProgress) => void): Promise<string> {
  if (onProgress) {
    listeners.add(onProgress);
    const cleanup = () => listeners.delete(onProgress);
    if (!cache) {
      cache = buildPack().finally(cleanup);
    } else {
      // Already resolved/in-flight: clear this one-shot listener when it settles.
      void cache.then(cleanup, cleanup);
    }
    return cache;
  }
  if (!cache) cache = buildPack();
  return cache;
}

/** Load the campaign pack for a selected scenario start date. `onProgress` reports file load. */
export async function loadCampaignPack(
  onProgress?: (p: PackLoadProgress) => void,
  startDate?: string,
): Promise<string> {
  const raw = await loadBasePack(onProgress);
  if (!startDate) return raw;
  const parsed = JSON.parse(raw) as { start_date?: string; [key: string]: unknown };
  if (parsed.start_date === startDate) return raw;
  parsed.start_date = startDate;
  return JSON.stringify(parsed);
}

/** Day offset of a supported start date (used by the worker init message). */
export function startTickFor(startDate: string | undefined): number {
  return startDate ? dayOffsetFromEpoch(startDate) : 0;
}

async function buildPack(): Promise<string> {
  const { parse } = await import('yaml');
  const base = new URL(import.meta.env.BASE_URL ?? './', window.location.href);
  const root = new URL('campaign/', base);
  emit({ phase: 'manifest', loaded: 0, total: 1 });
  const manifestResp = await fetch(new URL('manifest.yaml', root));
  if (!manifestResp.ok) throw new Error(`campaign.loadFailed:manifest.yaml HTTP ${manifestResp.status}`);
  const manifest = parse(await manifestResp.text()) as { load_order?: string[]; start_date?: string };
  const entries = manifest.load_order ?? [];
  const total = entries.length;
  const files: Array<{ entry: string; data: unknown }> = new Array(total);
  let loaded = 0;
  emit({ phase: 'files', loaded: 0, total });
  await Promise.all(
    entries.map(async (entry, index) => {
      const resp = await fetch(new URL(entry, root));
      if (!resp.ok) throw new Error(`campaign.loadFailed:${entry} HTTP ${resp.status}`);
      const text = await resp.text();
      files[index] = { entry, data: parse(text) };
      loaded += 1;
      emit({ phase: 'files', loaded, total });
    }),
  );
  emit({ phase: 'parse', loaded: total, total });
  const characters = CHARACTERS.map((c) => ({ id: c.id, tag: c.tag, role: c.role, traits: c.traits }));
  const pack = JSON.stringify({ manifest, start_date: manifest.start_date, files, characters });
  emit({ phase: 'parse', loaded: total, total });
  listeners.clear();
  return pack;
}
