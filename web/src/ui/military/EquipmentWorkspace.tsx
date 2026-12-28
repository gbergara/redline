// Full-scale military equipment workspace: interactive equipment designer (catalogue, large
// rendered art with module hotspots and live statistics) and national armory (inventory,
// assignments, shortages and management actions). All mutations are simulation commands.

import { useEffect, useMemo, useState } from 'react';
import { useI18n } from '../../i18n';
import type { DesignerView, DesignView, EquipmentView, ModuleView, PlatformView } from '../../campaign/systems/types';
import {
  branchForCategory, EquipmentArt, formatSigned, StatBar, useCachedState, type MilEnv,
} from './common';
import { Flag } from '../Flag';

interface EquipDraft {
  designerId: string;
  platformId: string;
  category: string;
  modules: Record<string, string>;
  label: string;
  baseDesignId: string | null;
}
interface Issue { key: string; vars?: Record<string, string | number> }
interface EquipCache {
  draft: EquipDraft;
  past: EquipDraft[];
  future: EquipDraft[];
  selectedSlot: string;
  compareId: string;
  showCompare: boolean;
  categoryFilter: 'all' | 'ground' | 'air' | 'naval';
  search: string;
  selectedModelId: string;
}
interface Preview {
  stats: Record<string, number>;
  costCents: number;
  upkeepCentsPerDay: number;
  buildDays: number;
  weight: number;
  maxWeight: number;
  issues: Issue[];
}

const STAT_ORDER = ['firepower', 'protection', 'mobility', 'reliability', 'speed', 'range', 'detection', 'payload', 'maintenance', 'supply_demand', 'survivability', 'displacement', 'endurance', 'aviation', 'lift'];

function findPlatform(cat: MilEnv['cat'], platformId: string): { designer: DesignerView; platform: PlatformView } | null {
  for (const designer of cat.designers) {
    const platform = designer.platforms.find((p) => p.id === platformId);
    if (platform) return { designer, platform };
  }
  return null;
}

function moduleIndex(cat: MilEnv['cat']): Record<string, ModuleView> {
  const out: Record<string, ModuleView> = {};
  for (const dc of cat.designerCategories) for (const m of dc.modules) out[m.id] = m;
  return out;
}

function baselineModules(platform: PlatformView, view: MilEnv['view'], today: string, mods: Record<string, ModuleView>): Record<string, string> {
  const out: Record<string, string> = {};
  let remaining = platform.maxWeight;
  for (const slot of platform.slots) {
    const options = platform.allowedModules.filter((id) => {
      const m = mods[id];
      return m?.slot === slot && !(m.requiresTech && !view.techs.includes(m.requiresTech)) && (m.availableFrom ?? '') <= today;
    });
    // Choose the first compatible option that fits the weight budget; leave the slot empty
    // rather than start a platform over its weight limit.
    const pick = options.find((id) => mods[id].weight <= remaining);
    if (pick) {
      out[slot] = pick;
      remaining -= mods[pick].weight;
    }
  }
  return out;
}

function makeDraft(env: MilEnv, mods: Record<string, ModuleView>, designer: DesignerView, platform: PlatformView): EquipDraft {
  return {
    designerId: designer.id,
    platformId: platform.id,
    category: designer.category,
    modules: baselineModules(platform, env.view, env.camp.today ?? '2000-01-01', mods),
    label: '',
    baseDesignId: null,
  };
}

function initEquip(env: MilEnv): EquipCache {
  const mods = moduleIndex(env.cat);
  const owned = env.cat.designers.filter((d) => env.view.designers.includes(d.id)).sort((a, b) => a.id.localeCompare(b.id));
  let designer = owned[0] ?? env.cat.designers[0];
  let platform = designer?.platforms[0];
  if (!designer || !platform) {
    designer = { id: '', nameKey: '', country: env.tag, category: '', requiresTech: null, capacity: 0, platforms: [] };
    platform = { id: '', nameKey: '', baseModel: '', maxWeight: 10, baseStats: {}, slots: [], allowedModules: [] };
  }
  const draft = makeDraft(env, mods, designer, platform);
  return {
    draft, past: [], future: [], selectedSlot: platform.slots[0] ?? '', compareId: '', showCompare: false,
    categoryFilter: 'all', search: '', selectedModelId: '',
  };
}

