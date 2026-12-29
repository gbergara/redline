// Force structure (simulation-owned): research queue, reusable templates with revisions and
// comparison, deployed formations, equipment assignment/refit, readiness diagnostics with causes
// and remedies, and national decisions. Every button submits a worker command; everything shown
// comes from the authoritative campaign projection.

import { useMemo, useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import type { CampaignProjection, CountrySystemsView, FormationView, TemplateView } from '../campaign/systems/types';
import { uiStore, useUi } from './uiState';
import { Icon } from './icons';
import { Flag } from './Flag';
import { useSystems } from './useSystems';
import { HelpButton } from './HelpButton';

export function ForcePanel() {
  const { t, money, num, pct } = useI18n();
  const { store } = useCampaign();
  const ui = useUi();
  const { camp, view, tag } = useSystems();
  const [editing, setEditing] = useState<{ id: string | 'new'; name: string; components: Array<{ type: string; count: number }>; policy: string } | null>(null);
  const [compare, setCompare] = useState<string[]>([]);
  const [preview, setPreview] = useState<{ id: string; rev: number } | null>(null);
  const [refitPick, setRefitPick] = useState<Record<string, string>>({});
  const [newFormation, setNewFormation] = useState('');
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);
  if (!camp?.loaded || !view) return <div className="dock-empty" data-testid="force-panel">{t('sys.unavailable')}</div>;
  const cat = camp.catalog!;
  const templates = Object.values(camp.templates ?? {}).filter((x) => !x.tags.includes('fixture')).sort((a, b) => a.id.localeCompare(b.id));
  const unitTypes = Object.values(cat.unitTypes).filter((u) => !u.tags.includes('fixture')).sort((a, b) => a.id.localeCompare(b.id));
  const research = view.research;
  const activeSlots = research.slots ?? (research.current ? [research.current] : []);
  const slotsFull = activeSlots.length >= research.capacity;
  const currentYear = Number.parseInt((camp.today ?? '2000-01-01').slice(0, 4), 10) || 2000;
  const availableTechs = cat.techs.filter((x) => !view.techs.includes(x.id) && x.prerequisites.every((p) => view.techs.includes(p)) && x.year <= currentYear);
  const fundingLabels: Record<number, string> = { 0: 'research.funding.0', 1: 'research.funding.1', 2: 'research.funding.2' };
  const run = async (op: string, args: Record<string, unknown>) => store.systemCommand(op, args);
  const startEdit = (tpl: TemplateView | 'new') => {
    if (tpl === 'new') {
      const first = unitTypes[0];
      setEditing({ id: 'new', name: '', components: [{ type: first.id, count: 1 }], policy: first.equipment[0]?.category ?? 'equipment.truck' });
    } else {
      const rev = tpl.revisions.find((r) => r.rev === tpl.activeRev) ?? tpl.revisions[tpl.revisions.length - 1];
      setEditing({ id: tpl.id, name: tpl.customName ?? '', components: rev.components.map((c) => ({ ...c })), policy: rev.policy.category });
    }
  };
  const editRequired = useMemo(() => {
    if (!editing) return [] as string[];
    const set = new Set<string>();
    for (const c of editing.components) for (const e of cat.unitTypes[c.type]?.equipment ?? []) set.add(e.category);
    return [...set];
  }, [editing, cat]);
  const saveEdit = async () => {
    if (!editing) return;
    const components = editing.components.filter((c) => c.count > 0).map((c) => ({ type: c.type, count: Math.trunc(c.count) }));
    const policy = { category: editing.policy, allowOlderModels: true };
    if (editing.id === 'new') {
      const res = await run('create_template', { byTag: tag, name: editing.name, components, policy });
      if (res.ok) setEditing(null);
    } else {
      const res = await run('revise_template', { template: editing.id, components, policy });
      if (res.ok) setEditing(null);
    }
  };
  const toggleCompare = (id: string) => setCompare((c) => (c.includes(id) ? c.filter((x) => x !== id) : [...c.slice(-1), id]));

  return (
    <div className="force-panel" data-testid="force-panel">
      <section className="panel sys-summary">
        <div className="panel-head">
          <h2><Icon name="shield" size={15} /> {t('force.title')}</h2>
          <span className="badge ok"><Flag tag={tag} size={13} /> {tag}</span>
          <HelpButton chapter="force" />
        </div>
        <div className="sys-budget" data-testid="force-budget">
          <div><span className="hud-label">{t('force.budget')}</span><b data-value={view.budgetCents}>{money(view.budgetCents, true)}</b></div>
          <div><span className="hud-label">{t('force.income')}</span><b>+{money(view.incomePerDay, true)}</b></div>
          <div><span className="hud-label">{t('force.oversight')}</span><b>{t('force.oversightValue')}</b></div>
        </div>
        <p className="muted small">{t('force.boundaryNote')}</p>
      </section>

      <section className="panel" data-testid="research-section">
        <div className="panel-head">
          <h2>{t('research.title')}</h2>
          <span className="muted small">{t('research.completedCount', { count: view.techs.length, total: cat.techs.length })}</span>
          <span className="muted small" data-testid="research-slots">{t('research.slotsLabel', { used: activeSlots.length, capacity: research.capacity })}</span>
          <span className="muted small" data-testid="research-speed">{t('research.speedLabel', { value: pct(research.speedBps) })}</span>
        </div>
        <div className="segmented" data-testid="research-funding">
          {[0, 1, 2].map((level) => (
            <button key={level} type="button" className={`chip ${research.fundingLevel === level ? 'active' : ''}`} aria-pressed={research.fundingLevel === level}
              data-testid={`research-funding-${level}`} onClick={() => void run('set_research_funding', { tag, level })}>
              {t(fundingLabels[level])}
            </button>
          ))}
          {research.fundingLevel === 2 && <span className="muted small">{t('research.boostCost', { cost: money(research.fundingCostCents, true) })}</span>}
        </div>
        {activeSlots.length > 0 ? (
          <div className="research-current" data-testid="research-current">
            {activeSlots.map((rid) => {
              const def = cat.techs.find((x) => x.id === rid);
              if (!def) return null;
              const progress = research.progress[rid] ?? 0;
              const forecast = research.forecastDays?.[rid];
              return (
                <div key={rid} className="research-slot" data-testid={`research-slot-${rid}`}>
                  <div className="row-between">
                    <strong>{t(def.nameKey)}</strong>
                    <span className="mono small">{progress} / {def.days} {t('research.days')}</span>
                  </div>
                  <div className="bar-track"><i style={{ width: `${Math.min(100, Math.round((progress / Math.max(1, def.days)) * 100))}%` }} /></div>
                  <span className="muted small">{t(def.summaryKey)}{forecast !== undefined ? ` · ${t('research.forecast', { days: forecast })}` : ''}</span>
                </div>
              );
            })}
          </div>
        ) : (
          <p className="muted small" data-testid="research-none">{t('research.none')}</p>
        )}
        <div className="sys-list">
          {availableTechs.map((tech) => {
            const active = activeSlots.includes(tech.id);
            const disabled = active || slotsFull;
            return (
              <div key={tech.id} className="sys-row">
                <div className="sys-row-main">
                  <strong>{t(tech.nameKey)}</strong>
                  <span className="muted small">{t(tech.summaryKey)} · {t('research.daysCount', { days: tech.days })}</span>
                </div>
                <button type="button" className="btn small" data-testid={`research-start-${tech.id}`} disabled={disabled}
                  title={slotsFull && !active ? t('research.slotsFull') : undefined}
                  onClick={() => void run('set_research', { tag, tech: tech.id })}>
                  {active ? t('research.active') : slotsFull ? t('research.slotsFull') : t('research.start')}
                </button>
              </div>
            );
          })}
        </div>
      </section>

      <section className="panel" data-testid="templates-section">
        <div className="panel-head">
          <h2>{t('force.templates')}</h2>
          <button type="button" className="btn small" data-testid="template-new" onClick={() => startEdit('new')}><Icon name="refresh" size={12} /> {t('template.new')}</button>
        </div>
        {editing && (
          <div className="sys-editor" data-testid="template-editor">
            <div className="row-between">
              <strong>{editing.id === 'new' ? t('template.new') : t('template.edit', { id: editing.id })}</strong>
              <button type="button" className="btn small ghost" data-testid="template-edit-cancel" onClick={() => setEditing(null)}>{t('common.cancel')}</button>
            </div>
            {editing.id === 'new' && (
              <label className="field"><span>{t('template.name')}</span>
                <input type="text" value={editing.name} data-testid="template-new-name" onChange={(e) => setEditing({ ...editing, name: e.target.value })} /></label>
            )}
            {editing.components.map((c, idx) => (
              <div key={`${c.type}-${idx}`} className="sys-component-row">
                <span>{t(cat.unitTypes[c.type]?.nameKey ?? c.type)}</span>
                <div className="segmented">
                  <button type="button" className="chip" data-testid={`template-edit-dec-${c.type}`} onClick={() => setEditing({ ...editing, components: editing.components.map((x, i) => (i === idx ? { ...x, count: Math.max(0, x.count - 1) } : x)) })}>−</button>
                  <span className="mono" data-testid={`template-edit-count-${c.type}`}>{c.count}</span>
                  <button type="button" className="chip" data-testid={`template-edit-inc-${c.type}`} onClick={() => setEditing({ ...editing, components: editing.components.map((x, i) => (i === idx ? { ...x, count: x.count + 1 } : x)) })}>+</button>
                </div>
              </div>
            ))}
            <div className="sys-component-row">
              <select aria-label={t('template.addUnit')} data-testid="template-edit-add-type" value="" onChange={(e) => {
                if (!e.target.value) return;
                setEditing({ ...editing, components: [...editing.components, { type: e.target.value, count: 1 }] });
              }}>
                <option value="">{t('template.addUnit')}</option>
                {unitTypes.map((u) => <option key={u.id} value={u.id}>{t(u.nameKey)}</option>)}
              </select>
              <label className="field inline"><span>{t('template.policy')}</span>
                <select data-testid="template-edit-policy" value={editing.policy} onChange={(e) => setEditing({ ...editing, policy: e.target.value })}>
                  {editRequired.map((c) => <option key={c} value={c}>{t(cat.categories[c]?.nameKey ?? c)}</option>)}
                </select>
              </label>
            </div>
            <button type="button" className="btn small primary" data-testid="template-edit-save" disabled={editing.components.every((c) => c.count <= 0)} onClick={() => void saveEdit()}>
              {editing.id === 'new' ? t('template.create') : t('template.saveRevision')}
            </button>
          </div>
        )}
        {compare.length === 2 && (
          <div className="sys-compare" data-testid="template-compare-table">
            <table>
              <thead><tr><th>{t('force.compare')}</th>{compare.map((id) => <th key={id}>{camp.templates?.[id]?.customName ?? t(camp.templates?.[id]?.nameKey ?? id)}</th>)}</tr></thead>
              <tbody>
                {(['personnel', 'estimatedCostCents', 'trainingDays', 'fuelLitresPerDay', 'supplyTonsPerDay', 'speedKmh', 'attack', 'defense', 'breakthrough'] as const).map((k) => (
                  <tr key={k}><td>{t(`template.stat.${k}`)}</td>{compare.map((id) => {
                    const tpl = camp.templates?.[id];
                    const d = tpl?.derived[String(tpl.activeRev)];
                    const v = d ? (d as unknown as Record<string, number>)[k] : 0;
                    return <td key={id} className="mono">{k === 'estimatedCostCents' ? money(v, true) : num(v)}</td>;
                  })}</tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <div className="sys-list">
          {templates.map((tpl) => {
            const rev = tpl.revisions.find((r) => r.rev === tpl.activeRev) ?? tpl.revisions[tpl.revisions.length - 1];
            const d = tpl.derived[String(tpl.activeRev)];
            return (
              <div key={tpl.id} className={`sys-card template-card ${tpl.retired ? 'retired' : ''}`} data-testid={`template-card-${tpl.id}`}>
                <div className="row-between">
                  <strong>{tpl.customName || t(tpl.nameKey ?? tpl.id)} <span className="mono muted small">r{tpl.activeRev}{tpl.retired ? ` · ${t('template.retired')}` : ''}</span></strong>
                  <span className="muted small">{t('template.totals', { personnel: num(d?.personnel ?? 0), cost: money(d?.estimatedCostCents ?? 0, true) })}</span>
                </div>
                <div className="template-equip small">
                  {Object.entries(d?.equipment ?? {}).map(([catId, qty]) => <span key={catId} className="eq-pill">{t(catId)} <b>{num(qty as number)}</b></span>)}
                </div>
                <div className="small muted">{t('template.derivedLine', { fuel: num(d?.fuelLitresPerDay ?? 0), supply: num(d?.supplyTonsPerDay ?? 0), training: d?.trainingDays ?? 0, speed: d?.speedKmh ?? 0 })}</div>
                <div className="template-components small">{rev.components.map((c) => `${c.count}× ${t(cat.unitTypes[c.type]?.nameKey ?? c.type)}`).join(' + ')}</div>
                {renaming?.id === tpl.id && (
                  <div className="template-rename-row">
                    <input type="text" value={renaming.name} aria-label={t('template.rename')} data-testid={`template-rename-input-${tpl.id}`} onChange={(e) => setRenaming({ id: tpl.id, name: e.target.value })} />
                    <button type="button" className="btn small primary" data-testid={`template-rename-save-${tpl.id}`} disabled={!renaming.name.trim()}
                      onClick={async () => { const res = await run('rename_template', { template: tpl.id, name: renaming.name }); if (res.ok) setRenaming(null); }}>{t('common.save')}</button>
                    <button type="button" className="btn small ghost" onClick={() => setRenaming(null)}>{t('common.cancel')}</button>
                  </div>
                )}
                <div className="button-row">
                  <button type="button" className="btn small" data-testid={`template-compare-${tpl.id}`} onClick={() => toggleCompare(tpl.id)}>{t('force.compare')}</button>
                  {!tpl.retired && (
                    <>
                      <button type="button" className="btn small" data-testid={`template-revise-${tpl.id}`} onClick={() => startEdit(tpl)}>{t('template.revise')}</button>
                      <button type="button" className="btn small" data-testid={`template-rename-${tpl.id}`} onClick={() => setRenaming({ id: tpl.id, name: tpl.customName ?? t(tpl.nameKey ?? tpl.id) })}>{t('template.rename')}</button>
                      <button type="button" className="btn small" data-testid={`template-duplicate-${tpl.id}`} onClick={() => void run('duplicate_template', { template: tpl.id, byTag: tag })}>{t('template.duplicate')}</button>
                      <button type="button" className="btn small ghost" data-testid={`template-retire-${tpl.id}`} onClick={() => void run('retire_template', { template: tpl.id })}>{t('template.retire')}</button>
                    </>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </section>

      <section className="panel" data-testid="formations-section">
        <div className="panel-head">
          <h2>{t('force.formations')}</h2>
          <div className="row-gap">
            <select aria-label={t('force.newFormation')} data-testid="formation-new-template" value={newFormation} onChange={(e) => setNewFormation(e.target.value)}>
              <option value="">{t('force.pickTemplate')}</option>
              {templates.filter((x) => !x.retired).map((tpl) => <option key={tpl.id} value={tpl.id}>{tpl.customName || t(tpl.nameKey ?? tpl.id)}</option>)}
            </select>
            <button type="button" className="btn small" data-testid="formation-new" disabled={!newFormation} onClick={async () => { const res = await run('create_formation', { tag, template: newFormation }); if (res.ok) setNewFormation(''); }}>{t('force.newFormation')}</button>
          </div>
        </div>
        <div className="sys-list">
          {view.formations.map((f) => <FormationCard key={f.id} camp={camp} f={f} view={view} tag={tag} templates={camp.templates ?? {}} preview={preview} setPreview={setPreview} refitPick={refitPick} setRefitPick={setRefitPick} run={run} selected={ui.inspectedFormationId === f.id} />)}
        </div>
      </section>

      <section className="panel" data-testid="decisions-section">
        <div className="panel-head"><h2>{t('decision.title')}</h2><span className="muted small">{t('decision.subtitle')}</span></div>
        <div className="sys-list">
          {cat.decisions.filter((d) => !d.countries?.length || d.countries.includes(tag)).map((d) => {
            const st = view.decisions.find((x) => x.id === d.id);
            const blocked = st?.blocked;
            return (
              <div key={d.id} className="sys-row">
                <div className="sys-row-main">
                  <strong>{t(d.nameKey)}</strong>
                  <span className="muted small">{t(d.descriptionKey)} · {t('decision.costLine', { cost: money(d.costCents, true), days: d.cooldownDays })}</span>
                  {blocked && <span className="badge warn">{t(`sys.error.${blocked}`)}</span>}
                </div>
                <button type="button" className="btn small" data-testid={`decision-use-${d.id}`} disabled={!!blocked} onClick={() => void run('use_decision', { tag, decision: d.id })}>{t('decision.use')}</button>
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}

function FormationCard(props: {
  camp: CampaignProjection; f: FormationView; view: CountrySystemsView; tag: string; templates: Record<string, TemplateView>;
  preview: { id: string; rev: number } | null; setPreview: (v: { id: string; rev: number } | null) => void;
  refitPick: Record<string, string>; setRefitPick: (v: Record<string, string>) => void;
  run: (op: string, args: Record<string, unknown>) => Promise<{ ok: boolean; code?: string }>; selected: boolean;
}) {
  const { t, num, pct, money } = useI18n();
  const { f, view, tag, templates, preview, setPreview, refitPick, setRefitPick, run } = props;
  const eq = props.camp.catalog?.equipment ?? {};
  const tpl = templates[f.templateId];
  const hasNewer = !!tpl && tpl.activeRev > f.templateRev;
  const r = f.readiness;
  return (
    <div className={`sys-card formation-card ${props.selected ? 'selected' : ''}`} data-testid={`formation-card-${f.id}`} onClick={() => uiStore.inspectFormation(f.id)}>
      <div className="row-between">
        <strong>{f.customName || t(f.nameKey ?? f.id)} <span className="mono muted small">r{f.templateRev}</span></strong>
        <span className={`badge ${r.fullyEquipped ? 'ok' : 'warn'}`} data-testid={`formation-readiness-${f.id}`}>{t('force.readiness')} {pct(r.readiness * 100)}</span>
      </div>
      <div className="muted small">{f.customName ? '' : f.id} · {t('force.templateLine', { template: tpl?.customName || t(tpl?.nameKey ?? f.templateId), rev: f.templateRev })}</div>
      <div className="muted small formation-dynamics" data-testid={`formation-dynamics-${f.id}`} data-training={f.training} data-supply={f.supply} data-fuel={f.fuel}>
        {t('force.dynamics', { training: f.training, supply: f.supply, fuel: f.fuel })}
      </div>
      {r.categories.length > 0 && (
        <div className="readiness-cats small">
          {r.categories.map((c) => (
            <span key={c.category} className={`eq-pill ${c.short > 0 ? 'short' : 'ok'}`} data-testid={`formation-cat-${f.id}-${c.category}`}>
              {t(c.category)} <b>{num(c.assigned)}/{num(c.required)}</b>{c.short > 0 ? ` · ${t('force.short', { n: c.short })}` : ''}{c.pending > 0 ? ` · ${t('force.pending', { n: c.pending })}` : ''}
            </span>
          ))}
        </div>
      )}
      {r.causes.length > 0 && (
        <ul className="readiness-causes small">
          {r.causes.map((c) => (
            <li key={c.key} data-testid={`formation-cause-${f.id}-${c.key}`}>
              <span className="cause-key">{t(`readiness.cause.${c.key}`, { penalty: c.penalty, value: c.value ?? '', outstanding: c.outstanding ?? 0 })}</span>
              <span className="muted"> — {t(`readiness.remedy.${c.key}`)}</span>
            </li>
          ))}
        </ul>
      )}
      {r.fullyEquipped && <div className="small ok-text" data-testid={`formation-ok-${f.id}`}>{t('readiness.equipmentOk')}</div>}
      <div className="formation-equip small muted">
        {Object.entries(f.equipment).map(([catId, models]) => (
          <span key={catId} className="eq-pill">{t(catId)}: {Object.entries(models).map(([m, q]) => `${num(q)}× ${t(eq[m]?.nameKey ?? m)}`).join(', ')}</span>
        ))}
      </div>
      <div className="button-row">
        {hasNewer && preview?.id !== f.id && (
          <button type="button" className="btn small" data-testid={`formation-revise-${f.id}`} onClick={async () => {
            const res = await run('preview_revision', { tag, formation: f.id, rev: tpl!.activeRev });
            if (res.ok) setPreview({ id: f.id, rev: tpl!.activeRev });
          }}>{t('force.reviseTo', { rev: tpl!.activeRev })}</button>
        )}
        {hasNewer && preview?.id === f.id && (
          <button type="button" className="btn small primary" data-testid={`formation-revise-confirm-${f.id}`} onClick={async () => {
            await run('apply_revision', { tag, formation: f.id, rev: preview.rev });
            setPreview(null);
          }}>{t('force.confirmRevision', { rev: preview.rev })}</button>
        )}
        <button type="button" className="btn small" data-testid={`formation-autofill-${f.id}`} onClick={(ev) => { ev.stopPropagation(); void run('auto_fill', { tag, formation: f.id }); }}>{t('force.autofill')}</button>
        <button type="button" className="btn small" data-testid={`formation-resupply-${f.id}`} disabled={(f.resupplyCostCents ?? 0) > view.budgetCents || ((f.supply ?? 0) >= 100 && (f.fuel ?? 0) >= 100)}
          onClick={(ev) => { ev.stopPropagation(); void run('resupply_formation', { tag, formation: f.id }); }}>
          {t('force.resupply', { cost: money(f.resupplyCostCents ?? 0, true) })}
        </button>
      </div>
      {r.categories.map((c) => {
        const candidates = Object.keys(view.stockpile).filter((m) => eq[m]?.category === c.category && (view.stockpile[m] ?? 0) > 0);
        if (candidates.length === 0) return null;
        const pick = refitPick[c.category] && candidates.includes(refitPick[c.category]) ? refitPick[c.category] : candidates[0];
        return (
          <div key={c.category} className="refit-row" onClick={(ev) => ev.stopPropagation()}>
            <span className="small muted">{t('force.refitReserve', { category: t(c.category), n: view.stockpile[pick] ?? 0 })}</span>
            <select aria-label={t('force.refitModel', { category: t(c.category) })} data-testid={`formation-refit-model-${f.id}-${c.category}`} value={pick} onChange={(e) => setRefitPick({ ...refitPick, [c.category]: e.target.value })}>
              {candidates.map((m) => <option key={m} value={m}>{t(eq[m].nameKey)}</option>)}
            </select>
            <button type="button" className="btn small" data-testid={`formation-refit-${f.id}-${c.category}`} onClick={() => void run('refit', { tag, formation: f.id, category: c.category, toModel: pick })}>{t('force.refit')}</button>
          </div>
        );
      })}
    </div>
  );
}
