// Loads the editable YAML campaign pack in the UI thread (lazy `yaml` chunk, fetched at startup)
// and hands the JSON payload to the simulation worker, which passes it to the Rust engine. Editing
// any YAML file changes the game on the next load — no rebuild.

import { CHARACTERS } from '../campaign/roster';

let cache: Promise<string | null> | null = null;

export function loadCampaignPack(): Promise<string | null> {
  if (!cache) {
    cache = (async () => {
      try {
        const { parse } = await import('yaml');
        const base = new URL(import.meta.env.BASE_URL ?? './', window.location.href);
        const root = new URL('campaign/', base);
        const manifestResp = await fetch(new URL('manifest.yaml', root));
        if (!manifestResp.ok) throw new Error(`manifest.yaml HTTP ${manifestResp.status}`);
        const manifest = parse(await manifestResp.text());
        const files: Array<{ entry: string; data: unknown }> = [];
        for (const entry of manifest.load_order ?? []) {
          const resp = await fetch(new URL(entry, root));
          if (!resp.ok) throw new Error(`${entry} HTTP ${resp.status}`);
          files.push({ entry, data: parse(await resp.text()) });
        }
        // Roster characters ride with the pack envelope (not YAML files): the campaign engine
        // uses their traits for deterministic commander effects.
        const characters = CHARACTERS.map((c) => ({ id: c.id, tag: c.tag, role: c.role, traits: c.traits }));
        return JSON.stringify({ manifest, files, characters });
      } catch (err) {
        console.error('campaign pack load failed', err);
        return null;
      }
    })();
  }
  return cache;
}