function previewDraft(env: MilEnv, draft: EquipDraft, platform: PlatformView, mods: Record<string, ModuleView>): Preview {
  const stats: Record<string, number> = {};
  for (const [k, v] of Object.entries(platform.baseStats)) {
    if (!k.endsWith('_cents') && !k.endsWith('_days')) stats[k] = v;
  }
  let costPct = 0, upkeepPct = 0, buildPct = 0, weight = 0;
  const issues: Issue[] = [];
  const today = env.camp.today ?? '2000-01-01';
  for (const [slot, mid] of Object.entries(draft.modules)) {
    if (!mid) continue;
    const m = mods[mid];
    if (!m || m.slot !== slot || !platform.allowedModules.includes(mid)) {
      issues.push({ key: 'mil.equipment.incompatible' });
      continue;
    }
    if (m.requiresTech && !env.view.techs.includes(m.requiresTech)) issues.push({ key: 'mil.equipment.techMissing', vars: { tech: m.requiresTech } });
    if ((m.availableFrom ?? '') > today) issues.push({ key: 'mil.equipment.notAvailable', vars: { date: m.availableFrom ?? '' } });
    weight += m.weight;
    for (const [k, v] of Object.entries(m.effects)) {
      if (k === 'cost_pct') costPct += v;
      else if (k === 'upkeep_pct') upkeepPct += v;
      else if (k === 'build_pct') buildPct += v;
      else if (k in stats) stats[k] += v;
    }
  }
  if (weight > platform.maxWeight) issues.push({ key: 'mil.equipment.weightExceeded', vars: { weight, max: platform.maxWeight } });
  const baseCost = platform.baseStats.cost_cents ?? 0;
  const baseUpkeep = platform.baseStats.upkeep_cents_per_day ?? 0;
  const baseBuild = platform.baseStats.build_days ?? 1;
  return {
    stats,
    costCents: Math.max(0, Math.round((baseCost * (10000 + costPct * 100)) / 10000)),
    upkeepCentsPerDay: Math.max(0, Math.round((baseUpkeep * (10000 + upkeepPct * 100)) / 10000)),
    buildDays: Math.max(1, Math.round((baseBuild * (10000 + buildPct * 100)) / 10000)),
    weight, maxWeight: platform.maxWeight, issues,
  };
}

function effectLabel(k: string): string {
  if (k === 'cost_pct') return 'design.cost';
  if (k === 'upkeep_pct') return 'design.upkeep';
  if (k === 'build_pct') return 'design.build';
  return `design.stat.${k}`;
}

