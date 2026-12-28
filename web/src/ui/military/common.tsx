// Shared military-overhaul presentation helpers: equipment artwork mapping, branch emblems,
// formation glyphs, cached local UI state and small visual primitives. All views are driven by
// the simulation-owned projection; cached state holds only unsaved view/editor drafts.

import { useCallback, useState, type ReactNode } from 'react';
import type { CampaignCatalog, CampaignProjection, CountrySystemsView, UnitTypeView } from '../../campaign/systems/types';
import type { Projection } from '../../sim/types';
import type { CampaignStore } from '../../campaign/store';

export type MilSection =
  | 'overview' | 'army' | 'navy' | 'air' | 'equipment'
  | 'templates' | 'production' | 'logistics' | 'commanders' | 'doctrine';

export const MIL_SECTIONS: MilSection[] = [
  'overview', 'army', 'navy', 'air', 'equipment',
  'templates', 'production', 'logistics', 'commanders', 'doctrine',
];

export const ART_KEYS = ['mbt', 'ifv', 'spg', 'mlrs', 'sam', 'truck', 'rifle', 'fighter', 'heli', 'frigate', 'carrier', 'submarine'] as const;
export type ArtKey = (typeof ART_KEYS)[number];

export interface MilEnv {
  tag: string;
  view: CountrySystemsView;
  cat: CampaignCatalog;
  camp: CampaignProjection;
  projection: Projection;
  store: CampaignStore;
  goto: (section: MilSection, opts?: { designId?: string; templateId?: string; category?: string; armory?: boolean }) => void;
  openOob: () => void;
  close: () => void;
  i18nT: (k: string) => string;
}

export interface ArtManifestEntry {
  key: ArtKey;
  family: 'ground' | 'air' | 'naval';
  labelKey: string;
  categories: string[];
  branch: 'army' | 'navy' | 'air';
}

/** Art manifest connecting simulation equipment families/categories to rendered Blender assets. */
export const EQUIPMENT_ART: Record<ArtKey, ArtManifestEntry> = {
  mbt: { key: 'mbt', family: 'ground', labelKey: 'equipment.category.mbt', categories: ['equipment.mbt'], branch: 'army' },
  ifv: { key: 'ifv', family: 'ground', labelKey: 'equipment.category.ifv', categories: ['equipment.ifv', 'equipment.apc'], branch: 'army' },
  rifle: { key: 'rifle', family: 'ground', labelKey: 'equipment.category.rifle', categories: ['equipment.rifle'], branch: 'army' },
  spg: { key: 'spg', family: 'ground', labelKey: 'equipment.category.spg', categories: ['equipment.spg'], branch: 'army' },
  mlrs: { key: 'mlrs', family: 'ground', labelKey: 'equipment.category.mlrs', categories: ['equipment.mlrs'], branch: 'army' },
  sam: { key: 'sam', family: 'ground', labelKey: 'equipment.category.sam', categories: ['equipment.sam'], branch: 'army' },
  truck: { key: 'truck', family: 'ground', labelKey: 'equipment.category.truck', categories: ['equipment.truck'], branch: 'army' },
  fighter: { key: 'fighter', family: 'air', labelKey: 'equipment.category.fighter', categories: ['equipment.fighter'], branch: 'air' },
  heli: { key: 'heli', family: 'air', labelKey: 'equipment.category.helicopter', categories: ['equipment.helicopter'], branch: 'air' },
  frigate: { key: 'frigate', family: 'naval', labelKey: 'equipment.category.frigate', categories: ['equipment.frigate'], branch: 'navy' },
  carrier: { key: 'carrier', family: 'naval', labelKey: 'equipment.category.carrier', categories: ['equipment.carrier'], branch: 'navy' },
  submarine: { key: 'submarine', family: 'naval', labelKey: 'equipment.category.submarine', categories: ['equipment.submarine'], branch: 'navy' },
};

