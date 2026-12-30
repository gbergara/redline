// Redline Military Command Center — full-scale dedicated military management workspace.
// Sections: Overview, Army, Navy, Air Force, Equipment (designer + armory), Templates,
// Production, Logistics, Commanders, Doctrine and an interactive Order of Battle overlay.
// All state is read from the simulation-owned projection; actions are worker commands.

import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { useI18n } from '../../i18n';
import { useCampaign } from '../../campaign/CampaignContext';
import { useSystems } from '../useSystems';
import { uiStore, useUi } from '../uiState';
import {
  BranchEmblem, EQUIPMENT_ART, EquipmentArt, FormationGlyph, MIL_SECTIONS,
  StatBar, type ArtKey, type MilEnv, type MilSection,
} from './common';
import { EquipmentWorkspace } from './EquipmentWorkspace';
import { FormationWorkspace } from './FormationWorkspace';
import { Icon, type IconName } from '../icons';
import { HelpButton } from '../HelpButton';
import { Flag } from '../Flag';
import { Portrait } from '../Portrait';
import { leaderFor, roleCharacter, charactersOf } from '../../campaign/roster';
import { armyCommander } from '../../campaign/logic';
import { UNIT_AIR, UNIT_LABEL_KEYS, UNIT_NAVAL } from '../../campaign/model';
import type { Unit } from '../../campaign/types';
import './military.css';

const SECTION_ICONS: Record<MilSection, IconName> = {
  overview: 'gauge', army: 'shield', navy: 'anchor', air: 'plane', equipment: 'radar',
  templates: 'layers', production: 'factory', logistics: 'road', commanders: 'politics', doctrine: 'radar',
};

const BRANCH_ART: Record<'army' | 'navy' | 'air', ArtKey> = { army: 'mbt', navy: 'frigate', air: 'fighter' };

function isAirUnit(u: Unit): boolean { return UNIT_AIR.includes(u.kind); }
function isNavalUnit(u: Unit): boolean { return UNIT_NAVAL.includes(u.kind); }
function isLandUnit(u: Unit): boolean { return !isAirUnit(u) && !isNavalUnit(u); }

function formationName(env: MilEnv, id: string, custom?: string | null, nameKey?: string | null): string {
  return custom || env.i18nT(nameKey ?? id);
}

function MilSectionTitle(props: { env: MilEnv; branch?: 'army' | 'navy' | 'air'; titleKey: string; subKey?: string; children?: ReactNode }) {
  const { t } = useI18n();
  return (
    <div className={`mil-section-title ${props.branch ? `branch-${props.branch}` : ''}`}>
      <div className="mil-section-title-main">
        {props.branch ? <BranchEmblem branch={props.branch} size={44} /> : <BranchEmblem branch="army" size={44} />}
        <div><h2>{t(props.titleKey)}</h2>{props.subKey && <p className="muted small">{t(props.subKey)}</p>}</div>
      </div>
      <div className="mil-section-title-actions">{props.children}</div>
    </div>
  );
}

function useMilEnv(goto: MilEnv['goto'], openOob: () => void, close: () => void, t: (k: string) => string): MilEnv | null {
  const { store, snap } = useCampaign();
  const { camp, view, tag } = useSystems();
  if (!camp?.loaded || !view || !camp.catalog || !snap.projection) return null;
  return { tag, view, cat: camp.catalog, camp, projection: snap.projection, store, goto, openOob, close, i18nT: t };
}

