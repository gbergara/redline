import { useEffect, useState } from 'react';
import { loadWorld } from './assets';
import type { WorldData } from './types';

let cached: WorldData | null = null;

export function useWorldData(): WorldData | null {
  const [world, setWorld] = useState<WorldData | null>(cached);
  useEffect(() => {
    if (cached) return undefined;
    let alive = true;
    void loadWorld().then((w) => {
      cached = w;
      if (alive) setWorld(w);
    }).catch(() => undefined);
    return () => { alive = false; };
  }, []);
  return world;
}