export function artKeyForCategory(category: string | undefined | null): ArtKey {
  if (!category) return 'truck';
  for (const entry of Object.values(EQUIPMENT_ART)) if (entry.categories.includes(category)) return entry.key;
  if (category.includes('fighter')) return 'fighter';
  if (category.includes('heli')) return 'heli';
  if (category.includes('carrier')) return 'carrier';
  if (category.includes('submarine')) return 'submarine';
  if (category.includes('frigate')) return 'frigate';
  if (category.includes('sam')) return 'sam';
  if (category.includes('mlrs')) return 'mlrs';
  if (category.includes('spg')) return 'spg';
  if (category.includes('mbt') || category.includes('armor')) return 'mbt';
  if (category.includes('rifle')) return 'rifle';
  if (category.includes('apc') || category.includes('ifv')) return 'ifv';
  return 'truck';
}

export function branchForCategory(category: string | undefined | null): 'army' | 'navy' | 'air' {
  if (!category) return 'army';
  if (category.includes('fighter') || category.includes('helicopter')) return 'air';
  if (category.includes('frigate') || category.includes('carrier') || category.includes('submarine')) return 'navy';
  return 'army';
}

export function artUrl(key: ArtKey): string {
  const base = import.meta.env.BASE_URL || './';
  return new URL(`${base}assets/military/${key}.webp`, document.baseURI).href;
}

const cache = new Map<string, unknown>();
export function clearMilCache(): void { cache.clear(); }
export function useCachedState<T>(key: string, init: () => T): [T, (next: T | ((prev: T) => T)) => void] {
  const [value, setValue] = useState<T>(() => {
    if (cache.has(key)) return cache.get(key) as T;
    const first = init();
    cache.set(key, first);
    return first;
  });
  const update = useCallback((next: T | ((prev: T) => T)) => {
    setValue((prev) => {
      const resolved = typeof next === 'function' ? (next as (p: T) => T)(prev) : next;
      cache.set(key, resolved);
      return resolved;
    });
  }, [key]);
  return [value, update];
}

export function EquipmentArt(props: {
  category?: string | null;
  artKey?: ArtKey;
  className?: string;
  alt?: string;
  overlay?: ReactNode;
  technical?: boolean;
}) {
  const key = props.artKey ?? artKeyForCategory(props.category);
  return (
    <div className={`mil-art mil-art-${key} ${props.technical === false ? '' : 'mil-art-grid'} ${props.className ?? ''}`} data-art={key} data-testid="equipment-art">
      <div className="mil-art-glow" aria-hidden="true" />
      <img src={artUrl(key)} alt={props.alt ?? ''} draggable={false} />
      {props.overlay}
    </div>
  );
}

export function BranchEmblem(props: { branch: 'army' | 'navy' | 'air'; size?: number }) {
  const s = props.size ?? 44;
  if (props.branch === 'army') {
    return (
      <svg className="mil-emblem emblem-army" viewBox="0 0 64 64" width={s} height={s} aria-hidden="true">
        <path d="M32 4 L54 12 V30 C54 44 45 54 32 60 C19 54 10 44 10 30 V12 Z" fill="rgba(92,104,66,.25)" stroke="currentColor" strokeWidth="2" />
        <path d="M18 26 H46 M18 38 H46 M24 18 V46 M40 18 V46" stroke="currentColor" strokeWidth="2.4" opacity=".85" />
        <ellipse cx="32" cy="32" rx="13" ry="8" fill="none" stroke="currentColor" strokeWidth="2.6" />
        <path d="M28 14 l4 -7 4 7" fill="currentColor" />
      </svg>
    );
  }
  if (props.branch === 'navy') {
    return (
      <svg className="mil-emblem emblem-navy" viewBox="0 0 64 64" width={s} height={s} aria-hidden="true">
        <circle cx="32" cy="32" r="26" fill="rgba(54,88,112,.22)" stroke="currentColor" strokeWidth="2" />
        <path d="M32 10 V44 M24 20 H40" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" />
        <path d="M22 26 C22 36 26 42 32 44 C38 42 42 36 42 26" fill="none" stroke="currentColor" strokeWidth="2.2" />
        <path d="M14 48 C20 44 26 44 32 48 C38 52 44 52 50 48" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" />
        <circle cx="32" cy="14" r="2.4" fill="currentColor" />
      </svg>
    );
  }
  return (
    <svg className="mil-emblem emblem-air" viewBox="0 0 64 64" width={s} height={s} aria-hidden="true">
      <circle cx="32" cy="32" r="26" fill="rgba(96,120,140,.22)" stroke="currentColor" strokeWidth="2" />
      <path d="M32 8 L36 26 L56 34 L56 38 L36 36 L34 50 L40 56 L40 58 L32 55 L24 58 L24 56 L30 50 L28 36 L8 38 L8 34 L28 26 Z" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinejoin="round" />
      <path d="M32 12 V28" stroke="currentColor" strokeWidth="2" />
    </svg>
  );
}