// ---------------------------------------------------------------------------------------------
// Overview
// ---------------------------------------------------------------------------------------------
function OverviewSection({ env }: { env: MilEnv }) {
  const { t, num } = useI18n();
  const state = env.store.getSnapshot().state;
  const units = Object.values(state.units).filter((u) => u.tag === env.tag);
  const armies = Object.values(state.armies).filter((a) => a.tag === env.tag).sort((a, b) => a.id.localeCompare(b.id));
  const land = units.filter(isLandUnit); const air = units.filter(isAirUnit); const naval = units.filter(isNavalUnit);
  const avgReadiness = env.view.formations.length ? Math.round(env.view.formations.reduce((n, f) => n + f.readiness.readiness, 0) / env.view.formations.length) : 100;
  const personnel = env.view.formations.reduce((n, f) => n + (env.camp.templates?.[f.templateId]?.derived[String(f.templateRev)]?.personnel ?? 0), 0);
  const shortCats = new Map<string, number>();
  for (const f of env.view.formations) for (const c of f.readiness.categories) if (c.short > 0) shortCats.set(c.category, (shortCats.get(c.category) ?? 0) + c.short);
  const general = roleCharacter(env.tag, 'general'); const defence = roleCharacter(env.tag, 'defence');
  const lines = env.view.lines.filter((l) => l.active);
  const countryProj = env.projection.countries.find((c) => c.tag === env.tag);
  const branchStats = (list: Unit[]) => ({
    count: list.length,
    readiness: list.length ? Math.round(list.reduce((n, u) => n + u.supply, 0) / list.length) : 100,
  });
  const alerts: Array<{ key: string; text: string; target: MilSection }> = [];
  for (const f of env.view.formations) if (f.readiness.readiness < 85) alerts.push({ key: `readiness-${f.id}`, text: `${f.customName || t(f.nameKey ?? f.id)} · ${t('military.readiness')} ${f.readiness.readiness}%`, target: 'logistics' });
  for (const [cat, n] of shortCats) alerts.push({ key: `short-${cat}`, text: `${t(cat)} · ${t('mil.logistics.shortfall')} ${num(n)}`, target: 'logistics' });
  const activeBranches: Array<{ id: 'army' | 'navy' | 'air'; target: MilSection; title: string; count: number; sub: string; readiness: number }> = [
    { id: 'army', target: 'army', title: t('military.army'), count: env.view.formations.length, sub: t('mil.overview.formationsUnits', { formations: env.view.formations.length, units: land.length }), readiness: avgReadiness },
    { id: 'navy', target: 'navy', title: t('mil.navy.title'), count: naval.length, sub: t('mil.overview.ships', { count: naval.length }), readiness: branchStats(naval).readiness },
    { id: 'air', target: 'air', title: t('mil.air.title'), count: air.length, sub: t('mil.overview.aircraft', { count: air.length }), readiness: branchStats(air).readiness },
  ];
  return (
    <div className="mil-overview" data-testid="mil-section-overview">
      <div className="mil-overview-hero">
        <div className="mil-hero-command">
          <div className="mil-hero-kicker">{t('mil.overview.headquarters')}</div>
          <h2>{t(`country.${env.tag}`)} <span>{t('military.title')}</span></h2>
          <div className="mil-hero-stats">
            <div><span>{t('mil.overview.formations')}</span><b>{num(env.view.formations.length)}</b></div>
            <div><span>{t('mil.overview.personnel')}</span><b>{num(personnel)}</b></div>
            <div><span>{t('military.readiness')}</span><b>{avgReadiness}%</b></div>
            <div><span>{t('mil.overview.units')}</span><b>{num(units.length)}</b></div>
            <div><span>{t('mil.overview.trainingLevel')}</span><b>{countryProj?.trainingLevel ?? 0}/3</b></div>
          </div>
          <div className="mil-hero-readiness"><StatBar value={avgReadiness} tone={avgReadiness < 75 ? 'bad' : avgReadiness < 90 ? 'warn' : ''} /><span>{t('mil.overview.readinessLine', { value: avgReadiness })}</span></div>
        </div>
        <div className="mil-hero-portrait">
          {general && <Portrait character={general} size={112} eager onClick={() => uiStore.openCharacter(general.id)} />}
          <div><strong>{general?.name ?? t('military.unassigned')}</strong><span className="muted small">{t('military.highCommand')}</span>{defence && <span className="small muted">{defence.name} · {t('role.defence')}</span>}</div>
        </div>
      </div>

      <div className="mil-branch-cards">
        {activeBranches.map((b) => (
          <button key={b.id} type="button" className={`mil-branch-card branch-${b.id}`} data-testid={`mil-overview-branch-${b.id}`} onClick={() => env.goto(b.target)}>
            <div className="mil-branch-card-art"><EquipmentArt artKey={BRANCH_ART[b.id]} technical={false} /></div>
            <div className="mil-branch-card-body">
              <div className="mil-branch-card-head"><BranchEmblem branch={b.id} size={34} /><strong>{b.title}</strong><span className="badge">{num(b.count)}</span></div>
              <p className="muted small">{b.sub}</p>
              <div className="mil-branch-meter"><StatBar value={b.readiness} /><span>{b.readiness}%</span></div>
            </div>
          </button>
        ))}
      </div>

      <div className="mil-overview-grid">
        <section className="mil-panel-block" data-testid="mil-overview-alerts">
          <div className="mil-panel-head-row"><h3><Icon name="warning" size={14} /> {t('mil.overview.alerts')}</h3><span className="badge partial">{alerts.length}</span></div>
          {alerts.length === 0 ? <p className="muted small">{t('mil.overview.noProblems')}</p> : (
            <ul className="mil-alert-list">
              {alerts.slice(0, 8).map((a) => (
                <li key={a.key}><button type="button" onClick={() => env.goto(a.target)}><span>{a.text}</span><Icon name="arrowRight" size={13} /></button></li>
              ))}
            </ul>
          )}
          <div className="mil-panel-head-row"><h3>{t('mil.overview.production')}</h3><button type="button" className="btn small" onClick={() => env.goto('production')}>{t('mil.overview.open')}</button></div>
          {lines.length === 0 ? <p className="muted small">{t('mil.overview.noLines')}</p> : (
            <ul className="mil-mini-lines">
              {lines.slice(0, 4).map((l) => {
                const d = env.view.designs.find((x) => x.id === l.designId);
                return <li key={l.id}><EquipmentArt category={d?.category} technical={false} /><span><strong>{d?.label ?? l.designId}</strong><small className="muted">{l.unitsPerWeek}{t('design.perWeek')} · {t('design.produced')} {num(l.produced)}</small></span></li>;
              })}
            </ul>
          )}
        </section>
        <section className="mil-panel-block" data-testid="mil-overview-deployment">
          <div className="mil-panel-head-row"><h3>{t('mil.overview.deployment')}</h3><button type="button" className="btn small" onClick={() => env.openOob()}>{t('military.orderOfBattle')}</button></div>
          {armies.length === 0 ? <p className="muted small">{t('mil.commanders.noArmies')}</p> : (
            <div className="mil-army-strip">
              {armies.map((a) => {
                const cmdr = armyCommander(state, a);
                const au = a.unitIds.map((id) => state.units[id]).filter(Boolean);
                const landHere = au.filter(isLandUnit).length;
                return (
                  <button key={a.id} type="button" className="mil-army-chip" data-testid={`mil-overview-army-${a.id}`} onClick={() => env.goto('army')}>
                    {cmdr && <Portrait character={cmdr} size={34} />}
                    <span><strong>{t(a.nameKey)}</strong><small className="muted">{num(au.length)} {t('military.divisions')} · {num(landHere)} {t('military.army')}</small></span>
                  </button>
                );
              })}
            </div>
          )}
          <div className="mil-panel-head-row"><h3>{t('mil.overview.equipment')}</h3><button type="button" className="btn small" onClick={() => env.goto('equipment', { armory: true })}>{t('mil.overview.armory')}</button></div>
          <div className="mil-featured-strip">
            {(['mbt', 'fighter', 'frigate', 'sam'] as ArtKey[]).map((k) => (
              <button key={k} type="button" className="mil-featured-tile" onClick={() => env.goto('equipment')}><EquipmentArt artKey={k} technical={false} /><span>{t(EQUIPMENT_ART[k].labelKey)}</span></button>
            ))}
          </div>
        </section>
      </div>
      <div className="mil-quick-actions">
        <button type="button" className="btn primary" data-testid="mil-overview-open-equipment" onClick={() => env.goto('equipment')}>{t('mil.overview.openDesigner')}</button>
        <button type="button" className="btn" onClick={() => env.goto('templates')}>{t('mil.overview.division')}</button>
        <button type="button" className="btn" onClick={() => env.goto('production')}>{t('mil.nav.production')}</button>
        <button type="button" className="btn" onClick={() => env.goto('logistics')}>{t('mil.nav.logistics')}</button>
        <button type="button" className="btn" onClick={() => env.openOob()}>{t('military.orderOfBattle')}</button>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Army / Navy / Air branch workspaces
// ---------------------------------------------------------------------------------------------
function BranchSection({ env, branch }: { env: MilEnv; branch: 'army' | 'navy' | 'air' }) {
  const { t, num, money } = useI18n();
  const state = env.store.getSnapshot().state;
  const units = Object.values(state.units).filter((u) => u.tag === env.tag && (branch === 'army' ? isLandUnit(u) : branch === 'air' ? isAirUnit(u) : isNavalUnit(u)));
  const armies = Object.values(state.armies).filter((a) => a.tag === env.tag).sort((a, b) => a.id.localeCompare(b.id));
  const branchTemplates = new Set<string>();
  for (const tpl of Object.values(env.camp.templates ?? {})) {
    if ((branch === 'navy' && tpl.tags.includes('naval')) || (branch === 'air' && tpl.tags.includes('air')) || (branch === 'army' && !tpl.tags.includes('naval') && !tpl.tags.includes('air'))) branchTemplates.add(tpl.id);
  }
  const formations = env.view.formations.filter((f) => branchTemplates.has(f.templateId));
  const designs = env.view.designs.filter((d) => (branch === 'navy' ? ['equipment.frigate', 'equipment.carrier', 'equipment.submarine'].includes(d.category) : branch === 'air' ? ['equipment.fighter', 'equipment.helicopter'].includes(d.category) : !['equipment.frigate', 'equipment.carrier', 'equipment.submarine', 'equipment.fighter', 'equipment.helicopter'].includes(d.category)));
  const avgReady = formations.length ? Math.round(formations.reduce((n, f) => n + f.readiness.readiness, 0) / formations.length) : (units.length ? Math.round(units.reduce((n, u) => n + u.supply, 0) / units.length) : 100);
  const branchTitle = branch === 'army' ? 'mil.army.title' : branch === 'navy' ? 'mil.navy.title' : 'mil.air.title';
  const [selectedFormation, setSelectedFormation] = useState<string>('');
  const selected = formations.find((f) => f.id === selectedFormation) ?? formations[0];
  const run = (op: string, args: Record<string, unknown>) => { void env.store.systemCommand(op, args); };
  return (
    <div className={`mil-branch-workspace branch-${branch}`} data-testid={`mil-section-${branch}`}>
      <MilSectionTitle env={env} branch={branch} titleKey={branchTitle} subKey={`mil.${branch}.subtitle`}>
        <button type="button" className="btn small" data-testid={`mil-${branch}-open-designer`} onClick={() => env.goto('equipment')}>{t('mil.branch.openDesigner')}</button>
        <button type="button" className="btn small" onClick={() => env.goto('templates')}>{t('mil.overview.division')}</button>
        <button type="button" className="btn small" onClick={() => env.openOob()}>{t('military.orderOfBattle')}</button>
      </MilSectionTitle>
      <div className="mil-branch-summary-row">
        <div className="mil-summary-card"><span>{t('mil.branch.strength')}</span><b>{num(units.length)}</b><small>{branch === 'army' ? t('mil.branch.formationsCount', { count: formations.length }) : branch === 'navy' ? t('mil.overview.ships', { count: units.length }) : t('mil.overview.aircraft', { count: units.length })}</small></div>
        <div className="mil-summary-card"><span>{t('military.readiness')}</span><b>{avgReady}%</b><StatBar value={avgReady} tone={avgReady < 75 ? 'bad' : avgReady < 90 ? 'warn' : ''} /></div>
        <div className="mil-summary-card"><span>{t('mil.branch.designs')}</span><b>{num(designs.length)}</b><small>{t('mil.branch.designsSub')}</small></div>
        <div className="mil-summary-card mil-summary-art"><EquipmentArt artKey={BRANCH_ART[branch]} technical={false} /></div>
      </div>
      <div className="mil-branch-layout">
        <section className="mil-panel-block">
          <div className="mil-panel-head-row"><h3>{branch === 'army' ? t('mil.overview.deployment') : branch === 'navy' ? t('mil.navy.fleets') : t('mil.air.wings')}</h3><span className="muted small">{t('mil.branch.locateHint')}</span></div>
          {armies.length === 0 && formations.length === 0 && <p className="muted small">{t('mil.branch.noUnits')}</p>}
          <div className="mil-formation-cards">
            {armies.map((a) => {
              const au = a.unitIds.map((id) => state.units[id]).filter(Boolean);
              const branchUnits = au.filter((u) => branch === 'army' ? isLandUnit(u) : branch === 'air' ? isAirUnit(u) : isNavalUnit(u));
              if (branchUnits.length === 0) return null;
              const cmdr = armyCommander(state, a);
              return (
                <div key={a.id} className="mil-branch-unit-card" data-testid={`mil-${branch}-unit-${a.id}`}>
                  <div className="row-between"><strong>{t(a.nameKey)}</strong><span className="badge ok"><Flag tag={env.tag} size={12} /> {t('military.taskForce')}</span></div>
                  <div className="mil-unit-commander">{cmdr && <Portrait character={cmdr} size={38} />}<span><b>{cmdr?.name ?? t('military.unassigned')}</b><small className="muted">{cmdr ? t(`role.${cmdr.role}`) : ''}</small></span></div>
                  <div className="mil-unit-tags">{branchUnits.map((u) => <span key={u.id} className="eq-pill">{t(UNIT_LABEL_KEYS[u.kind] ?? u.nameKey)} · {u.supply}%</span>)}</div>
                  <div className="button-row"><button type="button" className="btn small" onClick={() => { const u = branchUnits[0]; if (u) { uiStore.focusMap(u.x, u.y, 5.4); uiStore.closeMilitary(); } }}>{t('military.locate')}</button><button type="button" className="btn small" onClick={() => env.openOob()}>{t('military.orderOfBattle')}</button></div>
                </div>
              );
            })}
            {formations.map((f) => {
              const tpl = env.camp.templates?.[f.templateId];
              return (
                <button type="button" key={f.id} className={`mil-branch-unit-card mil-formation-summary ${selected?.id === f.id ? 'selected' : ''}`} data-testid={`mil-${branch}-formation-${f.id}`} onClick={() => setSelectedFormation(f.id)}>
                  <div className="row-between"><strong>{formationName(env, f.id, f.customName, f.nameKey)}</strong><span className={`badge ${f.readiness.readiness >= 90 ? 'ok' : f.readiness.readiness >= 70 ? 'partial' : 'broken'}`}>{f.readiness.readiness}%</span></div>
                  <span className="muted small">{tpl ? t(tpl.nameKey ?? tpl.id) : f.templateId} · {t('mil.formation.personnel')} {num(tpl?.derived[String(f.templateRev)]?.personnel ?? 0)}</span>
                  <div className="mil-dyn-row"><span>{t('military.supply')} {f.supply}%</span><span>{t('military.fuel')} {f.fuel}%</span><span>{t('mil.logistics.training')} {f.training}%</span></div>
                </button>
              );
            })}
          </div>
        </section>
        <aside className="mil-panel-block">
          <div className="mil-panel-head-row"><h3>{t('mil.branch.designs')}</h3></div>
          <div className="mil-design-catalog">
            {designs.length === 0 && <p className="muted small">{t('mil.branch.noDesigns')}</p>}
            {designs.map((d) => (
              <div key={d.id} className="mil-design-card" data-testid={`mil-${branch}-design-${d.id}`}>
                <EquipmentArt category={d.category} technical={false} />
                <div className="row-between"><strong>{d.label} <span className="mono muted small">r{d.rev}</span></strong><span className={`badge ${d.status === 'production' ? 'ok' : d.status === 'retired' ? 'broken' : 'partial'}`}>{t(`design.status.${d.status}`)}</span></div>
                <div className="mil-design-stats">{Object.entries(d.stats.stats).slice(0, 4).map(([k, v]) => <span key={k} className="eq-pill">{t(`design.stat.${k}`)} <b>{num(v)}</b></span>)}</div>
                <div className="row-between small muted"><span>{t('design.cost')} {money(d.stats.costCents, true)}</span><span>{t('design.produced')} {num(d.produced)}</span></div>
              </div>
            ))}
          </div>
          {selected && (
            <div className="mil-selected-formation" data-testid={`mil-${branch}-selected-formation`}>
              <div className="mil-panel-head-row"><h3>{formationName(env, selected.id, selected.customName, selected.nameKey)}</h3><span className="mono muted small">{selected.id}</span></div>
              <div className="mil-formation-stats-grid">
                <div><span>{t('military.readiness')}</span><b>{selected.readiness.readiness}%</b><StatBar value={selected.readiness.readiness} /></div>
                <div><span>{t('military.supply')}</span><b>{selected.supply}%</b><StatBar value={selected.supply} /></div>
                <div><span>{t('military.fuel')}</span><b>{selected.fuel}%</b><StatBar value={selected.fuel} /></div>
                <div><span>{t('mil.logistics.training')}</span><b>{selected.training}%</b><StatBar value={selected.training} /></div>
              </div>
              <div className="button-row">
                <button type="button" className="btn small" data-testid="mil-branch-autofill" onClick={() => run('auto_fill', { tag: env.tag, formation: selected.id })}>{t('force.autofill')}</button>
                <button type="button" className="btn small" data-testid="mil-branch-resupply" disabled={(selected.resupplyCostCents ?? 0) > env.view.budgetCents || (selected.supply >= 100 && selected.fuel >= 100)} onClick={() => run('resupply_formation', { tag: env.tag, formation: selected.id })}>{t('force.resupply', { cost: money(selected.resupplyCostCents ?? 0, true) })}</button>
                <button type="button" className="btn small" onClick={() => env.goto('templates')}>{t('mil.overview.division')}</button>
              </div>
            </div>
          )}
        </aside>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Production
// ---------------------------------------------------------------------------------------------
function ProductionSection({ env }: { env: MilEnv }) {
  const { t, num, money, date, pct } = useI18n();
  const view = env.view;
  const [selectedDesign, setSelectedDesign] = useState('');
  const [rate, setRate] = useState('1');
  const designs = view.designs.filter((d) => d.status !== 'retired').slice().sort((a, b) => b.createdTick - a.createdTick || a.id.localeCompare(b.id));
  const design = designs.find((d) => d.id === selectedDesign) ?? designs[0];
  const lines = view.lines.slice().sort((a, b) => b.startedTick - a.startedTick || a.id.localeCompare(b.id));
  const industrial = view.industrial;
  const demand = useMemo(() => {
    const m = new Map<string, { short: number; formations: number; required: number; assigned: number }>();
    for (const f of view.formations) for (const c of f.readiness.categories) {
      const cur = m.get(c.category) ?? { short: 0, formations: 0, required: 0, assigned: 0 };
      cur.short += c.short; if (c.short > 0) cur.formations += 1;
      cur.required += c.required; cur.assigned += c.assigned; m.set(c.category, cur);
    }
    return [...m.entries()].filter(([, v]) => v.short > 0).sort((a, b) => b[1].short - a[1].short);
  }, [view.formations]);
  const start = async () => {
    if (!design) return;
    await env.store.systemCommand('start_production', { tag: env.tag, design: design.id, rate: Math.max(1, Math.min(50, Number(rate) || 1)) });
  };
  const stop = async (lineId: string) => { await env.store.systemCommand('stop_line', { tag: env.tag, line: lineId }); };
  return (
    <div className="mil-production" data-testid="mil-section-production">
      <MilSectionTitle env={env} titleKey="mil.production.title" subKey="mil.production.subtitle">
        <button type="button" className="btn small primary" data-testid="mil-production-open-designer" onClick={() => env.goto('equipment')}>{t('mil.branch.openDesigner')}</button>
      </MilSectionTitle>
      <div className="mil-production-layout">
        <section className="mil-panel-block">
          <div className="mil-panel-head-row"><h3>{t('mil.production.lines')}</h3><span className="muted small">{t('mil.production.capacityNote')}</span></div>
          {industrial && <p className="muted small" data-testid="mil-production-capacity" data-capacity={industrial.capacity} data-requested={industrial.requestedCapacity}>{t('design.capacityValue', { allocated: industrial.allocatedCapacity, capacity: industrial.capacity })} · {t('design.capacityRequested', { requested: industrial.requestedCapacity })}</p>}
          {lines.length === 0 && <p className="muted small" data-testid="mil-production-empty">{t('mil.production.noLines')}</p>}
          <div className="mil-production-lines">
            {lines.map((l) => {
              const d = view.designs.find((x) => x.id === l.designId);
              return (
                <div key={l.id} className={`mil-production-line ${l.active ? 'active' : ''}`} data-testid={`mil-production-line-${l.id}`}>
                  <div className="mil-line-art"><EquipmentArt category={d?.category} technical={false} /></div>
                  <div className="mil-line-copy">
                    <div className="row-between"><strong>{d?.label ?? l.designId}</strong><span className={`badge ${l.active ? 'ok' : ''}`}>{l.active ? t('design.running') : t('design.stopped')}</span></div>
                    <span className="muted small">{d ? t(`designer.category.${d.category}`) : ''} · {l.unitsPerWeek}{t('design.perWeek')} · {pct(l.efficiencyBps, 0)} · {t('design.forecastUnits', { units: l.forecastUnitsPerWeek })} · {t('design.produced')} {num(l.produced)}</span>
                    <div className="mil-line-progress"><StatBar value={Math.min(100, l.produced * 8)} /><span className="muted small">{t('mil.production.paid')} {money(l.paidCents, true)}</span></div>
                  </div>
                  <div className="mil-line-actions">
                    {l.active ? <button type="button" className="btn small" data-testid={`mil-production-stop-${l.id}`} onClick={() => void stop(l.id)}>{t('mil.production.stop')}</button> : null}
                  </div>
                </div>
              );
            })}
          </div>
          <div className="mil-panel-head-row"><h3>{t('mil.production.start')}</h3></div>
          <div className="mil-production-start">
            <label className="field inline small"><span>{t('mil.production.selectDesign')}</span><select data-testid="mil-production-design" value={design?.id ?? ''} onChange={(e) => setSelectedDesign(e.target.value)}>{designs.map((d) => <option key={d.id} value={d.id}>{d.label} r{d.rev}</option>)}</select></label>
            <label className="field inline small"><span>{t('mil.production.rate')}</span><input type="number" min={1} max={50} value={rate} data-testid="mil-production-rate" onChange={(e) => setRate(e.target.value)} /></label>
            <button type="button" className="btn small primary" data-testid="mil-production-start" disabled={!design || view.lines.some((l) => l.designId === design.id && l.active)} onClick={() => void start()}>{t('mil.production.start')}</button>
          </div>
        </section>
        <aside className="mil-panel-block">
          <div className="mil-panel-head-row"><h3>{t('mil.production.demand')}</h3><span className="badge partial">{demand.length}</span></div>
          {demand.length === 0 ? <p className="muted small">{t('mil.production.noDemand')}</p> : (
            <div className="mil-demand-list">
              {demand.map(([cat, v]) => {
                const candidate = designs.find((d) => d.category === cat);
                const line = candidate ? view.lines.find((l) => l.designId === candidate.id && l.active) : undefined;
                const weeks = Math.ceil(v.short / Math.max(1, line?.forecastUnitsPerWeek ?? line?.unitsPerWeek ?? 1));
                return (
                  <div key={cat} className="mil-demand-card" data-testid={`mil-production-demand-${cat}`}>
                    <EquipmentArt category={cat} technical={false} />
                    <div className="mil-demand-copy">
                      <strong>{t(cat)}</strong>
                      <span className="muted small">{t('mil.production.shortfall', { n: num(v.short), formations: v.formations })}</span>
                      <span className="muted small">{t('mil.production.fulfil', { date: date((env.camp.tick ?? 0) + weeks * 7) })}</span>
                    </div>
                    <button type="button" className="btn small" onClick={() => env.goto('equipment')}>{t('mil.production.startingFromShortage')}</button>
                  </div>
                );
              })}
            </div>
          )}
        </aside>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Logistics & readiness
// ---------------------------------------------------------------------------------------------
function LogisticsSection({ env }: { env: MilEnv }) {
  const { t, num, money } = useI18n();
  const [filter, setFilter] = useState<string>('all');
  const formations = env.view.formations.slice().sort((a, b) => a.readiness.readiness - b.readiness.readiness || a.id.localeCompare(b.id));
  const shortages = useMemo(() => {
    const m = new Map<string, { short: number; required: number; assigned: number; formations: number }>();
    for (const f of env.view.formations) for (const c of f.readiness.categories) {
      const cur = m.get(c.category) ?? { short: 0, required: 0, assigned: 0, formations: 0 };
      cur.short += c.short; cur.required += c.required; cur.assigned += c.assigned; if (c.short > 0) cur.formations += 1;
      m.set(c.category, cur);
    }
    return [...m.entries()].filter(([, v]) => v.short > 0).sort((a, b) => b[1].short - a[1].short);
  }, [env.view.formations]);
  const reserveByCat: Record<string, number> = {};
  for (const [mid, qty] of Object.entries(env.view.stockpile)) {
    const m = env.cat.equipment[mid]; if (!m) continue;
    reserveByCat[m.category] = (reserveByCat[m.category] ?? 0) + qty;
  }
  const visible = filter === 'all' ? formations : formations.filter((f) => f.readiness.categories.some((c) => c.category === filter && c.short > 0));
  const run = (op: string, args: Record<string, unknown>) => { void env.store.systemCommand(op, args); };
  return (
    <div className="mil-logistics" data-testid="mil-section-logistics">
      <MilSectionTitle env={env} titleKey="mil.logistics.title" subKey="mil.logistics.subtitle">
        <button type="button" className="btn small" onClick={() => env.goto('templates')}>{t('mil.overview.division')}</button>
        <button type="button" className="btn small" onClick={() => env.openOob()}>{t('military.orderOfBattle')}</button>
      </MilSectionTitle>
      <div className="mil-logistics-layout">
        <aside className="mil-panel-block">
          <div className="mil-panel-head-row"><h3>{t('mil.logistics.shortages')}</h3><span className="badge partial">{shortages.length}</span></div>
          {shortages.length === 0 ? <p className="muted small">{t('mil.logistics.noShortages')}</p> : (
            <div className="mil-shortage-list">
              {shortages.map(([cat, v]) => (
                <button type="button" key={cat} className={`mil-shortage-card ${filter === cat ? 'active' : ''}`} data-testid={`mil-logistics-shortage-${cat}`} onClick={() => setFilter(filter === cat ? 'all' : cat)}>
                  <EquipmentArt category={cat} technical={false} />
                  <div><strong>{t(cat)}</strong><span className="warn-text small">{t('mil.logistics.shortfall')} {num(v.short)}</span><span className="muted small">{t('mil.logistics.affectedFormations', { count: v.formations })} · {t('mil.armory.reserve')} {num(reserveByCat[cat] ?? 0)}</span></div>
                </button>
              ))}
            </div>
          )}
          <div className="mil-panel-head-row"><h3>{t('mil.logistics.summary')}</h3><button type="button" className={`btn small ${filter === 'all' ? 'active' : ''}`} onClick={() => setFilter('all')}>{t('mil.logistics.all')}</button></div>
        </aside>
        <section className="mil-panel-block">
          <div className="mil-panel-head-row"><h3>{t('mil.logistics.formations')}</h3><span className="muted small">{t('mil.logistics.sortedByReadiness')}</span></div>
          <div className="mil-logistics-list">
            {visible.map((f) => {
              const tpl = env.camp.templates?.[f.templateId];
              return (
                <div key={f.id} className={`mil-logistics-card ${f.readiness.readiness < 85 ? 'warn' : ''}`} data-testid={`mil-logistics-form-${f.id}`} data-readiness={f.readiness.readiness}>
                  <div className="mil-logistics-card-head">
                    <div><strong>{formationName(env, f.id, f.customName, f.nameKey)}</strong><span className="muted small">{tpl ? t(tpl.nameKey ?? tpl.id) : f.templateId} · {f.id}</span></div>
                    <span className={`badge ${f.readiness.readiness >= 90 ? 'ok' : f.readiness.readiness >= 75 ? 'partial' : 'broken'}`}>{t('military.readiness')} {f.readiness.readiness}%</span>
                  </div>
                  <div className="mil-logistics-bars">
                    <div><span>{t('military.supply')}</span><StatBar value={f.supply} /><b>{f.supply}%</b></div>
                    <div><span>{t('military.fuel')}</span><StatBar value={f.fuel} /><b>{f.fuel}%</b></div>
                    <div><span>{t('mil.logistics.training')}</span><StatBar value={f.training} /><b>{f.training}%</b></div>
                  </div>
                  {f.readiness.categories.filter((c) => c.short > 0).length > 0 && (
                    <div className="mil-logistics-short-row">
                      {f.readiness.categories.filter((c) => c.short > 0).map((c) => <span key={c.category} className="eq-pill short">{t(c.category)} {num(c.assigned)}/{num(c.required)} · {t('mil.formation.shortage', { count: num(c.short) })}</span>)}
                    </div>
                  )}
                  <div className="button-row">
                    <button type="button" className="btn small" data-testid={`mil-logistics-autofill-${f.id}`} onClick={() => run('auto_fill', { tag: env.tag, formation: f.id })}>{t('force.autofill')}</button>
                    <button type="button" className="btn small" data-testid={`mil-logistics-resupply-${f.id}`} disabled={(f.resupplyCostCents ?? 0) > env.view.budgetCents || (f.supply >= 100 && f.fuel >= 100)} onClick={() => run('resupply_formation', { tag: env.tag, formation: f.id })}>{t('force.resupply', { cost: money(f.resupplyCostCents ?? 0, true) })}</button>
                    <button type="button" className="btn small" onClick={() => env.goto('production')}>{t('mil.nav.production')}</button>
                  </div>
                </div>
              );
            })}
            {visible.length === 0 && <p className="muted small">{t('mil.logistics.allReady')}</p>}
          </div>
        </section>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Commanders
// ---------------------------------------------------------------------------------------------
function CommandersSection({ env }: { env: MilEnv }) {
  const { t, num } = useI18n();
  const state = env.store.getSnapshot().state;
  const roster = charactersOf(env.tag);
  const armies = Object.values(state.armies).filter((a) => a.tag === env.tag).sort((a, b) => a.id.localeCompare(b.id));
  const general = roleCharacter(env.tag, 'general');
  const [assignPick, setAssignPick] = useState<Record<string, string>>({});
  const commanders = roster.filter((c) => c.role === 'general' || c.role === 'defence');
  return (
    <div className="mil-commanders" data-testid="mil-section-commanders">
      <MilSectionTitle env={env} titleKey="mil.commanders.title" subKey="mil.commanders.subtitle">
        <button type="button" className="btn small" onClick={() => env.openOob()}>{t('military.orderOfBattle')}</button>
      </MilSectionTitle>
      <div className="mil-commanders-layout">
        <section className="mil-panel-block">
          <div className="mil-panel-head-row"><h3>{t('mil.commanders.armyCommand')}</h3><span className="muted small">{t('mil.commanders.assignHint')}</span></div>
          {armies.length === 0 && <p className="muted small">{t('mil.commanders.noArmies')}</p>}
          <div className="mil-army-command-list">
            {armies.map((a) => {
              const cur = armyCommander(state, a);
              const pick = assignPick[a.id] ?? cur?.id ?? general?.id ?? commanders[0]?.id ?? '';
              const units = a.unitIds.map((id) => state.units[id]).filter(Boolean);
              return (
                <div key={a.id} className="mil-army-command-card" data-testid={`mil-commander-${a.id}`}>
                  <div className="mil-command-portrait">{cur ? <Portrait character={cur} size={62} /> : <div className="mil-portrait-empty">—</div>}</div>
                  <div className="mil-command-copy">
                    <strong>{t(a.nameKey)}</strong>
                    <span className="muted small">{cur ? `${cur.name} · ${t(`role.${cur.role}`)}` : t('military.unassigned')} · {num(units.length)} {t('military.divisions')}</span>
                    <div className="mil-command-assign">
                      <select aria-label={t('mil.commanders.assign')} data-testid={`mil-commander-select-${a.id}`} value={pick} onChange={(e) => setAssignPick((p) => ({ ...p, [a.id]: e.target.value }))}>
                        {commanders.map((c) => <option key={c.id} value={c.id}>{c.name} · {t(`role.${c.role}`)}</option>)}
                      </select>
                      <button type="button" className="btn small primary" data-testid={`mil-commander-assign-${a.id}`} onClick={() => { if (pick) env.store.assignCommander(a.id, pick); }}>{t('mil.commanders.assign')}</button>
                      <button type="button" className="btn small" onClick={() => { const u = units[0]; if (u) { uiStore.focusMap(u.x, u.y, 5.4); uiStore.closeMilitary(); } }}>{t('military.locate')}</button>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </section>
        <aside className="mil-panel-block">
          <div className="mil-panel-head-row"><h3>{t('mil.commanders.highCommand')}</h3></div>
          <div className="mil-high-command">
            {roster.filter((c) => ['leader', 'deputy', 'defence', 'general', 'finance', 'foreign'].includes(c.role)).map((c) => (
              <div key={c.id} className="mil-roster-card" data-testid={`mil-roster-${c.id}`}>
                <Portrait character={c} size={50} onClick={() => uiStore.openCharacter(c.id)} />
                <div><strong>{c.name}</strong><span className="muted small">{t(`role.${c.role}`)} · {t('military.commandScore')} {c.stats.mil}/10</span><div className="mil-trait-row">{c.traits.map((tr) => <span key={tr} className="eq-pill">{t(`trait.${tr}`)}</span>)}</div></div>
                {(c.role === 'general' || c.role === 'defence') && <button type="button" className="btn small" data-testid={`mil-appoint-${c.role}`} onClick={() => env.store.appointMinister(env.tag, c.role as 'general' | 'defence', c.id)}>{t('mil.commanders.appoint')}</button>}
              </div>
            ))}
          </div>
        </aside>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Doctrine & research
// ---------------------------------------------------------------------------------------------
function DoctrineSection({ env }: { env: MilEnv }) {
  const { t } = useI18n();
  const country = env.projection.countries.find((c) => c.tag === env.tag);
  const research = env.view.research.current;
  const slots = env.view.research.slots ?? (research ? [research] : []);
  const capacity = env.view.research.capacity ?? 1;
  const currentYear = Number.parseInt((env.camp?.today ?? '2000-01-01').slice(0, 4), 10) || 2000;
  const techs = env.cat.techs.slice().sort((a, b) => a.days - b.days || a.id.localeCompare(b.id));
  const done = new Set(env.view.techs);
  const available = techs.filter((t) => !done.has(t.id) && t.year <= currentYear && t.prerequisites.every((p) => done.has(p)));
  const start = async (id: string) => { await env.store.systemCommand('set_research', { tag: env.tag, tech: id }); };
  return (
    <div className="mil-doctrine" data-testid="mil-section-doctrine">
      <MilSectionTitle env={env} titleKey="mil.doctrine.title" subKey="mil.doctrine.subtitle">
        <span className="badge ok">{t('mil.doctrine.trainingLevel', { level: country?.trainingLevel ?? 0 })}</span>
      </MilSectionTitle>
      <div className="mil-doctrine-layout">
        <section className="mil-panel-block">
          <div className="mil-panel-head-row"><h3>{t('mil.doctrine.current')}</h3><span className="muted small">{env.view.techs.length}/{env.cat.techs.length} · {t('research.slotsLabel', { used: slots.length, capacity })}</span></div>
          {slots.length > 0 ? (
            <div data-testid="mil-doctrine-active">
              {slots.map((rid) => {
                const def = env.cat.techs.find((x) => x.id === rid);
                if (!def) return null;
                const p = env.view.research.progress[rid] ?? 0;
                return (
                  <div key={rid} className="mil-research-current" data-testid={`mil-doctrine-slot-${rid}`}>
                    <div className="row-between"><strong>{t(def.nameKey)}</strong><span className="mono small">{p} / {def.days} {t('research.days')}</span></div>
                    <StatBar value={(p / Math.max(1, def.days)) * 100} />
                    <p className="muted small">{t(def.summaryKey)}</p>
                  </div>
                );
              })}
            </div>
          ) : <p className="muted small">{t('research.none')}</p>}
          <div className="mil-panel-head-row"><h3>{t('mil.doctrine.available')}</h3><span className="badge partial">{available.length}</span></div>
          <div className="mil-tech-list">
            {available.map((tech) => (
              <div key={tech.id} className="mil-tech-card" data-testid={`mil-tech-${tech.id}`}>
                <div className="mil-tech-icon"><BranchEmblem branch="air" size={32} /></div>
                <div className="mil-tech-copy"><strong>{t(tech.nameKey)}</strong><span className="muted small">{t(tech.summaryKey)}</span><span className="mono muted small">{tech.days} {t('research.days')} · {t('mil.doctrine.unlocks')}: {tech.unlocks.length}</span></div>
                <button type="button" className="btn small primary" disabled={slots.includes(tech.id) || slots.length >= capacity} onClick={() => void start(tech.id)}>{slots.includes(tech.id) ? t('research.active') : slots.length >= capacity ? t('research.slotsFull') : t('research.start')}</button>
              </div>
            ))}
            {available.length === 0 && <p className="muted small">{t('mil.doctrine.allResearched')}</p>}
          </div>
        </section>
        <aside className="mil-panel-block">
          <div className="mil-panel-head-row"><h3>{t('mil.doctrine.unlocked')}</h3></div>
          <div className="mil-unlocked-list">
            {techs.filter((x) => done.has(x.id)).map((tech) => (
              <div key={tech.id} className="mil-unlocked-row" data-testid={`mil-tech-done-${tech.id}`}><span className="badge ok">✓</span><div><strong>{t(tech.nameKey)}</strong><span className="muted small">{t(tech.summaryKey)}</span></div></div>
            ))}
          </div>
          <div className="mil-doctrine-note"><EquipmentArt artKey="fighter" technical={false} /><div><strong>{t('mil.doctrine.designLink')}</strong><span className="muted small">{t('mil.doctrine.designLinkBody')}</span><button type="button" className="btn small" onClick={() => env.goto('equipment')}>{t('mil.branch.openDesigner')}</button></div></div>
        </aside>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Order of Battle — interactive command hierarchy
// ---------------------------------------------------------------------------------------------
interface OobNode {
  id: string; kind: 'command' | 'branch' | 'army' | 'unit' | 'formation'; branch: 'army' | 'navy' | 'air';
  title: string; sub?: string; badge?: string; armyId?: string; unit?: Unit; formationId?: string; commanderId?: string; childrenIds: string[];
}
function OrderOfBattle({ env, onClose }: { env: MilEnv; onClose: () => void }) {
  const { t, num } = useI18n();
  const state = env.store.getSnapshot().state;
  const defaultZoom = typeof window !== 'undefined' && window.innerWidth < 1500 ? 0.82 : 1;
  const [zoom, setZoom] = useState(defaultZoom);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [query, setQuery] = useState('');
  const [table, setTable] = useState(false);
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [selectedId, setSelectedId] = useState<string>('');
  const [dragOver, setDragOver] = useState<string>('');
  const [dragUnit, setDragUnit] = useState<string>('');
  const [notice, setNotice] = useState('');
  const leader = leaderFor(env.tag, env.cat.countries?.find((c) => c.tag === env.tag));
  const allNodes = useMemo(() => {
    const nodes: Record<string, OobNode> = {};
    const rootId = `root-${env.tag}`;
    nodes[rootId] = { id: rootId, kind: 'command', branch: 'army', title: t(`country.${env.tag}`), sub: t('mil.oob.nationalCommand'), commanderId: leader?.id, childrenIds: [`branch-army`, `branch-navy`, `branch-air`] };
    const branches: Array<{ id: string; branch: 'army' | 'navy' | 'air'; title: string; emblem: ReactNode }> = [
      { id: 'branch-army', branch: 'army', title: t('military.army'), emblem: <BranchEmblem branch="army" size={30} /> },
      { id: 'branch-navy', branch: 'navy', title: t('mil.navy.title'), emblem: <BranchEmblem branch="navy" size={30} /> },
      { id: 'branch-air', branch: 'air', title: t('mil.air.title'), emblem: <BranchEmblem branch="air" size={30} /> },
    ];
    const armies = Object.values(state.armies).filter((a) => a.tag === env.tag).sort((a, b) => a.id.localeCompare(b.id));
    for (const b of branches) {
      nodes[b.id] = { id: b.id, kind: 'branch', branch: b.branch, title: b.title, sub: t('mil.oob.branchNode'), childrenIds: [] as string[] };
    }
    for (const a of armies) {
      const au = a.unitIds.map((id) => state.units[id]).filter(Boolean);
      const navalUnits = au.filter(isNavalUnit);
      const airUnits = au.filter(isAirUnit);
      const targetBranch = au.length > 0 && navalUnits.length === au.length ? 'branch-navy' : au.length > 0 && airUnits.length === au.length ? 'branch-air' : 'branch-army';
      const branchKind: 'navy' | 'air' | 'army' = targetBranch === 'branch-navy' ? 'navy' : targetBranch === 'branch-air' ? 'air' : 'army';
      const cmdr = armyCommander(state, a);
      nodes[a.id] = { id: a.id, kind: 'army', branch: branchKind, title: t(a.nameKey), sub: `${num(au.length)} ${t('military.divisions')}`, badge: au.length ? `${Math.round(au.reduce((n, u) => n + u.supply, 0) / au.length)}%` : '—', armyId: a.id, commanderId: cmdr?.id, childrenIds: au.map((u) => u.id) };
      nodes[targetBranch].childrenIds.push(a.id);
      for (const u of au) {
        nodes[u.id] = { id: u.id, kind: 'unit', branch: branchKind, title: t(UNIT_LABEL_KEYS[u.kind] ?? u.nameKey), sub: `${t('gallery.unit.' + u.kind)} · ${t('mil.oob.supply', { value: u.supply })}`, badge: `${u.supply}%`, armyId: a.id, unit: u, childrenIds: [] };
      }
    }
    for (const f of env.view.formations) {
      const tpl = env.camp.templates?.[f.templateId];
      const branch: 'army' | 'navy' | 'air' = tpl?.tags.includes('naval') ? 'navy' : tpl?.tags.includes('air') ? 'air' : 'army';
      const tb = `branch-${branch}`;
      const id = `form-${f.id}`;
      nodes[id] = { id, kind: 'formation', branch, title: formationName(env, f.id, f.customName, f.nameKey), sub: `${tpl ? t(tpl.nameKey ?? tpl.id) : f.templateId} · ${t('military.readiness')} ${f.readiness.readiness}%`, badge: `${f.readiness.readiness}%`, formationId: f.id, childrenIds: [] };
      nodes[tb].childrenIds.push(id);
    }
    for (const b of branches) {
      if (nodes[b.id].childrenIds.length === 0) nodes[b.id].sub = t('mil.branch.noUnits');
    }
    return nodes;
  }, [env, state, t, leader]);
  const rootId = `root-${env.tag}`;
  const visibleMatches = (node: OobNode): boolean => {
    if (!query.trim()) return true;
    const q = query.trim().toLowerCase();
    if (`${node.title} ${node.sub ?? ''}`.toLowerCase().includes(q)) return true;
    return node.childrenIds.some((id) => allNodes[id] && visibleMatches(allNodes[id]));
  };
  const selected = allNodes[selectedId] ?? allNodes[rootId];
  const toggle = (id: string) => setCollapsed((s) => { const n = new Set(s); if (n.has(id)) n.delete(id); else n.add(id); return n; });
  const onDropArmy = async (unitId: string, armyId: string) => {
    const unit = allNodes[unitId]?.unit;
    if (!unit || unit.armyId === armyId) return;
    const res = await env.store.systemCommand('assign_units_to_army', { tag: env.tag, armyId, unitIds: [unit.id] });
    if (!res.ok) setNotice(t('sys.error', { code: res.code ?? 'reject.unknown' }));
    else setNotice(t('army.unitsAssigned', { name: 1 }));
  };
  const renderNode = (id: string, depth: number): ReactNode => {
    const node = allNodes[id];
    if (!node || !visibleMatches(node)) return null;
    const isCollapsed = collapsed.has(id);
    const hasKids = node.childrenIds.length > 0;
    const badgeTone = node.kind === 'branch' ? node.branch : node.kind === 'command' ? 'command' : node.branch;
    return (
      <div key={id} className={`mil-oob-branch depth-${Math.min(depth, 4)}`}>
        <div
          className={`mil-oob-node kind-${node.kind} branch-${node.branch} ${selectedId === id ? 'selected' : ''} ${dragOver === id ? 'drag-over' : ''}`}
          data-testid={`mil-oob-node-${id}`}
          onClick={() => setSelectedId(id)}
          draggable={node.kind === 'unit'}
          onDragStart={(e) => { if (node.kind === 'unit') { setDragUnit(id); e.dataTransfer.setData('text/plain', id); } }}
          onDragOver={(e) => { if (node.kind === 'army' && dragUnit) { e.preventDefault(); setDragOver(id); } }}
          onDragLeave={() => setDragOver('')}
          onDrop={(e) => { e.preventDefault(); setDragOver(''); if (node.kind === 'army') void onDropArmy(dragUnit, id); setDragUnit(''); }}
        >
          {node.kind === 'command' && leader && <Portrait character={leader} size={40} />}
          {node.kind === 'branch' && <BranchEmblem branch={node.branch} size={32} />}
          {node.kind === 'army' && node.commanderId && (() => { const c = charactersOf(env.tag).find((x) => x.id === node.commanderId); return c ? <Portrait character={c} size={32} /> : null; })()}
          {node.kind === 'unit' && <FormationGlyph unitType={node.unit?.kind ?? 'infantry'} size={28} />}
          {node.kind === 'formation' && <span className="mil-oob-formation-mark">◆</span>}
          <div className="mil-oob-node-copy"><strong>{node.title}</strong>{node.sub && <small>{node.sub}</small>}</div>
          {node.badge && <span className={`badge ${badgeTone}`}>{node.badge}</span>}
          {hasKids && <button type="button" className="mil-oob-toggle" aria-label={isCollapsed ? t('mil.oob.expand') : t('mil.oob.collapse')} onClick={(e) => { e.stopPropagation(); toggle(id); }}>{isCollapsed ? '+' : '−'}</button>}
        </div>
        {hasKids && !isCollapsed && (
          <div className="mil-oob-children">
            {node.childrenIds.map((cid) => renderNode(cid, depth + 1))}
          </div>
        )}
      </div>
    );
  };
  const tableRows: OobNode[] = Object.values(allNodes).filter((n) => visibleMatches(n));
  return (
    <div className="mil-oob" data-testid="mil-oob">
      <header className="mil-oob-head">
        <div><span className="mil-eyebrow">{t('mil.oob.subtitle')}</span><h2>{t('mil.oob.title')}</h2></div>
        <div className="mil-oob-tools">
          <input type="search" value={query} placeholder={t('mil.oob.search')} aria-label={t('mil.oob.search')} data-testid="mil-oob-search" onChange={(e) => setQuery(e.target.value)} />
          <div className="segmented">
            <button type="button" className={`chip ${!table ? 'active' : ''}`} data-testid="mil-oob-view-chart" onClick={() => setTable(false)}>{t('mil.oob.chart')}</button>
            <button type="button" className={`chip ${table ? 'active' : ''}`} data-testid="mil-oob-view-table" onClick={() => setTable(true)}>{t('mil.oob.list')}</button>
          </div>
          <button type="button" className="btn small" onClick={() => { setZoom((z) => Math.max(0.6, z - 0.1)); }}>−</button>
          <span className="mono small">{Math.round(zoom * 100)}%</span>
          <button type="button" className="btn small" onClick={() => setZoom((z) => Math.min(1.5, z + 0.1))}>+</button>
          <button type="button" className="btn small" onClick={() => { setZoom(defaultZoom); setPan({ x: 0, y: 0 }); }}>{t('mil.oob.reset')}</button>
          <button type="button" className="btn small primary" data-testid="mil-oob-close" onClick={onClose}>{t('mil.back')}</button>
        </div>
      </header>
      {notice && <div className="mil-status-line">{notice}</div>}
      <div className="mil-oob-body">
        <div className="mil-oob-canvas-wrap">
          {table ? (
            <table className="mil-oob-table" data-testid="mil-oob-table">
              <thead><tr><th>{t('mil.oob.node')}</th><th>{t('mil.oob.type')}</th><th>{t('mil.oob.status')}</th><th>{t('mil.oob.subordinates')}</th><th>{t('mil.oob.commander')}</th></tr></thead>
              <tbody>
                {tableRows.map((n) => {
                  const cmdr = n.commanderId ? charactersOf(env.tag).find((c) => c.id === n.commanderId) : null;
                  return <tr key={n.id} className={selectedId === n.id ? 'selected' : ''} onClick={() => setSelectedId(n.id)}><td><strong>{n.title}</strong>{n.sub && <small className="muted"> {n.sub}</small>}</td><td>{t(`mil.oob.kind.${n.kind}`)}</td><td>{n.badge ?? '—'}</td><td>{num(allNodes[n.id]?.childrenIds.length ?? 0)}</td><td>{cmdr?.name ?? '—'}</td></tr>;
                })}
              </tbody>
            </table>
          ) : (
            <div
              className="mil-oob-canvas"
              data-testid="mil-oob-chart"
              onPointerDown={(e) => {
                if ((e.target as HTMLElement).closest('.mil-oob-node')) return;
                const startX = e.clientX - pan.x; const startY = e.clientY - pan.y;
                const move = (ev: PointerEvent) => setPan({ x: ev.clientX - startX, y: ev.clientY - startY });
                const up = () => { window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up); };
                window.addEventListener('pointermove', move); window.addEventListener('pointerup', up);
              }}
            >
              <div className="mil-oob-transform" style={{ transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})` }}>
                {renderNode(rootId, 0)}
              </div>
            </div>
          )}
        </div>
        <aside className="mil-oob-detail">
          {!selected ? <p className="muted small">{t('mil.oob.selectNode')}</p> : (
            <>
              <div className="mil-oob-detail-head">
                {selected.kind === 'command' && leader && <Portrait character={leader} size={64} />}
                {selected.kind === 'branch' && <BranchEmblem branch={selected.branch} size={54} />}
                {selected.kind === 'army' && (() => { const c = selected.commanderId ? charactersOf(env.tag).find((x) => x.id === selected.commanderId) : null; return c ? <Portrait character={c} size={64} /> : <BranchEmblem branch={selected.branch} size={54} />; })()}
                {selected.kind === 'unit' && <FormationGlyph unitType={selected.unit?.kind ?? 'infantry'} size={54} />}
                {selected.kind === 'formation' && <BranchEmblem branch={selected.branch} size={54} />}
                <div><span className="mil-eyebrow">{t(`mil.oob.kind.${selected.kind}`)}</span><h3>{selected.title}</h3><p className="muted small">{selected.sub}</p></div>
              </div>
              {selected.unit && (
                <div className="mil-oob-detail-stats">
                  <div><span>{t('military.supply')}</span><b>{selected.unit.supply}%</b><StatBar value={selected.unit.supply} /></div>
                  <div><span>{t('military.strength')}</span><b>{selected.unit.strength}%</b><StatBar value={selected.unit.strength} /></div>
                  <div><span>{t('military.organization')}</span><b>{selected.unit.organization}%</b><StatBar value={selected.unit.organization} /></div>
                  <div><span>{t('military.experience')}</span><b>{selected.unit.experience}%</b><StatBar value={selected.unit.experience} /></div>
                </div>
              )}
              {selected.formationId && (() => {
                const f = env.view.formations.find((x) => x.id === selected.formationId);
                if (!f) return null;
                return <div className="mil-oob-detail-stats"><div><span>{t('military.readiness')}</span><b>{f.readiness.readiness}%</b><StatBar value={f.readiness.readiness} /></div><div><span>{t('military.supply')}</span><b>{f.supply}%</b><StatBar value={f.supply} /></div><div><span>{t('military.fuel')}</span><b>{f.fuel}%</b><StatBar value={f.fuel} /></div><div><span>{t('mil.logistics.training')}</span><b>{f.training}%</b><StatBar value={f.training} /></div></div>;
              })()}
              {selected.commanderId && (() => { const c = charactersOf(env.tag).find((x) => x.id === selected.commanderId); return c ? <div className="mil-oob-commander"><Portrait character={c} size={48} /><div><strong>{c.name}</strong><span className="muted small">{t(`role.${c.role}`)} · {t('military.commandScore')} {c.stats.mil}/10</span></div></div> : null; })()}
              {selected.kind === 'army' && selected.armyId && (
                <label className="field inline small mil-oob-commander-pick"><span>{t('military.assignCommander')}</span>
                  <select data-testid="mil-oob-commander-select" value={selected.commanderId ?? ''} onChange={(e) => { if (e.target.value) env.store.assignCommander(selected.armyId!, e.target.value); }}>
                    {charactersOf(env.tag).filter((c) => (c.role !== 'leader' || c.id === leader?.id) && ['general', 'defence', 'leader', 'deputy'].includes(c.role)).map((c) => <option key={c.id} value={c.id}>{c.name} · {t(`role.${c.role}`)}</option>)}
                  </select>
                </label>
              )}
              <div className="mil-oob-actions">
                {selected.kind === 'army' && selected.armyId && (() => { const army = state.armies[selected.armyId!]; const first = army?.unitIds.map((id) => state.units[id]).find(Boolean); return first ? <button type="button" className="btn small primary" data-testid="mil-oob-locate-army" onClick={() => { uiStore.focusMap(first.x, first.y, 5.4); uiStore.closeMilitary(); onClose(); }}>{t('mil.oob.locate')}</button> : null; })()}
                {selected.unit && <button type="button" className="btn small primary" data-testid="mil-oob-locate" onClick={() => { uiStore.focusMap(selected.unit!.x, selected.unit!.y, 5.4); uiStore.closeMilitary(); onClose(); }}>{t('mil.oob.locate')}</button>}
                {selected.formationId && <button type="button" className="btn small primary" onClick={() => { env.goto('templates'); onClose(); }}>{t('mil.oob.formationDesigner')}</button>}
                {(selected.kind === 'army' || selected.kind === 'unit') && <button type="button" className="btn small" onClick={() => { env.goto('commanders'); onClose(); }}>{t('mil.commanders.title')}</button>}
                {selected.kind === 'branch' || selected.kind === 'formation' ? <button type="button" className="btn small" onClick={() => { env.goto(selected.branch === 'navy' ? 'navy' : selected.branch === 'air' ? 'air' : 'army'); onClose(); }}>{t('mil.oob.openBranch')}</button> : null}
              </div>
            </>
          )}
        </aside>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Main overlay shell
// ---------------------------------------------------------------------------------------------
export default function MilitaryCommandCenter({ open }: { open: boolean }) {
  const { t } = useI18n();
  const [history, setHistory] = useState<MilSection[]>([]);
  const [equipMode, setEquipMode] = useState<'designer' | 'armory'>('designer');
  const [equipCategory, setEquipCategory] = useState('');
  const [oobOpen, setOobOpen] = useState(false);
  const ui = useUi();
  const section: MilSection = ui.militarySection ?? 'overview';

  useEffect(() => {
    if (!open) return undefined;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      if (oobOpen) { setOobOpen(false); return; }
      uiStore.closeMilitary();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, oobOpen]);

  const goto: MilEnv['goto'] = (next, opts) => {
    if (next === section && !opts) return;
    if (next === 'equipment') {
      setEquipMode(opts?.category || opts?.armory ? 'armory' : 'designer');
      setEquipCategory(opts?.category ?? '');
    }
    setHistory((h) => (h[h.length - 1] === section ? h : [...h.slice(-20), section]));
    uiStore.setMilitarySection(next);
  };
  const back = () => {
    setHistory((h) => {
      if (h.length === 0) return h;
      const prev = h[h.length - 1];
      uiStore.setMilitarySection(prev);
      return h.slice(0, -1);
    });
  };
  const env = useMilEnv(goto, () => setOobOpen(true), () => uiStore.closeMilitary(), t);
  if (!env || !open) return null;
  const body = section === 'overview' ? <OverviewSection env={env} />
    : section === 'army' ? <BranchSection env={env} branch="army" />
    : section === 'navy' ? <BranchSection env={env} branch="navy" />
    : section === 'air' ? <BranchSection env={env} branch="air" />
    : section === 'equipment' ? <EquipmentWorkspace env={env} mode={equipMode} onMode={setEquipMode} presetCategory={equipCategory} />
    : section === 'templates' ? <FormationWorkspace env={env} />
    : section === 'production' ? <ProductionSection env={env} />
    : section === 'logistics' ? <LogisticsSection env={env} />
    : section === 'commanders' ? <CommandersSection env={env} />
    : <DoctrineSection env={env} />;
  const branchClass = section === 'army' || section === 'templates' || section === 'logistics' || section === 'production' ? 'mil-branch-army'
    : section === 'navy' ? 'mil-branch-navy' : section === 'air' ? 'mil-branch-air' : 'mil-branch-command';
  const leader = leaderFor(env.tag, env.cat.countries?.find((c) => c.tag === env.tag));
  return (
    <div className={`military-center-overlay ${open ? 'open' : 'hidden'} ${branchClass}`} data-testid="military-center" role="dialog" aria-modal="true" aria-label={t('mil.center')}>
      <div className="military-center-shell">
        <header className="mil-topbar">
          <div className="mil-topbar-brand">
            <div className="mil-brand-mark" aria-hidden="true">R</div>
            <div><span className="mil-eyebrow">REDLINE · {t('mil.center')}</span><h1>{t(`mil.nav.${section}`)}</h1></div>
          </div>
          <div className="mil-topbar-nation">
            {leader && <Portrait character={leader} size={34} />}
            <Flag tag={env.tag} size={22} />
            <div><strong>{t(`country.${env.tag}`)}</strong><span className="muted small">{t('hud.tick', { tick: env.camp.tick ?? 0 })} · {env.camp.today ?? ''}</span></div>
          </div>
          <div className="mil-topbar-actions">
            <HelpButton chapter="military" testId="help-military" />
            <label className="mil-scale-control"><span>{t('ui.scale')}</span><select data-testid="mil-scale" aria-label={t('ui.scale')} value={ui.uiScale} onChange={(e) => uiStore.setUiScale(Number(e.target.value))}>{[90, 100, 110, 125].map((v) => <option key={v} value={v}>{v}%</option>)}</select></label>
            {history.length > 0 && <button type="button" className="btn small" data-testid="mil-back" onClick={back}><Icon name="chevronRight" size={13} /> {t('mil.back')}</button>}
            <button type="button" className="btn small" data-testid="mil-open-oob" onClick={() => setOobOpen(true)}><Icon name="layers" size={13} /> {t('mil.openOob')}</button>
            <button type="button" className="mil-close-btn" data-testid="mil-close" aria-label={t('mil.close')} onClick={() => uiStore.closeMilitary()}><Icon name="close" size={16} /></button>
          </div>
        </header>
        <nav className="mil-primary-nav" aria-label={t('mil.nav.label')}>
          {MIL_SECTIONS.map((id) => (
            <button key={id} type="button" className={`mil-nav-tab ${section === id ? 'active' : ''}`} data-testid={`mil-nav-${id}`} aria-current={section === id ? 'page' : undefined} onClick={() => { if (id === 'equipment') { setEquipMode('designer'); setEquipCategory(''); } setHistory((h) => (section === id ? h : [...h.slice(-20), section])); uiStore.setMilitarySection(id); }}>
              <Icon name={SECTION_ICONS[id]} size={16} /><span>{t(`mil.nav.${id}`)}</span>
            </button>
          ))}
        </nav>
        <div className="mil-body" data-testid={`mil-body-${section}`}>
          {oobOpen ? <OrderOfBattle env={env} onClose={() => setOobOpen(false)} /> : body}
        </div>
      </div>
    </div>
  );
}
