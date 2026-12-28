// Visual formation / template designer: template library, interactive maneuver/support grid,
// live simulation-consistent preview totals, equipment requirements, conversion preview and
// versioned saves through the campaign worker commands.

import { useMemo, useState } from 'react';
import { useI18n } from '../../i18n';
import type { TemplateView, UnitTypeView } from '../../campaign/systems/types';
import {
  computeTemplatePreview, EquipmentArt, FormationGlyph, StatBar,
  useCachedState, type MilEnv,
} from './common';
import { Flag } from '../Flag';

interface ComponentDraft { type: string; count: number }
interface PolicyDraft { category: string; allowOlderModels: boolean }
interface TemplateDraft {
  templateId: string | null;
  name: string;
  components: ComponentDraft[];
  policy: PolicyDraft;
  baseRev: number | null;
}
interface FormationCache {
  draft: TemplateDraft;
  past: TemplateDraft[];
  future: TemplateDraft[];
  search: string;
  view: 'grid' | 'tree';
  selectedType: string;
  status: string;
}

const SUPPORT_RE = /engineer|logistic|recon|air_defense/;

function templateName(tpl: TemplateView, t: (k: string) => string): string {
  return tpl.customName || t(tpl.nameKey ?? tpl.id);
}

function requiredCategories(unitTypes: Record<string, UnitTypeView>, components: ComponentDraft[]): string[] {
  const set = new Set<string>();
  for (const c of components) for (const e of unitTypes[c.type]?.equipment ?? []) set.add(e.category);
  return [...set].sort();
}

function initFormation(env: MilEnv): FormationCache {
  const templates = Object.values(env.camp.templates ?? {}).filter((x) => !x.tags.includes('fixture')).sort((a, b) => a.id.localeCompare(b.id));
  const tpl = templates.find((x) => !x.retired) ?? templates[0];
  let draft: TemplateDraft;
  if (tpl) {
    const rev = tpl.revisions.find((r) => r.rev === tpl.activeRev) ?? tpl.revisions[tpl.revisions.length - 1];
    draft = {
      templateId: tpl.id,
      name: tpl.customName ?? '',
      components: rev.components.map((c) => ({ ...c })),
      policy: { ...rev.policy },
      baseRev: tpl.activeRev,
    };
  } else {
    const first = Object.values(env.cat.unitTypes).find((u) => !u.tags.includes('fixture'));
    draft = {
      templateId: null, name: '', components: first ? [{ type: first.id, count: 1 }] : [],
      policy: { category: first?.equipment[0]?.category ?? 'equipment.truck', allowOlderModels: true }, baseRev: null,
    };
  }
  return { draft, past: [], future: [], search: '', view: 'grid', selectedType: draft.components[0]?.type ?? '', status: '' };
}