/** Original geometric formation glyph for a component type. */
export function FormationGlyph(props: { unitType: string; size?: number }) {
  const s = props.size ?? 54;
  const u = props.unitType.toLowerCase();
  const stroke = 'currentColor';
  let body: ReactNode;
  if (u.includes('armor') || u.includes('armour') || u.includes('tank')) {
    body = <><ellipse cx="32" cy="32" rx="17" ry="9" fill="none" stroke={stroke} strokeWidth="3" /><path d="M20 24 H44 M28 16 H36" stroke={stroke} strokeWidth="2.4" /></>;
  } else if (u.includes('mechanized') || u.includes('mech')) {
    body = <><ellipse cx="32" cy="32" rx="17" ry="9" fill="none" stroke={stroke} strokeWidth="3" /><path d="M18 18 L46 46 M46 18 L18 46" stroke={stroke} strokeWidth="2.2" /><circle cx="32" cy="32" r="3" fill={stroke} /></>;
  } else if (u.includes('motor') || u.includes('truck')) {
    body = <><path d="M14 40 L50 40 M20 22 L44 22 M22 22 L16 40 M42 22 L48 40" stroke={stroke} strokeWidth="2.4" fill="none" /><circle cx="22" cy="42" r="3" fill="none" stroke={stroke} strokeWidth="2" /><circle cx="42" cy="42" r="3" fill="none" stroke={stroke} strokeWidth="2" /></>;
  } else if (u.includes('artillery') || u.includes('spg')) {
    body = <><circle cx="32" cy="34" r="11" fill="none" stroke={stroke} strokeWidth="3" /><path d="M32 23 L46 12 M26 40 L38 28" stroke={stroke} strokeWidth="2.4" /></>;
  } else if (u.includes('air_defense') || u.includes('air defense') || u.includes('sam')) {
    body = <><path d="M12 44 L32 14 L52 44" fill="none" stroke={stroke} strokeWidth="3" /><path d="M24 30 L40 30 M32 14 V44" stroke={stroke} strokeWidth="2.2" /></>;
  } else if (u.includes('engineer')) {
    body = <><path d="M12 44 H52 M18 44 V20 H34 V44 M34 28 H48 V44" fill="none" stroke={stroke} strokeWidth="2.6" /><path d="M24 28 H30 M24 34 H30" stroke={stroke} strokeWidth="2" /></>;
  } else if (u.includes('logistic')) {
    body = <><rect x="16" y="22" width="32" height="22" rx="2" fill="none" stroke={stroke} strokeWidth="3" /><path d="M16 30 H48 M32 22 V44" stroke={stroke} strokeWidth="2.2" /></>;
  } else if (u.includes('recon')) {
    body = <><path d="M12 40 L52 20 M12 24 L52 42" stroke={stroke} strokeWidth="3" /><circle cx="32" cy="32" r="8" fill="none" stroke={stroke} strokeWidth="2.2" /></>;
  } else if (u.includes('fighter')) {
    body = <><path d="M32 10 L38 28 L56 34 V38 L38 36 L36 50 L42 56 H22 L28 50 L26 36 L8 38 V34 L26 28 Z" fill="none" stroke={stroke} strokeWidth="2.4" strokeLinejoin="round" /></>;
  } else if (u.includes('heli')) {
    body = <><path d="M10 24 H54 M32 24 V36 M22 36 L42 36 L46 44 L36 46 L28 42 L18 46 Z" fill="none" stroke={stroke} strokeWidth="2.6" strokeLinejoin="round" /><path d="M48 38 L56 32 L58 38" fill="none" stroke={stroke} strokeWidth="2.2" /></>;
  } else if (u.includes('naval') || u.includes('frigate')) {
    body = <><path d="M10 38 H54 L48 48 H16 Z" fill="none" stroke={stroke} strokeWidth="2.8" strokeLinejoin="round" /><path d="M24 38 V24 H38 V38 M38 28 H46 V38" fill="none" stroke={stroke} strokeWidth="2.4" /></>;
  } else {
    body = <><path d="M14 16 L50 48 M50 16 L14 48" stroke={stroke} strokeWidth="3" /><rect x="14" y="16" width="36" height="32" rx="2" fill="none" stroke={stroke} strokeWidth="2.2" /></>;
  }
  return (
    <svg className="mil-unit-glyph" viewBox="0 0 64 64" width={s} height={s} aria-hidden="true">
      <rect x="2.5" y="2.5" width="59" height="59" rx="5" fill="rgba(8,12,16,.42)" stroke="rgba(215,178,108,.26)" strokeWidth="1.2" />
      {body}
    </svg>
  );
}