export function EquipmentWorkspace(props: { env: MilEnv; mode: 'designer' | 'armory'; onMode: (m: 'designer' | 'armory') => void; presetCategory?: string }) {
  const { env, mode, onMode, presetCategory } = props;
  const { t, num, money } = useI18n();
  const cat = env.cat;
  const view = env.view;
  const mods = useMemo(() => moduleIndex(cat), [cat]);
  const [cache, setCache] = useCachedState<EquipCache>(`${env.tag}:equipment`, () => initEquip(env));
  const [status, setStatus] = useState('');
  const [armoryFilter, setArmoryFilter] = useState<'all' | 'ground' | 'air' | 'naval'>('all');
  const [armorySearch, setArmorySearch] = useState('');
  const [armoryCat, setArmoryCat] = useState<string>(presetCategory ?? '');
  useEffect(() => { setArmoryCat(presetCategory ?? ''); }, [presetCategory]);

  const found = findPlatform(cat, cache.draft.platformId);
  const platform = found?.platform;
  const designer = found?.designer;
  const draft = cache.draft;
  const preview = platform ? previewDraft(env, draft, platform, mods) : null;
  const baseEquip = platform ? cat.equipment[platform.baseModel] : undefined;
  const platformCategory = designer?.category ?? draft.category ?? '';
  const selectedSlot = cache.selectedSlot || platform?.slots[0] || '';
  const selectedModule = draft.modules[selectedSlot] ?? '';
  const currentDesign = draft.baseDesignId ? view.designs.find((d) => d.id === draft.baseDesignId) : undefined;
  const isValid = !!platform && !!preview && preview.issues.length === 0 && !!designer && !!env.view.designers.includes(designer.id);

  const update = (patch: Partial<EquipCache>) => setCache((s) => ({ ...s, ...patch }));
  const updateDraft = (next: EquipDraft, record = true) => setCache((s) => ({
    ...s, draft: next, past: record ? [...s.past.slice(-39), s.draft] : s.past, future: [],
  }));
  const loadPlatform = (designerId: string, plat: PlatformView) => {
    const d = cat.designers.find((x) => x.id === designerId);
    if (!d) return;
    const next = makeDraft(env, mods, d, plat);
    setCache((s) => ({ ...s, draft: next, past: [], future: [], selectedSlot: plat.slots[0] ?? '', categoryFilter: s.categoryFilter }));
  };
  const loadDesign = (d: DesignView) => {
    const f = findPlatform(cat, d.platformId);
    if (!f) return;
    setCache((s) => ({
      ...s,
      draft: { designerId: f.designer.id, platformId: d.platformId, category: d.category, modules: { ...d.modules }, label: d.label, baseDesignId: d.id },
      past: [], future: [], selectedSlot: f.platform.slots[0] ?? '', compareId: s.compareId,
    }));
  };
  const setModule = (slot: string, mid: string) => {
    const modules = { ...draft.modules };
    if (mid) modules[slot] = mid; else delete modules[slot];
    updateDraft({ ...draft, modules, baseDesignId: draft.baseDesignId });
  };
  const undo = () => {
    if (cache.past.length === 0) return;
    setCache((s) => {
      const prev = s.past[s.past.length - 1];
      return { ...s, draft: prev, past: s.past.slice(0, -1), future: [s.draft, ...s.future].slice(0, 40) };
    });
  };
  const redo = () => {
    if (cache.future.length === 0) return;
    setCache((s) => ({ ...s, draft: s.future[0], past: [...s.past, s.draft], future: s.future.slice(1) }));
  };
  const reset = () => {
    if (!platform) return;
    updateDraft({ ...draft, modules: baselineModules(platform, view, env.camp.today ?? '2000-01-01', mods) });
  };
  const duplicate = () => {
    const baseLabel = draft.label.trim() || (platform ? `${t(platform.nameKey)} Mk I` : '');
    updateDraft({ ...draft, label: `${baseLabel} copy`, baseDesignId: null });
  };
  const labelForSave = () => draft.label.trim() || (platform ? `${t(platform.nameKey)} Mk I` : '');
  const save = async (forceNew: boolean, manufacture: boolean) => {
    if (!platform || !designer || !isValid) return;
    const before = new Set(view.designs.map((d) => d.id));
    const label = labelForSave();
    const res = draft.baseDesignId && !forceNew
      ? await env.store.systemCommand('upgrade_design', { tag: env.tag, design: draft.baseDesignId, modules: draft.modules, label })
      : await env.store.systemCommand('create_design', { tag: env.tag, designer: designer.id, platform: platform.id, modules: draft.modules, label });
    if (!res.ok) { setStatus(t('sys.error', { code: res.code ?? 'reject.unknown' })); return; }
    const after = env.store.getSnapshot().projection?.campaign;
    const created = after?.countries?.[env.tag]?.designs?.find((d) => !before.has(d.id));
    if (manufacture && created) {
      const line = await env.store.systemCommand('start_production', { tag: env.tag, design: created.id, rate: 1 });
      if (!line.ok) { setStatus(t('sys.error', { code: line.code ?? 'reject.unknown' })); return; }
    }
    if (created) update({ draft: { ...draft, baseDesignId: created.id, label: created.label, modules: { ...created.modules } }, past: [], future: [] });
    setStatus(t(manufacture ? 'mil.equipment.savedManufacture' : 'mil.equipment.saved'));
  };

  const designers = cat.designers.filter((d) => view.designers.includes(d.id)).sort((a, b) => a.id.localeCompare(b.id));
  const platformEntries: Array<{ designer: DesignerView; platform: PlatformView }> = [];
  for (const d of designers) for (const p of d.platforms) platformEntries.push({ designer: d, platform: p });
  const matchesFilter = (category: string, filter: string) => filter === 'all' || branchForCategory(category) === filter;
  const filteredPlatforms = platformEntries.filter(({ designer: d, platform: p }) => {
    const hay = `${t(p.nameKey)} ${t(d.nameKey)} ${p.id}`.toLowerCase();
    return matchesFilter(d.category, cache.categoryFilter) && (!cache.search || hay.includes(cache.search.toLowerCase()));
  });
  const existingDesigns = view.designs.slice().sort((a, b) => b.createdTick - a.createdTick || a.id.localeCompare(b.id));
  const compareDesign = cache.compareId ? view.designs.find((d) => d.id === cache.compareId) : undefined;
  const compareOptions = view.designs.filter((d) => !designer || d.category === designer.category).slice().sort((a, b) => a.label.localeCompare(b.label));
  const slotModules = platform ? platform.allowedModules.filter((id) => mods[id]?.slot === selectedSlot) : [];
  const statsKeys = platform ? STAT_ORDER.filter((k) => k in preview!.stats) : [];

  // Armory rows: every equipment model the country owns, fields, designed or operates.
  const assignedByModel: Record<string, number> = {};
  const usedBy: Record<string, string[]> = {};
  for (const f of view.formations) {
    for (const models of Object.values(f.equipment)) {
      for (const [mid, qty] of Object.entries(models)) {
        if (qty <= 0) continue;
        assignedByModel[mid] = (assignedByModel[mid] ?? 0) + qty;
        const name = f.customName || t(f.nameKey ?? f.id);
        if (!usedBy[mid]) usedBy[mid] = [];
        if (!usedBy[mid].includes(name)) usedBy[mid].push(name);
      }
    }
  }
  const categoryShort: Record<string, { required: number; assigned: number; short: number }> = {};
  for (const f of view.formations) for (const c of f.readiness.categories) {
    const row = categoryShort[c.category] ?? { required: 0, assigned: 0, short: 0 };
    row.required += c.required; row.assigned += c.assigned; row.short += c.short;
    categoryShort[c.category] = row;
  }
  const armoryModels: Array<{ id: string; model: EquipmentView; stock: number; assigned: number; shortage: number }> = [];
  for (const [id, model] of Object.entries(cat.equipment)) {
    const stock = view.stockpile[id] ?? 0;
    const assigned = assignedByModel[id] ?? 0;
    const design = model.dynamic && model.designId ? view.designs.find((d) => d.id === model.designId) : undefined;
    if (stock <= 0 && assigned <= 0 && !design && model.origin !== env.tag) continue;
    const short = categoryShort[model.category]?.short ?? 0;
    armoryModels.push({ id, model, stock, assigned, shortage: short });
  }
  armoryModels.sort((a, b) => b.assigned + b.stock - (a.assigned + a.stock) || a.id.localeCompare(b.id));
  const filteredArmory = armoryModels.filter(({ model }) => matchesFilter(model.category, armoryFilter) && (!armoryCat || model.category === armoryCat) && (!armorySearch || `${t(model.nameKey)} ${model.id} ${t(cat.categories[model.category]?.nameKey ?? model.category)}`.toLowerCase().includes(armorySearch.toLowerCase())));
  const selectedArmory = armoryModels.find((m) => m.id === cache.selectedModelId) ?? filteredArmory[0];
  const selectedArmoryDesign = selectedArmory?.model.designId ? view.designs.find((d) => d.id === selectedArmory.model.designId) : undefined;
  const runArmory = async (op: string, args: Record<string, unknown>, messageKey: string) => {
    const res = await env.store.systemCommand(op, args);
    setStatus(res.ok ? t(messageKey) : t('sys.error', { code: res.code ?? 'reject.unknown' }));
  };

  const openDesignerForModel = (m: { id: string; model: EquipmentView }) => {
    if (m.model.dynamic && m.model.designId) {
      const d = view.designs.find((x) => x.id === m.model.designId);
      if (d) { loadDesign(d); onMode('designer'); return; }
    }
    const plat = platformEntries.find((p) => p.platform.baseModel === m.id);
    if (plat) { loadPlatform(plat.designer.id, plat.platform); onMode('designer'); }
  };

  return (
    <div className="mil-equipment-workspace" data-testid="mil-equipment-workspace" data-mode={mode}>
      <div className="mil-workspace-head">
        <div className="mil-mode-switch" role="tablist">
          <button type="button" className={`mil-mode-tab ${mode === 'designer' ? 'active' : ''}`} data-testid="mil-equip-mode-designer" onClick={() => onMode('designer')}>{t('mil.equipment.designer')}</button>
          <button type="button" className={`mil-mode-tab ${mode === 'armory' ? 'active' : ''}`} data-testid="mil-equip-mode-armory" onClick={() => onMode('armory')}>{t('mil.equipment.armory')}</button>
        </div>
        <div className="mil-head-facts">
          <span><Flag tag={env.tag} size={16} /> {t(`country.${env.tag}`)}</span>
          <span>{t('design.designsCount', { count: view.designs.length })}</span>
          <span>{t('force.budget')} <b>{money(view.budgetCents, true)}</b></span>
        </div>
      </div>

      {mode === 'armory' ? (
        <div className="mil-armory" data-testid="mil-armory">
          <div className="mil-armory-top">
            <div className="mil-filter-row">
              <input type="search" value={armorySearch} placeholder={t('mil.equipment.armoryFilter')} aria-label={t('mil.equipment.armoryFilter')} data-testid="mil-armory-search" onChange={(e) => setArmorySearch(e.target.value)} />
              {(['all', 'ground', 'air', 'naval'] as const).map((f) => (
                <button key={f} type="button" className={`chip ${armoryFilter === f ? 'active' : ''}`} data-testid={`mil-armory-filter-${f}`} onClick={() => setArmoryFilter(f)}>{t(f === 'all' ? 'mil.equipment.groundAll' : `mil.equipment.${f}`)}</button>
              ))}
              {armoryCat && (
                <button type="button" className="chip active" data-testid="mil-armory-category-clear" onClick={() => setArmoryCat('')}>
                  {t(cat.categories[armoryCat]?.nameKey ?? armoryCat)} ×
                </button>
              )}
            </div>
            <div className="mil-armory-summary">
              <div><span>{t('mil.armory.reserve')}</span><b>{num(armoryModels.reduce((n, m) => n + m.stock, 0))}</b></div>
              <div><span>{t('mil.armory.fielded')}</span><b>{num(armoryModels.reduce((n, m) => n + m.assigned, 0))}</b></div>
              <div><span>{t('mil.armory.shortage')}</span><b className={armoryModels.some((m) => m.shortage > 0) ? 'warn-text' : ''}>{num(armoryModels.reduce((n, m) => n + m.shortage, 0))}</b></div>
            </div>
          </div>
          <div className="mil-armory-layout">
            <div className="mil-armory-grid" data-testid="mil-armory-grid">
              {filteredArmory.map((row) => (
                <button type="button" key={row.id} className={`mil-armory-card ${selectedArmory?.id === row.id ? 'selected' : ''} ${row.shortage > 0 ? 'has-shortage' : ''}`} data-testid={`mil-armory-${row.id}`} onClick={() => update({ selectedModelId: row.id })}>
                  <div className="mil-armory-thumb"><EquipmentArt category={row.model.category} technical={false} /></div>
                  <div className="mil-armory-main">
                    <strong>{t(row.model.nameKey)}</strong>
                    <span className="muted small">{t(cat.categories[row.model.category]?.nameKey ?? row.model.category)} · {row.model.introduced?.slice(0, 4) || '—'}</span>
                    <div className="mil-armory-pills">
                      <span className="eq-pill">{t('mil.armory.reserve')} <b>{num(row.stock)}</b></span>
                      <span className="eq-pill">{t('mil.armory.fielded')} <b>{num(row.assigned)}</b></span>
                      {row.shortage > 0 && <span className="eq-pill short">{t('mil.armory.shortage')} <b>{num(row.shortage)}</b></span>}
                    </div>
                  </div>
                </button>
              ))}
            </div>
            <aside className="mil-armory-detail">
              {!selectedArmory ? (
                <div className="mil-empty-note">{t('mil.armory.subtitle')}</div>
              ) : (
                <>
                  <div className="mil-armory-hero"><EquipmentArt category={selectedArmory.model.category} /></div>
                  <div className="row-between">
                    <div>
                      <h3>{t(selectedArmory.model.nameKey)}</h3>
                      <span className="muted small">{t(cat.categories[selectedArmory.model.category]?.nameKey ?? selectedArmory.model.category)} · {selectedArmory.model.id}</span>
                    </div>
                    <span className={`badge ${selectedArmory.model.dynamic ? 'ok' : 'partial'}`}>{selectedArmory.model.dynamic ? t('mil.armory.statusActive') : t('mil.armory.statusBase')}</span>
                  </div>
                  <div className="mil-stat-grid">
                    <div><span>{t('mil.armory.reserve')}</span><b>{num(selectedArmory.stock)}</b></div>
                    <div><span>{t('mil.armory.fielded')}</span><b>{num(selectedArmory.assigned)}</b></div>
                    <div><span>{t('mil.armory.total')}</span><b>{num(selectedArmory.stock + selectedArmory.assigned)}</b></div>
                    <div><span>{t('mil.armory.shortage')}</span><b className={selectedArmory.shortage > 0 ? 'warn-text' : ''}>{num(selectedArmory.shortage)}</b></div>
                    <div><span>{t('design.cost')}</span><b>{money(selectedArmory.model.costCents, true)}</b></div>
                    <div><span>{t('design.build')}</span><b>{selectedArmory.model.buildDays} {t('research.days')}</b></div>
                  </div>
                  <div className="mil-detail-section">
                    <h4>{t('mil.armory.usedBy')}</h4>
                    {(usedBy[selectedArmory.id] ?? []).length === 0 ? <p className="muted small">{t('mil.armory.noUsed')}</p> : (
                      <ul className="mil-used-list">{(usedBy[selectedArmory.id] ?? []).map((n) => <li key={n}>{n}</li>)}</ul>
                    )}
                  </div>
                  <div className="mil-detail-section">
                    <h4>{t('mil.equipment.stats')}</h4>
                    <div className="mil-stat-bars">
                      {Object.entries(selectedArmory.model.stats).filter(([k]) => STAT_ORDER.includes(k)).map(([k, v]) => (
                        <div key={k} className="mil-stat-row"><span>{t(`design.stat.${k}`)}</span><StatBar value={v} /><b>{num(v)}</b></div>
                      ))}
                    </div>
                  </div>
                  {selectedArmoryDesign && selectedArmoryDesign.status !== 'retired' && (
                    <div className="button-row mil-armory-actions">
                      <button type="button" className="btn small primary" data-testid="mil-armory-produce" disabled={view.lines.some((l) => l.designId === selectedArmoryDesign.id && l.active)} onClick={() => void runArmory('start_production', { tag: env.tag, design: selectedArmoryDesign.id, rate: 1 }, 'mil.armory.produced')}>{t('design.produce')}</button>
                      <button type="button" className="btn small" data-testid="mil-armory-export" onClick={() => void runArmory('set_exportable', { tag: env.tag, design: selectedArmoryDesign.id, exportable: !selectedArmoryDesign.exportable }, 'mil.armory.exportToggled')}>{selectedArmoryDesign.exportable ? t('design.exportable') : t('design.export')}</button>
                      <button type="button" className="btn small ghost" data-testid="mil-armory-retire" onClick={() => void runArmory('retire_design', { tag: env.tag, design: selectedArmoryDesign.id }, 'mil.armory.retired')}>{t('design.retire')}</button>
                    </div>
                  )}
                  {status && <div className="mil-status-line" data-testid="mil-armory-status">{status}</div>}
                  <div className="button-row">
                    <button type="button" className="btn small primary" data-testid="mil-armory-open-designer" onClick={() => openDesignerForModel(selectedArmory)}>{t('mil.armory.newModel')}</button>
                  </div>
                </>
              )}
            </aside>
          </div>
        </div>
      ) : (
        <div className="mil-designer" data-testid="mil-designer">
          <aside className="mil-designer-left">
            <div className="mil-panel-title">{t('mil.equipment.catalog')}</div>
            <div className="mil-filter-row">
              <input type="search" value={cache.search} placeholder={t('mil.equipment.search')} aria-label={t('mil.equipment.search')} data-testid="mil-equipment-search" onChange={(e) => update({ search: e.target.value })} />
            </div>
            <div className="mil-filter-row mil-branch-filters">
              {(['all', 'ground', 'air', 'naval'] as const).map((f) => (
                <button key={f} type="button" className={`chip ${cache.categoryFilter === f ? 'active' : ''}`} data-testid={`mil-cat-${f}`} onClick={() => update({ categoryFilter: f })}>{t(f === 'all' ? 'mil.equipment.groundAll' : `mil.equipment.${f}`)}</button>
              ))}
            </div>
            <div className="mil-platform-list" data-testid="mil-platform-list">
              {filteredPlatforms.map(({ designer: d, platform: p }) => {
                const locked = !!d.requiresTech && !view.techs.includes(d.requiresTech);
                return (
                  <button type="button" key={`${d.id}:${p.id}`} className={`mil-catalog-item ${draft.platformId === p.id ? 'selected' : ''}`} data-testid={`mil-platform-${p.id}`} onClick={() => loadPlatform(d.id, p)}>
                    <div className="mil-catalog-thumb"><EquipmentArt category={d.category} technical={false} /></div>
                    <div className="mil-catalog-copy">
                      <strong>{t(p.nameKey)}</strong>
                      <span className="muted small">{t(d.nameKey)} · {locked ? t('design.techLocked') : t(`designer.category.${d.category}`)}</span>
                      <span className="mono small">{money(p.baseStats.cost_cents ?? 0, true)}</span>
                    </div>
                  </button>
                );
              })}
            </div>
            <div className="mil-panel-title">{t('mil.equipment.designs')}</div>
            <div className="mil-design-list">
              {existingDesigns.length === 0 && <p className="muted small">{t('mil.equipment.noDesigns')}</p>}
              {existingDesigns.map((d) => (
                <button type="button" key={d.id} className={`mil-catalog-item ${cache.draft.baseDesignId === d.id ? 'selected' : ''}`} data-testid={`mil-design-${d.id}`} onClick={() => loadDesign(d)}>
                  <div className="mil-catalog-thumb"><EquipmentArt category={d.category} technical={false} /></div>
                  <div className="mil-catalog-copy">
                    <strong>{d.label} <span className="mono muted small">r{d.rev}</span></strong>
                    <span className="muted small">{t(`design.status.${d.status}`)} · {money(d.stats.costCents, true)}</span>
                    <span className="mono muted small">{d.modelId ?? `design:${d.id}`}</span>
                  </div>
                </button>
              ))}
            </div>
          </aside>

          <section className="mil-designer-center">
            {platform && preview ? (
              <>
                <div className="mil-designer-center-head">
                  <div>
                    <div className="mil-eyebrow"><Flag tag={env.tag} size={15} /> {designer ? t(designer.nameKey) : ''} · {t(cat.categories[platformCategory]?.nameKey ?? platformCategory)}</div>
                    <h2>{draft.label.trim() || `${t(platform.nameKey)} Mk I`} <span className="mono muted small">{draft.baseDesignId ? `r${(currentDesign?.rev ?? 0) + 1}` : t('mil.equipment.newRevision')}</span></h2>
                  </div>
                  <div className="mil-slot-summary">
                    {platform.slots.map((s) => <span key={s} className={`mil-slot-dot ${selectedSlot === s ? 'active' : ''}`} title={t(`design.slot.${s}`)}>{t(`design.slot.${s}`)}</span>)}
                  </div>
                </div>
                <div className="mil-art-stage">
                  <EquipmentArt
                    category={platformCategory}
                    alt={`${t(platform.nameKey)} technical illustration`}
                    overlay={(
                      <>
                        <div className="mil-tech-readout mil-readout-tl"><span>{t('mil.equipment.classification')}</span><b>{t(cat.categories[platformCategory]?.nameKey ?? platformCategory).toUpperCase()}</b></div>
                        <div className="mil-tech-readout mil-readout-tr"><span>{t('mil.equipment.baseModel')}</span><b>{t(cat.equipment[platform.baseModel]?.nameKey ?? platform.baseModel)}</b></div>
                        {platform.slots.map((slot, idx) => {
                          const m = mods[draft.modules[slot] ?? ''];
                          return (
                            <button
                              key={slot}
                              type="button"
                              className={`mil-hotspot mil-hotspot-${idx % 6} ${selectedSlot === slot ? 'active' : ''}`}
                              data-testid={`mil-slot-${slot}`}
                              onClick={() => update({ selectedSlot: slot })}
                            >
                              <span className="mil-hotspot-pin" aria-hidden="true" />
                              <span className="mil-hotspot-label"><small>{t(`design.slot.${slot}`)}</small><b>{m ? t(m.nameKey) : t('design.emptySlot')}</b></span>
                            </button>
                          );
                        })}
                      </>
                    )}
                  />
                </div>
                <div className="mil-module-picker" data-testid="mil-module-picker">
                  <div className="mil-panel-head-row">
                    <h3>{t('mil.equipment.modules')} · {t(`design.slot.${selectedSlot}`)}</h3>
                    <span className="muted small">{t('mil.equipment.selectSlot')}</span>
                  </div>
                  <div className="mil-module-grid">
                    <button type="button" className={`mil-module-card empty ${!selectedModule ? 'active' : ''}`} data-testid={`mil-module-empty-${selectedSlot}`} onClick={() => setModule(selectedSlot, '')}>
                      <strong>{t('design.emptySlot')}</strong><span className="muted small">{t('mil.equipment.slotEmpty')}</span>
                    </button>
                    {slotModules.map((mid) => {
                      const m = mods[mid]!;
                      const techMissing = !!m.requiresTech && !view.techs.includes(m.requiresTech);
                      const notYet = (m.availableFrom ?? '') > (env.camp.today ?? '2000-01-01');
                      const disabled = techMissing || notYet;
                      return (
                        <button type="button" key={mid} className={`mil-module-card ${selectedModule === mid ? 'active' : ''}`} data-testid={`mil-module-${selectedSlot}-${mid}`} disabled={disabled} onClick={() => setModule(selectedSlot, mid)}>
                          <div className="row-between"><strong>{t(m.nameKey)}</strong><span className="mono muted small">{t('design.weight')} {m.weight}</span></div>
                          <div className="mil-module-effects">
                            {Object.entries(m.effects).map(([k, v]) => <span key={k} className={v >= 0 ? 'eff-pos' : 'eff-neg'}>{t(effectLabel(k))} {formatSigned(v)}{k.endsWith('_pct') ? '%' : ''}</span>)}
                          </div>
                          <span className="muted small">{disabled ? (techMissing ? t('mil.equipment.techLocked', { tech: m.requiresTech ?? '' }) : t('mil.equipment.notAvailable', { date: m.availableFrom ?? '' })) : `${m.availableFrom} · ${m.id}`}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              </>
            ) : (
              <div className="mil-empty-note">{t('mil.equipment.selectDesign')}</div>
            )}
          </section>

          <aside className="mil-designer-right">
            <div className="mil-panel-title">{t('mil.equipment.stats')}</div>
            {platform && preview && (
              <>
                <div className="mil-stats-panel" data-testid="mil-stats-panel">
                  {statsKeys.map((k) => {
                    const value = preview.stats[k] ?? 0;
                    const base = platform.baseStats[k] ?? 0;
                    const delta = value - base;
                    const max = k === 'displacement' ? 120000 : 100;
                    return (
                      <div key={k} className="mil-stat-row" data-testid={`mil-stat-${k}`} data-value={value} data-delta={delta}>
                        <span>{t(`design.stat.${k}`)}</span>
                        <div className="mil-stat-bar-wrap"><StatBar value={value} max={max} /><b>{num(value)}</b></div>
                        <em className={delta > 0 ? 'pos' : delta < 0 ? 'neg' : ''}>{delta === 0 ? '—' : formatSigned(delta)}</em>
                      </div>
                    );
                  })}
                  <div className="mil-stat-row"><span>{t('design.weight')}</span><div className="mil-stat-bar-wrap"><StatBar value={preview.weight} max={preview.maxWeight} tone={preview.weight > preview.maxWeight ? 'bad' : ''} /><b>{preview.weight}/{preview.maxWeight}</b></div><em /></div>
                </div>
                <div className="mil-spec-grid">
                  <div><span>{t('design.cost')}</span><b>{money(preview.costCents, true)}</b></div>
                  <div><span>{t('design.upkeep')}</span><b>{money(preview.upkeepCentsPerDay, true)}</b></div>
                  <div><span>{t('design.build')}</span><b>{preview.buildDays} {t('research.days')}</b></div>
                  <div><span>{t('mil.equipment.classification')}</span><b>{t(cat.categories[platformCategory]?.nameKey ?? platformCategory)}</b></div>
                  <div><span>{t('mil.equipment.crew')}</span><b>{num(baseEquip?.crew ?? 0)}</b></div>
                  <div><span>{t('mil.equipment.fuel')}</span><b>{num(baseEquip?.fuelLitresPerDay ?? 0)} L/{t('time.day')}</b></div>
                </div>
                <div className={`mil-validation ${isValid ? 'ok' : 'bad'}`} data-testid="mil-equip-validation">
                  {isValid ? <><b>{t('mil.equipment.validationOk')}</b><span>{t('mil.equipment.existsNote')}</span></> : (
                    <><b>{t('mil.equipment.validationErrors')}</b><ul>{preview.issues.map((iss, i) => <li key={i}>{t(iss.key, iss.vars)}</li>)}</ul></>
                  )}
                </div>
                {cache.showCompare && (
                  <div className="mil-compare-box" data-testid="mil-compare-box">
                    <div className="row-between"><h3>{t('force.compare')}</h3><select data-testid="mil-compare-select" value={cache.compareId} onChange={(e) => update({ compareId: e.target.value })}><option value="">—</option>{compareOptions.map((d) => <option key={d.id} value={d.id}>{d.label} r{d.rev}</option>)}</select></div>
                    {compareDesign ? (
                      <table className="mil-compare-table">
                        <thead><tr><th>{t('mil.equipment.preview')}</th><th>{labelForSave()}</th><th>{compareDesign.label}</th><th>Δ</th></tr></thead>
                        <tbody>
                          {statsKeys.map((k) => {
                            const a = preview.stats[k] ?? 0;
                            const b = compareDesign.stats.stats[k] ?? 0;
                            return <tr key={k}><td>{t(`design.stat.${k}`)}</td><td>{num(a)}</td><td>{num(b)}</td><td className={a - b > 0 ? 'pos' : a - b < 0 ? 'neg' : ''}>{formatSigned(a - b)}</td></tr>;
                          })}
                          <tr><td>{t('design.cost')}</td><td>{money(preview.costCents, true)}</td><td>{money(compareDesign.stats.costCents, true)}</td><td>{formatSigned(preview.costCents - compareDesign.stats.costCents)}</td></tr>
                          <tr><td>{t('design.build')}</td><td>{preview.buildDays}</td><td>{compareDesign.stats.buildDays}</td><td>{formatSigned(preview.buildDays - compareDesign.stats.buildDays)}</td></tr>
                        </tbody>
                      </table>
                    ) : <p className="muted small">{t('mil.equipment.compareHint')}</p>}
                  </div>
                )}
              </>
            )}
          </aside>

          <footer className="mil-designer-bottom">
            <div className="mil-bottom-field">
              <label className="field inline small"><span>{t('mil.equipment.label')}</span><input type="text" value={draft.label} placeholder={platform ? `${t(platform.nameKey)} Mk I` : ''} data-testid="mil-design-label" onChange={(e) => updateDraft({ ...draft, label: e.target.value }, false)} /></label>
              <div className="mil-bottom-meta">
                <span className={`badge ${isValid ? 'ok' : 'broken'}`}>{isValid ? t('mil.equipment.validationOk') : t('mil.equipment.validationErrors')}</span>
                <span className="muted small">{platform ? `${t(platform.nameKey)} · ${t(cat.categories[platformCategory]?.nameKey ?? platformCategory)}` : ''}</span>
                {currentDesign && <span className="muted small">{t('mil.equipment.existsNote')}</span>}
              </div>
            </div>
            <div className="mil-bottom-actions">
              <button type="button" className="btn small" data-testid="mil-equip-undo" disabled={cache.past.length === 0} onClick={undo}>{t('mil.formation.undo')}</button>
              <button type="button" className="btn small" data-testid="mil-equip-redo" disabled={cache.future.length === 0} onClick={redo}>{t('mil.formation.redo')}</button>
              <button type="button" className="btn small" data-testid="mil-equip-reset" onClick={reset}>{t('mil.equipment.baseline')}</button>
              <button type="button" className="btn small" data-testid="mil-equip-duplicate" onClick={duplicate}>{t('mil.equipment.duplicate')}</button>
              <button type="button" className={`btn small ${cache.showCompare ? 'active' : ''}`} data-testid="mil-equip-compare" onClick={() => update({ showCompare: !cache.showCompare })}>{t('force.compare')}</button>
              <button type="button" className="btn small" data-testid="mil-equip-variant" disabled={!isValid} onClick={() => void save(true, false)}>{t('mil.equipment.variant')}</button>
              <button type="button" className="btn small" data-testid="mil-equip-save" disabled={!isValid} onClick={() => void save(false, false)}>{t('mil.equipment.save')}</button>
              <button type="button" className="btn small primary" data-testid="mil-equip-manufacture" disabled={!isValid} onClick={() => void save(false, true)}>{t('mil.equipment.manufacture')}</button>
            </div>
            {status && <div className="mil-status-line" data-testid="mil-equip-status">{status}</div>}
          </footer>
        </div>
      )}
    </div>
  );
}