export function FormationWorkspace(props: { env: MilEnv }) {
  const { env } = props;
  const { t, num, money, pct } = useI18n();
  const cat = env.cat;
  const view = env.view;
  const unitTypes = cat.unitTypes;
  const [cache, setCache] = useCachedState<FormationCache>(`${env.tag}:formation`, () => initFormation(env));
  const [dragType, setDragType] = useState<string>('');
  const draft = cache.draft;
  const preview = computeTemplatePreview(unitTypes, draft.components);
  const required = useMemo(() => requiredCategories(unitTypes, draft.components), [unitTypes, draft.components]);
  const templates = Object.values(env.camp.templates ?? {}).filter((x) => !x.tags.includes('fixture')).sort((a, b) => a.id.localeCompare(b.id));
  const currentTemplate = draft.templateId ? env.camp.templates?.[draft.templateId] : undefined;
  const deployed = draft.templateId ? view.formations.filter((f) => f.templateId === draft.templateId) : [];
  const avgReadiness = deployed.length ? Math.round(deployed.reduce((n, f) => n + f.readiness.readiness, 0) / deployed.length) : 0;
  const activeRev = currentTemplate ? (currentTemplate.revisions.find((r) => r.rev === currentTemplate.activeRev) ?? currentTemplate.revisions[currentTemplate.revisions.length - 1]) : undefined;
  const activeDerived = currentTemplate ? currentTemplate.derived[String(currentTemplate.activeRev)] : undefined;

  const usedByCategory = useMemo(() => {
    const out: Record<string, Set<string>> = {};
    for (const f of deployed) {
      for (const [catId, models] of Object.entries(f.equipment)) {
        for (const [mid, qty] of Object.entries(models)) {
          if (qty <= 0) continue;
          if (!out[catId]) out[catId] = new Set();
          out[catId].add(t(mid.startsWith('design:') ? (cat.equipment[mid]?.nameKey ?? mid) : (cat.equipment[mid]?.nameKey ?? mid)));
        }
      }
    }
    return out;
  }, [deployed, cat.equipment, t]);

  const reserveByCat = useMemo(() => {
    const out: Record<string, number> = {};
    for (const [mid, qty] of Object.entries(view.stockpile)) {
      const m = cat.equipment[mid];
      if (!m || qty <= 0) continue;
      out[m.category] = (out[m.category] ?? 0) + qty;
    }
    return out;
  }, [view.stockpile, cat.equipment]);

  const setDraft = (next: TemplateDraft, record = true) => setCache((s) => ({
    ...s, draft: next, past: record ? [...s.past.slice(-39), s.draft] : s.past, future: [],
  }));
  const commit = (mutator: (d: TemplateDraft) => TemplateDraft) => setDraft(mutator({ ...draft, components: draft.components.map((c) => ({ ...c })), policy: { ...draft.policy } }));
  const loadTemplate = (tpl: TemplateView) => {
    const rev = tpl.revisions.find((r) => r.rev === tpl.activeRev) ?? tpl.revisions[tpl.revisions.length - 1];
    const next: TemplateDraft = {
      templateId: tpl.id, name: tpl.customName ?? '',
      components: rev.components.map((c) => ({ ...c })), policy: { ...rev.policy }, baseRev: tpl.activeRev,
    };
    setCache((s) => ({ ...s, draft: next, past: [], future: [], selectedType: next.components[0]?.type ?? '', status: '' }));
  };
  const newTemplate = () => {
    const owned = templates;
    const base = owned[0];
    const first = Object.values(unitTypes).find((u) => !u.tags.includes('fixture'));
    const components = base ? base.revisions[base.revisions.length - 1].components.map((c) => ({ ...c })) : (first ? [{ type: first.id, count: 1 }] : []);
    const next: TemplateDraft = { templateId: null, name: '', components, policy: { category: requiredCategories(unitTypes, components)[0] ?? 'equipment.truck', allowOlderModels: true }, baseRev: null };
    setCache((s) => ({ ...s, draft: next, past: [], future: [], selectedType: next.components[0]?.type ?? '', status: '' }));
  };
  const undo = () => setCache((s) => {
    if (!s.past.length) return s;
    return { ...s, draft: s.past[s.past.length - 1], past: s.past.slice(0, -1), future: [s.draft, ...s.future].slice(0, 40) };
  });
  const redo = () => setCache((s) => {
    if (!s.future.length) return s;
    return { ...s, draft: s.future[0], past: [...s.past, s.draft], future: s.future.slice(1) };
  });
  const addUnit = (type: string) => {
    commit((d) => {
      const existing = d.components.find((c) => c.type === type);
      const components = existing
        ? d.components.map((c) => (c.type === type ? { ...c, count: c.count + 1 } : c))
        : [...d.components, { type, count: 1 }];
      return { ...d, components };
    });
  };
  const setCount = (type: string, delta: number) => commit((d) => ({
    ...d,
    components: d.components.map((c) => (c.type === type ? { ...c, count: c.count + delta } : c)).filter((c) => c.count > 0),
  }));
  const removeUnit = (type: string) => commit((d) => ({ ...d, components: d.components.filter((c) => c.type !== type) }));
  const moveUnit = (type: string, dir: -1 | 1) => commit((d) => {
    const idx = d.components.findIndex((c) => c.type === type);
    const swap = idx + dir;
    if (idx < 0 || swap < 0 || swap >= d.components.length) return d;
    const components = d.components.slice();
    [components[idx], components[swap]] = [components[swap], components[idx]];
    return { ...d, components };
  });
  const reorder = (fromType: string, toType: string) => {
    if (!fromType || fromType === toType) return;
    commit((d) => {
      const from = d.components.findIndex((c) => c.type === fromType);
      const to = d.components.findIndex((c) => c.type === toType);
      if (from < 0 || to < 0) return d;
      const components = d.components.slice();
      const [moved] = components.splice(from, 1);
      components.splice(to, 0, moved);
      return { ...d, components };
    });
  };

  const getName = () => draft.name.trim() || (currentTemplate ? templateName(currentTemplate, t) : t('mil.formation.newTemplate'));
  const saveVersion = async (asNew: boolean) => {
    if (draft.components.length === 0) { setCache((s) => ({ ...s, status: t('sys.error', { code: 'template.empty_components' }) })); return; }
    const before = new Set(Object.keys(env.camp.templates ?? {}));
    const payload = { components: draft.components.map((c) => ({ type: c.type, count: c.count })), policy: draft.policy };
    let res;
    if (asNew || !draft.templateId) {
      res = await env.store.systemCommand('create_template', { byTag: env.tag, name: draft.name.trim() || undefined, ...payload });
    } else {
      res = await env.store.systemCommand('revise_template', { template: draft.templateId, ...payload });
      if (res.ok && draft.name.trim() && currentTemplate && draft.name.trim() !== (currentTemplate.customName ?? currentTemplate.nameKey ?? currentTemplate.id)) {
        await env.store.systemCommand('rename_template', { template: draft.templateId, name: draft.name.trim() });
      }
    }
    if (!res.ok) { setCache((s) => ({ ...s, status: t('sys.error', { code: res.code ?? 'reject.unknown' }) })); return; }
    const after = env.store.getSnapshot().projection?.campaign;
    let nextTpl = draft.templateId ? after?.templates?.[draft.templateId] : undefined;
    if (asNew || !draft.templateId) {
      nextTpl = Object.values(after?.templates ?? {}).find((x) => !before.has(x.id)) ?? nextTpl;
    }
    if (nextTpl) {
      const rev = nextTpl.revisions.find((r) => r.rev === nextTpl!.activeRev) ?? nextTpl.revisions[nextTpl.revisions.length - 1];
      setCache((s) => ({
        ...s,
        draft: { templateId: nextTpl!.id, name: nextTpl!.customName ?? '', components: rev.components.map((c) => ({ ...c })), policy: { ...rev.policy }, baseRev: nextTpl!.activeRev },
        past: [], future: [], status: t('mil.formation.saved'),
      }));
    } else {
      setCache((s) => ({ ...s, status: t('mil.formation.saved') }));
    }
  };
  const applyAll = async () => {
    if (!draft.templateId || !currentTemplate) return;
    const rev = currentTemplate.activeRev;
    const targets = view.formations.filter((f) => f.templateId === draft.templateId && f.templateRev < rev);
    for (const f of targets) {
      const res = await env.store.systemCommand('apply_revision', { tag: env.tag, formation: f.id, rev });
      if (!res.ok) { setCache((s) => ({ ...s, status: t('sys.error', { code: res.code ?? 'reject.unknown' }) })); return; }
    }
    setCache((s) => ({ ...s, status: t('mil.formation.applied', { count: targets.length }) }));
  };
  const raiseFormation = async () => {
    if (!draft.templateId) return;
    const res = await env.store.systemCommand('create_formation', { tag: env.tag, template: draft.templateId });
    setCache((s) => ({ ...s, status: res.ok ? t('mil.formation.raised') : t('sys.error', { code: res.code ?? 'reject.unknown' }) }));
  };
  const duplicateTemplate = async () => {
    if (!draft.templateId) return;
    const before = new Set(Object.keys(env.camp.templates ?? {}));
    const res = await env.store.systemCommand('duplicate_template', { template: draft.templateId, byTag: env.tag });
    if (!res.ok) { setCache((s) => ({ ...s, status: t('sys.error', { code: res.code ?? 'reject.unknown' }) })); return; }
    const after = env.store.getSnapshot().projection?.campaign;
    const created = Object.values(after?.templates ?? {}).find((x) => !before.has(x.id));
    if (created) {
      const rev = created.revisions.find((r) => r.rev === created.activeRev) ?? created.revisions[created.revisions.length - 1];
      setCache((s) => ({
        ...s,
        draft: { templateId: created.id, name: created.customName ?? '', components: rev.components.map((c) => ({ ...c })), policy: { ...rev.policy }, baseRev: created.activeRev },
        past: [], future: [], selectedType: rev.components[0]?.type ?? '', status: t('mil.formation.duplicated'),
      }));
    } else {
      setCache((s) => ({ ...s, status: t('mil.formation.duplicated') }));
    }
  };
  const retireTemplate = async () => {
    if (!draft.templateId) return;
    const res = await env.store.systemCommand('retire_template', { template: draft.templateId });
    setCache((s) => ({ ...s, status: res.ok ? t('mil.formation.retired') : t('sys.error', { code: res.code ?? 'reject.unknown' }) }));
  };

  const filteredTemplates = templates.filter((tpl) => {
    const hay = `${templateName(tpl, t)} ${tpl.tags.join(' ')} ${tpl.id}`.toLowerCase();
    return !cache.search || hay.includes(cache.search.toLowerCase());
  });
  const maneuverComponents = draft.components.filter((c) => !SUPPORT_RE.test(c.type) && !/fighter|helicopter|naval/.test(c.type));
  const supportComponents = draft.components.filter((c) => SUPPORT_RE.test(c.type));
  const airComponents = draft.components.filter((c) => /fighter|helicopter/.test(c.type));
  const navalComponents = draft.components.filter((c) => /naval/.test(c.type));
  const shownTiles = maneuverComponents.reduce((n, c) => n + c.count, 0) + airComponents.reduce((n, c) => n + c.count, 0) + navalComponents.reduce((n, c) => n + c.count, 0);
  const allUnitTypes = Object.values(unitTypes).filter((u) => !u.tags.includes('fixture')).sort((a, b) => a.id.localeCompare(b.id));

  const renderTile = (c: ComponentDraft, compact = false) => {
    const ut = unitTypes[c.type];
    const short = (ut?.equipment ?? []).filter((e) => (preview.equipment[e.category] ?? 0) > 0);
    return (
      <div
        key={c.type}
        className={`mil-formation-tile ${compact ? 'support' : ''} ${cache.selectedType === c.type ? 'selected' : ''}`}
        data-testid={`mil-tile-${c.type}`}
        draggable
        onDragStart={() => setDragType(c.type)}
        onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => { e.preventDefault(); reorder(dragType, c.type); setDragType(''); }}
        onClick={() => setCache((s) => ({ ...s, selectedType: c.type }))}
      >
        <div className="mil-tile-glyph"><FormationGlyph unitType={c.type} size={compact ? 40 : 58} /></div>
        <div className="mil-tile-copy">
          <strong>{t(ut?.nameKey ?? c.type)}</strong>
          <span className="muted small">{t('mil.formation.unitPersonnel', { count: num((ut?.personnel ?? 0) * c.count) })}</span>
          {!compact && <span className="muted small">{short.map((e) => `${e.count * c.count}× ${t(cat.categories[e.category]?.nameKey ?? e.category)}`).join(' · ')}</span>}
          <span className="muted small">{t(`mil.formation.mode.${ut?.mobility.mode ?? 'light'}`)} · {ut?.mobility.speedKmh ?? 0} km/h</span>
        </div>
        <div className="mil-tile-controls" onClick={(e) => e.stopPropagation()}>
          <button type="button" className="chip" data-testid={`mil-tile-dec-${c.type}`} aria-label={t('mil.formation.remove')} onClick={() => setCount(c.type, -1)}>−</button>
          <b className="mono">{c.count}</b>
          <button type="button" className="chip" data-testid={`mil-tile-inc-${c.type}`} aria-label={t('mil.formation.addUnit')} onClick={() => setCount(c.type, 1)}>+</button>
          <button type="button" className="chip" data-testid={`mil-tile-remove-${c.type}`} title={t('mil.formation.remove')} onClick={() => removeUnit(c.type)}>×</button>
          {!compact && <>
            <button type="button" className="chip" data-testid={`mil-tile-up-${c.type}`} title="↑" onClick={() => moveUnit(c.type, -1)}>↑</button>
            <button type="button" className="chip" data-testid={`mil-tile-down-${c.type}`} title="↓" onClick={() => moveUnit(c.type, 1)}>↓</button>
          </>}
        </div>
      </div>
    );
  };

  return (
    <div className="mil-formation-workspace" data-testid="mil-formation-workspace">
      <div className="mil-workspace-head">
        <div className="mil-mode-switch">
          <span className="mil-mode-tab active">{t('mil.formation.designer')}</span>
        </div>
        <div className="mil-head-actions">
          <div className="mil-head-facts">
            <span><Flag tag={env.tag} size={16} /> {t(`country.${env.tag}`)}</span>
            <span>{t('mil.formation.deployedCount', { count: deployed.length })}</span>
            {deployed.length > 0 && <span>{t('military.readiness')} <b>{avgReadiness}%</b></span>}
          </div>
          <button type="button" className="btn small primary" data-testid="mil-template-raise" disabled={!draft.templateId || !!currentTemplate?.retired} onClick={() => void raiseFormation()}>{t('mil.formation.raise')}</button>
        </div>
      </div>
      <div className="mil-formation-layout">
        <aside className="mil-formation-left">
          <div className="mil-panel-title">{t('mil.formation.templates')}</div>
          <div className="mil-filter-row">
            <input type="search" value={cache.search} placeholder={t('mil.formation.search')} aria-label={t('mil.formation.search')} data-testid="mil-template-search" onChange={(e) => setCache((s) => ({ ...s, search: e.target.value }))} />
            <button type="button" className="btn small primary" data-testid="mil-template-new" onClick={newTemplate}>{t('mil.formation.newTemplate')}</button>
          </div>
          <div className="mil-template-list">
            {filteredTemplates.map((tpl) => {
              const dep = view.formations.filter((f) => f.templateId === tpl.id);
              const ready = dep.length ? Math.round(dep.reduce((n, f) => n + f.readiness.readiness, 0) / dep.length) : 0;
              const equipShort = dep.reduce((n, f) => n + f.readiness.categories.reduce((m, c) => m + c.short, 0), 0);
              return (
                <button type="button" key={tpl.id} className={`mil-template-item ${draft.templateId === tpl.id ? 'selected' : ''} ${tpl.retired ? 'retired' : ''}`} data-testid={`mil-template-${tpl.id}`} onClick={() => loadTemplate(tpl)}>
                  <div className="mil-template-insignia" style={{ borderColor: tpl.tags.includes('naval') ? '#6ca8c8' : tpl.tags.includes('air') ? '#9cb5c8' : '#b3bd7d' }}>
                    {tpl.tags.includes('naval') ? '⚓' : tpl.tags.includes('air') ? '✦' : '◆'}
                  </div>
                  <div className="mil-template-copy">
                    <strong>{templateName(tpl, t)}</strong>
                    <span className="muted small">{t('mil.formation.deployed', { count: dep.length })} · r{tpl.activeRev}</span>
                    <div className="mil-template-meta">
                      <span className="mono small">{num(tpl.derived[String(tpl.activeRev)]?.personnel ?? 0)} {t('mil.formation.personnelShort')}</span>
                      {dep.length > 0 && <span className={`badge ${equipShort > 0 ? 'partial' : 'ok'}`}>{pct(ready * 100)}</span>}
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
          {currentTemplate && !currentTemplate.retired && (
            <div className="button-row mil-template-actions">
              <button type="button" className="btn small" data-testid="mil-template-duplicate" onClick={() => void duplicateTemplate()}>{t('template.duplicate')}</button>
              <button type="button" className="btn small ghost" data-testid="mil-template-retire" onClick={() => void retireTemplate()}>{t('template.retire')}</button>
            </div>
          )}
        </aside>

        <section className="mil-formation-center">
          <div className="mil-formation-center-head">
            <div className="mil-field-inline">
              <span>{t('mil.formation.name')}</span>
              <input type="text" value={draft.name} placeholder={currentTemplate ? templateName(currentTemplate, t) : t('mil.formation.newTemplate')} data-testid="mil-template-name" onChange={(e) => setDraft({ ...draft, name: e.target.value }, false)} />
            </div>
            <div className="mil-view-toggle segmented">
              <button type="button" className={`chip ${cache.view === 'grid' ? 'active' : ''}`} data-testid="mil-template-view-grid" onClick={() => setCache((s) => ({ ...s, view: 'grid' }))}>{t('mil.formation.grid')}</button>
              <button type="button" className={`chip ${cache.view === 'tree' ? 'active' : ''}`} data-testid="mil-template-view-tree" onClick={() => setCache((s) => ({ ...s, view: 'tree' }))}>{t('mil.formation.tree')}</button>
            </div>
            <div className="button-row mil-inline-actions">
              <button type="button" className="btn small" data-testid="mil-template-undo" disabled={cache.past.length === 0} onClick={undo}>{t('mil.formation.undo')}</button>
              <button type="button" className="btn small" data-testid="mil-template-redo" disabled={cache.future.length === 0} onClick={redo}>{t('mil.formation.redo')}</button>
              <button type="button" className="btn small" data-testid="mil-template-save-copy" onClick={() => void saveVersion(true)}>{t('mil.formation.saveAsNew')}</button>
              <button type="button" className="btn small primary" data-testid="mil-template-save" onClick={() => void saveVersion(false)}>{draft.templateId ? t('mil.formation.saveVersion') : t('template.create')}</button>
              <button type="button" className="btn small" data-testid="mil-template-apply" disabled={!draft.templateId || deployed.length === 0} onClick={() => void applyAll()}>{t('mil.formation.applyAll', { count: deployed.length })}</button>
            </div>
          </div>

          {cache.view === 'tree' ? (
            <div className="mil-formation-tree" data-testid="mil-formation-tree">
              <div className="mil-tree-root"><FormationGlyph unitType={maneuverComponents[0]?.type ?? 'infantry'} size={42} /><strong>{getName()}</strong></div>
              <ul>
                {draft.components.map((c) => (
                  <li key={c.type} className={SUPPORT_RE.test(c.type) ? 'support' : ''}>
                    <FormationGlyph unitType={c.type} size={30} />
                    <strong>{c.count}× {t(unitTypes[c.type]?.nameKey ?? c.type)}</strong>
                    <span className="muted small">{num((unitTypes[c.type]?.personnel ?? 0) * c.count)} {t('mil.formation.personnelShort')}</span>
                  </li>
                ))}
              </ul>
            </div>
          ) : (
            <>
              <div className="mil-grid-section-head"><h3>{t('mil.formation.maneuver')}</h3><span className="muted small">{shownTiles} {t('mil.formation.tiles')}</span></div>
              <div className="mil-formation-grid" data-testid="mil-formation-grid">
                {maneuverComponents.map((c) => renderTile(c))}
                {airComponents.map((c) => renderTile(c))}
                {navalComponents.map((c) => renderTile(c))}
                <button type="button" className="mil-add-tile" data-testid="mil-add-unit-open" onClick={() => setCache((s) => ({ ...s, selectedType: '__palette' }))}>+ <span>{t('mil.formation.addUnit')}</span></button>
              </div>
              <div className="mil-grid-section-head"><h3>{t('mil.formation.support')}</h3><span className="muted small">{supportComponents.length}/{supportComponents.reduce((n, c) => n + c.count, 0)}</span></div>
              <div className="mil-support-grid" data-testid="mil-support-grid">
                {supportComponents.map((c) => renderTile(c, true))}
                <button type="button" className="mil-add-tile support" onClick={() => setCache((s) => ({ ...s, selectedType: '__palette' }))}>+</button>
              </div>
            </>
          )}

          <div className="mil-unit-palette" data-testid="mil-unit-palette">
            <div className="mil-panel-head-row"><h3>{t('mil.formation.addUnit')}</h3><span className="muted small">{t('mil.formation.paletteHint')}</span></div>
            <div className="mil-unit-palette-grid">
              {allUnitTypes.map((u) => (
                <button type="button" key={u.id} className="mil-unit-option" data-testid={`mil-add-unit-${u.id}`} onClick={() => addUnit(u.id)}>
                  <FormationGlyph unitType={u.id} size={34} />
                  <span><strong>{t(u.nameKey)}</strong><small className="muted">{num(u.personnel)} · {t(`mil.formation.mode.${u.mobility.mode}`)}</small></span>
                </button>
              ))}
            </div>
          </div>
          {cache.status && <div className="mil-status-line" data-testid="mil-template-status">{cache.status}</div>}
        </section>

        <aside className="mil-formation-right">
          <div className="mil-panel-title">{t('mil.formation.stats')}</div>
          <div className="mil-division-stats" data-testid="mil-formation-stats">
            <div><span>{t('mil.formation.personnel')}</span><b data-testid="mil-formation-personnel">{num(preview.personnel)}</b></div>
            <div><span>{t('military.readiness')}</span><b>{deployed.length ? pct(avgReadiness * 100) : pct(10000)}</b><StatBar value={deployed.length ? avgReadiness : 100} /></div>
            <div><span>{t('mil.formation.training')}</span><b>{preview.training} {t('research.days')}</b></div>
            <div><span>{t('mil.formation.attack')}</span><b>{num(preview.attack)}</b><StatBar value={preview.attack} max={Math.max(120, preview.attack)} /></div>
            <div><span>{t('mil.formation.defense')}</span><b>{num(preview.defense)}</b><StatBar value={preview.defense} max={Math.max(120, preview.defense)} /></div>
            <div><span>{t('mil.formation.breakthrough')}</span><b>{num(preview.breakthrough)}</b><StatBar value={preview.breakthrough} max={Math.max(120, preview.breakthrough)} /></div>
            <div><span>{t('mil.formation.speed')}</span><b>{preview.speed} km/h</b><span className="muted small">{t(`mil.formation.mode.${preview.mode}`)}</span></div>
            <div><span>{t('mil.formation.fuel')}</span><b>{num(preview.fuel)}</b></div>
            <div><span>{t('mil.formation.supply')}</span><b>{num(preview.supply)}</b></div>
            <div><span>{t('mil.formation.cost')}</span><b>{money(preview.baseCost, true)}+</b></div>
          </div>
          <div className="mil-policy-box">
            <label className="field small"><span>{t('mil.formation.policy')}</span>
              <select data-testid="mil-template-policy" value={draft.policy.category} onChange={(e) => setDraft({ ...draft, policy: { ...draft.policy, category: e.target.value } })}>
                {required.map((c) => <option key={c} value={c}>{t(cat.categories[c]?.nameKey ?? c)}</option>)}
              </select>
            </label>
            <label className="mil-check"><input type="checkbox" checked={draft.policy.allowOlderModels} data-testid="mil-template-older" onChange={(e) => setDraft({ ...draft, policy: { ...draft.policy, allowOlderModels: e.target.checked } })} /><span>{t('mil.formation.allowOlder')}</span></label>
          </div>
          {currentTemplate && activeRev && (
            <div className="mil-conversion-preview" data-testid="mil-conversion-preview">
              <h4>{t('mil.formation.preview')}</h4>
              <p className="small muted">{t('mil.formation.affected', { count: deployed.length })} · {t('mil.formation.activeRev', { rev: currentTemplate.activeRev })}</p>
              <div className="mil-conversion-rows">
                <span>{t('mil.formation.personnelDelta', { delta: `${preview.personnel - (activeDerived?.personnel ?? preview.personnel) >= 0 ? '+' : ''}${num(preview.personnel - (activeDerived?.personnel ?? preview.personnel))}` })}</span>
                <span>{t('mil.formation.equipmentDelta')}</span>
                {required.map((c) => {
                  const before = activeDerived?.equipment?.[c] ?? 0;
                  const after = preview.equipment[c] ?? 0;
                  if (before === after) return null;
                  return <em key={c} className={after > before ? 'warn-text' : 'ok-text'}>{t(cat.categories[c]?.nameKey ?? c)}: {after - before >= 0 ? '+' : ''}{after - before}</em>;
                })}
              </div>
            </div>
          )}
        </aside>
      </div>

      <section className="mil-requirements" data-testid="mil-formation-requirements">
        <div className="mil-panel-head-row"><h3>{t('mil.formation.requirements')}</h3><span className="muted small">{getResourcesHint(deployed.length, t)}</span></div>
        <div className="mil-requirements-grid">
          {required.length === 0 && <p className="muted small">{t('mil.formation.noEquipment')}</p>}
          {required.map((c) => {
            const needOne = preview.equipment[c] ?? 0;
            const needAll = needOne * Math.max(deployed.length, 1);
            const reserve = reserveByCat[c] ?? 0;
            const short = Math.max(0, needAll - reserve);
            const models = [...(usedByCategory[c] ?? [])];
            return (
              <button type="button" key={c} className={`mil-requirement-card ${short > 0 ? 'short' : ''}`} data-testid={`mil-requirement-${c}`} onClick={() => env.goto('equipment', { category: c })}>
                <EquipmentArt category={c} technical={false} />
                <div>
                  <strong>{t(cat.categories[c]?.nameKey ?? c)}</strong>
                  <span className="mono">{t('mil.formation.perFormation', { n: num(needOne) })} · {t('mil.formation.deployedTotal', { n: num(needAll) })}</span>
                  <span className={`small ${short > 0 ? 'warn-text' : 'ok-text'}`}>{short > 0 ? t('mil.formation.shortage', { count: num(short) }) : t('mil.formation.available')} · {t('mil.armory.reserve')} {num(reserve)}</span>
                  {models.length > 0 && <span className="muted small">{t('mil.formation.assignedDesign')}: {models.join(', ')}</span>}
                </div>
              </button>
            );
          })}
        </div>
      </section>
    </div>
  );
}

function getResourcesHint(deployedCount: number, t: (k: string, v?: Record<string, string | number>) => string): string {
  return t('mil.formation.requirementsHint', { count: deployedCount });
}
