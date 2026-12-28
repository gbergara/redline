// Equipment designers (simulation-owned): pick a designer platform and compatible modules, see
// live derived trade-offs, prototype a named revision, upgrade it, run production lines, retire
// designs and return older models to service. All mutations are worker commands.

import { useMemo, useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import type { DesignerView, ModuleView, PlatformView } from '../campaign/systems/types';
import { Icon } from './icons';
import { useSystems } from './useSystems';
import { HelpButton } from './HelpButton';

interface Draft { platformId: string; modules: Record<string, string> }
const STAT_ORDER = ['speed', 'range', 'detection', 'payload', 'maintenance', 'lift', 'firepower', 'protection', 'mobility', 'reliability', 'supply_demand', 'displacement', 'endurance', 'survivability', 'aviation'];

function preview(platform: PlatformView, modules: Record<string, string>, mods: Record<string, ModuleView>, slots: string[]) {
  const stats: Record<string, number> = {};
  for (const [k, v] of Object.entries(platform.baseStats)) if (!k.endsWith('_cents') && !k.endsWith('_days')) stats[k] = v;
  let costPct = 0, upkeepPct = 0, buildPct = 0, weight = 0;
  for (const slot of slots) {
    const m = mods[modules[slot] ?? ''];
    if (!m) continue;
    weight += m.weight;
    for (const [k, v] of Object.entries(m.effects)) {
      if (k === 'cost_pct') costPct += v;
      else if (k === 'upkeep_pct') upkeepPct += v;
      else if (k === 'build_pct') buildPct += v;
      else if (k in stats) stats[k] += v;
    }
  }
  const costCents = Math.round(((platform.baseStats.cost_cents ?? 0) * (10000 + costPct * 100)) / 10000);
  const upkeep = Math.round(((platform.baseStats.upkeep_cents_per_day ?? 0) * (10000 + upkeepPct * 100)) / 10000);
  const buildDays = Math.max(1, Math.round(((platform.baseStats.build_days ?? 1) * (10000 + buildPct * 100)) / 10000));
  return { stats, costCents, upkeep, buildDays, weight, maxWeight: platform.maxWeight };
}

export function DesignPanel() {
  const { t, money, num, pct } = useI18n();
  const { store } = useCampaign();
  const { camp, view, tag } = useSystems();
  const [drafts, setDrafts] = useState<Record<string, Draft>>({});
  const [revDrafts, setRevDrafts] = useState<Record<string, Record<string, string>>>({});
  const [rate, setRate] = useState<Record<string, number>>({});
  const [convertTo, setConvertTo] = useState<Record<string, string>>({});
  const cat = camp?.catalog;
  const moduleIndex = useMemo(() => {
    const map: Record<string, ModuleView> = {};
    for (const dc of cat?.designerCategories ?? []) for (const m of dc.modules) map[m.id] = m;
    return map;
  }, [cat]);
  if (!camp?.loaded || !view || !cat) return <div className="dock-empty" data-testid="design-panel">{t('sys.unavailable')}</div>;
  const designers = cat.designers.filter((d) => view.designers.includes(d.id)).sort((a, b) => a.id.localeCompare(b.id));
  const run = (op: string, args: Record<string, unknown>) => store.systemCommand(op, args);
  const draftOf = (d: DesignerView): Draft => {
    const existing = drafts[d.id];
    if (existing) return existing;
    const plat = d.platforms[0];
    const modules: Record<string, string> = {};
    for (const slot of plat?.slots ?? []) {
      const allowed = (plat?.allowedModules ?? []).find((mid) => moduleIndex[mid]?.slot === slot);
      if (allowed) modules[slot] = allowed;
    }
    return { platformId: plat?.id ?? '', modules };
  };
  const designs = view.designs.slice().sort((a, b) => b.createdTick - a.createdTick || b.id.localeCompare(a.id));
  const lines = view.lines.slice().sort((a, b) => a.id.localeCompare(b.id));
  const ind = view.industrial;
  const overCapacity = ind.requestedCapacity > ind.capacity;

  return (
    <div className="design-panel" data-testid="design-panel">
      <section className="panel" data-testid="industrial-capacity" data-capacity={ind.capacity} data-requested={ind.requestedCapacity} data-allocated={ind.allocatedCapacity}>
        <div className="panel-head">
          <h2><Icon name="factory" size={15} /> {t('design.capacityTitle')}</h2>
          <span className={`badge ${overCapacity ? 'partial' : 'ok'}`} data-testid="industrial-capacity-value">{t('design.capacityValue', { allocated: ind.allocatedCapacity, capacity: ind.capacity })}</span>
        </div>
        <div className="industrial-grid">
          <span>{t('design.capacityBase', { base: ind.baseCapacity })}</span>
          <span>{t('design.capacityBuildings', { building: ind.buildingCapacity, factories: ind.factoryCount, hubs: ind.supplyHubCount })}</span>
          <span>{t('design.capacityRequested', { requested: ind.requestedCapacity })}</span>
        </div>
        <div className="industrial-bar" aria-hidden="true"><i className={overCapacity ? 'over' : ''} style={{ width: `${Math.min(100, ind.capacity > 0 ? (ind.allocatedCapacity / ind.capacity) * 100 : 0)}%` }} /></div>
        {overCapacity && <p className="industrial-warning" data-testid="industrial-capacity-warning">{t('design.capacityOver', { requested: ind.requestedCapacity, capacity: ind.capacity })}</p>}
        <p className="muted small">{t('design.capacityHint')}</p>
      </section>
      <section className="panel">
        <div className="panel-head"><h2><Icon name="radar" size={15} /> {t('design.title')}</h2><span className="badge ok">{t('design.capacityNote')}</span><HelpButton chapter="designers" /></div>
        <p className="muted small">{t('design.intro')}</p>
        <div className="sys-list">
          {designers.map((d) => {
            const draft = draftOf(d);
            const plat = d.platforms.find((p) => p.id === draft.platformId) ?? d.platforms[0];
            const locked = !!d.requiresTech && !view.techs.includes(d.requiresTech);
            const pv = preview(plat, draft.modules, moduleIndex, plat.slots);
            const activeDesigns = designs.filter((x) => x.designerId === d.id && x.status !== 'retired').length;
            const setDraft = (next: Draft) => setDrafts({ ...drafts, [d.id]: next });
            return (
              <div key={d.id} className="sys-card designer-card" data-testid={`designer-card-${d.id}`}>
                <div className="row-between">
                  <strong><Icon name="radar" size={13} /> {t(d.nameKey)}</strong>
                  <span className="muted small">{t('design.slotsCount', { count: activeDesigns, max: d.capacity })}{locked ? ` · ${t('design.techLocked')}` : ''}</span>
                </div>
                <label className="field inline"><span>{t('design.platform')}</span>
                  <select data-testid={`design-platform-${d.id}`} value={plat.id} onChange={(e) => {
                    const np = d.platforms.find((p) => p.id === e.target.value)!;
                    const modules: Record<string, string> = {};
                    for (const slot of np.slots) {
                      const allowed = np.allowedModules.find((mid) => moduleIndex[mid]?.slot === slot);
                      if (allowed) modules[slot] = allowed;
                    }
                    setDraft({ platformId: np.id, modules });
                  }}>
                    {d.platforms.map((p) => <option key={p.id} value={p.id}>{t(p.nameKey)} · {money(p.baseStats.cost_cents ?? 0, true)}</option>)}
                  </select>
                </label>
                <div className="design-slots">
                  {plat.slots.map((slot) => {
                    const options = plat.allowedModules.filter((mid) => moduleIndex[mid]?.slot === slot);
                    const chosen = draft.modules[slot] ?? '';
                    return (
                      <label key={slot} className="field inline"><span>{t(`design.slot.${slot}`)}</span>
                        <select data-testid={`design-module-${d.id}-${slot}`} value={chosen} onChange={(e) => setDraft({ ...draft, modules: { ...draft.modules, [slot]: e.target.value } })}>
                          <option value="">{t('design.emptySlot')}</option>
                          {options.map((mid) => {
                            const m = moduleIndex[mid];
                            const needs = m.requiresTech && !view.techs.includes(m.requiresTech);
                            const late = (m.availableFrom ?? '') > (camp.today ?? '');
                            return <option key={mid} value={mid}>{t(m.nameKey)}{needs ? ` (${t('design.needTech')})` : late ? ` (${t('design.notYet')})` : ''}</option>;
                          })}
                        </select>
                      </label>
                    );
                  })}
                </div>
                <div className="design-preview small" data-testid={`design-preview-${d.id}`}>
                  {STAT_ORDER.filter((k) => k in pv.stats).map((k) => <span key={k} className="eq-pill">{t(`design.stat.${k}`)} <b>{num(pv.stats[k])}</b></span>)}
                  <span className={`eq-pill ${pv.weight > pv.maxWeight ? 'short' : ''}`}>{t('design.weight')} <b>{pv.weight}/{pv.maxWeight}</b></span>
                  <span className="eq-pill">{t('design.cost')} <b>{money(pv.costCents, true)}</b></span>
                  <span className="eq-pill">{t('design.upkeep')} <b>{money(pv.upkeep, true)}</b></span>
                  <span className="eq-pill">{t('design.build')} <b>{pv.buildDays} {t('research.days')}</b></span>
                </div>
                <div className="button-row">
                  <button type="button" className="btn small primary" data-testid={`design-prototype-${d.id}`} disabled={locked || pv.weight > pv.maxWeight}
                    onClick={() => void run('create_design', { tag, designer: d.id, platform: plat.id, modules: draft.modules })}>
                    <Icon name="check" size={12} /> {t('design.prototype')}
                  </button>
                  {locked && <span className="muted small">{t('design.techLockedHint', { tech: d.requiresTech ?? '' })}</span>}
                </div>
              </div>
            );
          })}
        </div>
      </section>

      <section className="panel">
        <div className="panel-head"><h2>{t('design.designs')}</h2><span className="muted small">{t('design.designsCount', { count: designs.length })}</span></div>
        {designs.length === 0 && <p className="muted small" data-testid="designs-empty">{t('design.none')}</p>}
        <div className="sys-list">
          {designs.map((d) => {
            const platform = cat.designers.flatMap((x) => x.platforms).find((p) => p.id === d.platformId);
            const working = revDrafts[d.id] ?? d.modules;
            const statusTone = d.status === 'production' ? 'ok' : d.status === 'retired' ? 'broken' : 'partial';
            return (
              <div key={d.id} className="sys-card design-card" data-testid={`design-card-${d.id}`}>
                <div className="row-between">
                  <strong>{d.label} <span className="mono muted small">r{d.rev} · {t(`design.status.${d.status}`)}</span></strong>
                  <span className={`badge ${statusTone}`}>{t(`design.status.${d.status}`)}</span>
                </div>
                <div className="mono muted small" data-testid={`design-model-${d.id}`}>{d.modelId ?? `design:${d.id}`}</div>
                <div className="design-preview small">
                  {Object.entries(d.stats.stats).map(([k, v]) => <span key={k} className="eq-pill">{t(`design.stat.${k}`)} <b>{num(v)}</b></span>)}
                  <span className="eq-pill">{t('design.cost')} <b>{money(d.stats.costCents, true)}</b></span>
                  <span className="eq-pill">{t('design.build')} <b>{d.stats.buildDays}</b></span>
                  <span className="eq-pill">{t('design.produced')} <b>{num(d.produced)}</b></span>
                  <span className="eq-pill">{t('design.missionPower')} <b>{num(d.missionPower)}</b></span>
                </div>
                {d.status !== 'retired' && platform && (
                  <details className="design-upgrade">
                    <summary className="small">{t('design.revise')}</summary>
                    <div className="design-slots">
                      {platform.slots.map((slot) => {
                        const options = platform.allowedModules.filter((mid) => moduleIndex[mid]?.slot === slot);
                        return (
                          <label key={slot} className="field inline"><span>{t(`design.slot.${slot}`)}</span>
                            <select data-testid={`design-edit-${d.id}-${slot}`} value={working[slot] ?? ''} onChange={(e) => setRevDrafts({ ...revDrafts, [d.id]: { ...working, [slot]: e.target.value } })}>
                              <option value="">{t('design.emptySlot')}</option>
                              {options.map((mid) => <option key={mid} value={mid}>{t(moduleIndex[mid].nameKey)}</option>)}
                            </select>
                          </label>
                        );
                      })}
                    </div>
                    <button type="button" className="btn small" data-testid={`design-upgrade-${d.id}`} onClick={() => void run('upgrade_design', { tag, design: d.id, modules: working })}>{t('design.newRevision')}</button>
                  </details>
                )}
                <div className="button-row">
                  {d.status !== 'retired' && (
                    <>
                      <label className="field inline small"><span>{t('design.rate')}</span>
                        <input type="number" min={1} max={50} value={rate[d.id] ?? 1} data-testid={`design-rate-${d.id}`} onChange={(e) => setRate({ ...rate, [d.id]: Math.max(1, Math.min(50, Number(e.target.value) || 1)) })} />
                      </label>
                      <button type="button" className="btn small primary" data-testid={`design-produce-${d.id}`} onClick={() => void run('start_production', { tag, design: d.id, rate: rate[d.id] ?? 1 })}>{t('design.produce')}</button>
                      <button type="button" className="btn small" data-testid={`design-export-${d.id}`} onClick={() => void run('set_exportable', { tag, design: d.id, exportable: !d.exportable })}>{d.exportable ? t('design.exportable') : t('design.export')}</button>
                      <button type="button" className="btn small ghost" data-testid={`design-retire-${d.id}`} onClick={() => void run('retire_design', { tag, design: d.id })}>{t('design.retire')}</button>
                    </>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </section>

      <section className="panel">
        <div className="panel-head"><h2>{t('design.lines')}</h2><span className="muted small">{t('design.linesNote')}</span></div>
        {lines.length === 0 && <p className="muted small" data-testid="lines-empty">{t('design.noLines')}</p>}
        <div className="sys-list">
          {lines.map((l) => {
            const d = designs.find((x) => x.id === l.designId);
            const candidates = designs.filter((x) => x.id !== l.designId && x.status !== 'retired');
            const targetId = convertTo[l.id] ?? candidates[0]?.id ?? '';
            const targetDesign = candidates.find((x) => x.id === targetId);
            const convertCost = targetDesign ? Math.round(targetDesign.stats.costCents * 2500 / 10000) : 0;
            return (
              <div key={l.id} className="sys-row line-row" data-testid={`line-row-${l.id}`} data-efficiency={l.efficiencyBps} data-forecast={l.forecastUnitsPerWeek} data-allocated={l.allocatedUnitsPerWeek}>
                <div className="sys-row-main">
                  <strong>{d?.label ?? l.designId} <span className="mono muted small">{l.unitsPerWeek}{t('design.perWeek')}</span> <span className={`badge ${l.efficiencyBps >= 10000 ? 'ok' : 'partial'}`} data-testid={`line-efficiency-${l.id}`}>{t('design.efficiency', { pct: pct(l.efficiencyBps, 0) })}</span></strong>
                  <span className="muted small">{t('design.allocated', { allocated: l.allocatedUnitsPerWeek, requested: l.unitsPerWeek })} · {t('design.forecast', { units: l.forecastUnitsPerWeek, cost: money(l.forecastCostCents, true) })}</span>
                  <span className="muted small">{t('design.lineStats', { produced: l.produced, paid: money(l.paidCents, true) })} · {l.active ? t('design.running') : t('design.stopped')}</span>
                  <div className="line-efficiency-bar" aria-hidden="true"><i style={{ width: `${Math.max(0, Math.min(100, l.efficiencyBps / 100))}%` }} /></div>
                </div>
                <div className="line-actions">
                  {l.active && <button type="button" className="btn small" data-testid={`line-stop-${l.id}`} onClick={() => void run('stop_line', { tag, line: l.id })}>{t('design.stop')}</button>}
                  {candidates.length > 0 && (
                    <details className="line-convert">
                      <summary className="small">{t('design.convertLine')}</summary>
                      <div className="line-convert-body">
                        <select data-testid={`line-convert-select-${l.id}`} value={targetId} onChange={(e) => setConvertTo({ ...convertTo, [l.id]: e.target.value })}>
                          {candidates.map((cand) => <option key={cand.id} value={cand.id}>{cand.label} r{cand.rev}</option>)}
                        </select>
                        <span className="muted small">{t('design.convertCost', { cost: money(convertCost, true) })}</span>
                        <button type="button" className="btn small" data-testid={`line-convert-${l.id}`} disabled={!targetId} onClick={() => void run('switch_line', { tag, line: l.id, design: targetId })}>{t('design.convert')}</button>
                      </div>
                    </details>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}
