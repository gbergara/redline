// Campaign view helpers only. All campaign state (map forces, plans, construction, dispatches,
// appointments, modifiers) is owned by the Rust campaign engine (`crates/redline-campaign`)
// and rendered from `projection.campaign`.

import type { UnitKind } from './types';

export const UNIT_LABEL_KEYS: Record<UnitKind, string> = {
  mbt: 'gallery.unit.mbt',
  ifv: 'gallery.unit.ifv',
  spg: 'gallery.unit.spg',
  mlrs: 'gallery.unit.mlrs',
  sam: 'gallery.unit.sam',
  truck: 'gallery.unit.truck',
  fighter: 'gallery.unit.fighter',
  heli: 'gallery.unit.heli',
  frigate: 'gallery.unit.frigate',
  carrier: 'gallery.unit.carrier',
  submarine: 'gallery.unit.submarine',
};

export const UNIT_SHORT_KEYS: Record<UnitKind, string> = {
  mbt: 'unit.short.mbt',
  ifv: 'unit.short.ifv',
  spg: 'unit.short.spg',
  mlrs: 'unit.short.mlrs',
  sam: 'unit.short.sam',
  truck: 'unit.short.truck',
  fighter: 'unit.short.fighter',
  heli: 'unit.short.heli',
  frigate: 'unit.short.frigate',
  carrier: 'unit.short.carrier',
  submarine: 'unit.short.submarine',
};

export const UNIT_AIR: UnitKind[] = ['fighter', 'heli'];
export const UNIT_NAVAL: UnitKind[] = ['frigate', 'carrier', 'submarine'];