export function StatBar(props: { value: number; max?: number; tone?: string }) {
  const pct = Math.max(0, Math.min(100, (props.value / (props.max ?? 100)) * 100));
  return (
    <span className={`mil-bar ${props.tone ?? ''}`} aria-hidden="true">
      <i style={{ width: `${pct}%` }} />
    </span>
  );
}

export function formatSigned(v: number): string {
  return v > 0 ? `+${v}` : `${v}`;
}

export interface TemplatePreview {
  personnel: number;
  equipment: Record<string, number>;
  fuel: number;
  supply: number;
  training: number;
  baseCost: number;
  attack: number;
  defense: number;
  breakthrough: number;
  speed: number;
  mode: string;
  components: number;
}

/** Client preview mirror of Rust `force::compute_totals` for unsaved template drafts. */
export function computeTemplatePreview(unitTypes: Record<string, UnitTypeView>, components: Array<{ type: string; count: number }>): TemplatePreview {
  const out: TemplatePreview = { personnel: 0, equipment: {}, fuel: 0, supply: 0, training: 0, baseCost: 0, attack: 0, defense: 0, breakthrough: 0, speed: Number.MAX_SAFE_INTEGER, mode: 'light', components: 0 };
  const modes: string[] = [];
  for (const comp of components) {
    const ut = unitTypes[comp.type];
    if (!ut || comp.count <= 0) continue;
    const n = comp.count;
    out.personnel += ut.personnel * n;
    out.fuel += ut.fuelLitresPerDay * n;
    out.supply += ut.supplyTonsPerDay * n;
    out.training = Math.max(out.training, ut.trainingDays);
    out.baseCost += ut.baseCostCents * n;
    out.attack += ut.combat.attack * n;
    out.defense += ut.combat.defense * n;
    out.breakthrough += ut.combat.breakthrough * n;
    out.speed = Math.min(out.speed, ut.mobility.speedKmh);
    modes.push(ut.mobility.mode);
    for (const e of ut.equipment) out.equipment[e.category] = (out.equipment[e.category] ?? 0) + e.count * n;
    out.components += 1;
  }
  if (!Number.isFinite(out.speed)) out.speed = 0;
  for (const m of ['naval', 'air', 'tracked', 'wheeled']) {
    if (modes.includes(m)) { out.mode = m; break; }
  }
  return out;
}
