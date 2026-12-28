// Economy, production overview and map-based construction queue. The dock tab shows the compact
// summary; the full-screen National Command Center passes `wide` for the expandable workspace.

import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { activeAppointments, activeCountry } from '../campaign/logic';
import type { ConstructionKind } from '../campaign/types';
import { Portrait } from './Portrait';
import { Flag } from './Flag';
import { Icon, type IconName } from './icons';
import { uiStore } from './uiState';
import { TraitChips } from './CharacterInspector';
import { HelpButton } from './HelpButton';

const ECONOMIC_LAWS = new Set([
  'fiscal_rule', 'tax_structure', 'labour_market', 'welfare_state', 'immigration_policy',
  'energy_policy', 'education_model', 'health_system', 'trade_policy', 'regional_governance',
]);

export function EconomyPanel(props: { wide?: boolean } = {}) {
  const wide = props.wide === true;
  const { t, money, pct, num } = useI18n();
  const { store, snap } = useCampaign();
  const proj = snap.projection;
  const c = proj ? activeCountry(snap.state, proj) : null;
  const tag = snap.state.activeTag;
  const [corp, setCorp] = useState(c?.taxCorpBps ?? 1500);
  const [pop, setPop] = useState(c?.taxPopBps ?? 2000);
  const [policy, setPolicy] = useState(c?.policyRateBps ?? 400);
  const [spend, setSpend] = useState(c?.spendEnvelopeBps ?? 9000);
  const [feedback, setFeedback] = useState<{ key: string; tone: 'ok' | 'bad'; code?: string } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [lawDrafts, setLawDrafts] = useState<Record<number, number>>({});

  useEffect(() => {
    if (!c) return;
    setCorp(c.taxCorpBps);
    setPop(c.taxPopBps);
    setPolicy(c.policyRateBps);
    setSpend(c.spendEnvelopeBps);
  }, [c?.slot, c?.taxCorpBps, c?.taxPopBps, c?.policyRateBps, c?.spendEnvelopeBps]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!proj || !c) return <div className="dock-empty">{t('app.loading')}</div>;
  const appt = activeAppointments(snap.state, tag);
  const cycleKey = ['trough', 'recovery', 'expansion', 'peak', 'slowdown'][c.cycleStage] ?? 'expansion';
  const completed = Object.values(snap.state.constructions).filter((p) => p.tag === tag && p.status === 'complete');
  const building = Object.values(snap.state.constructions).filter((p) => p.tag === tag && p.status === 'building');
  const systems = proj.campaign?.countries?.[tag];
  const meta = proj.campaign?.catalog?.countries?.find((x) => x.tag === tag);
  const wb = meta?.indicators ?? {};
  const hasHistory = Object.keys(wb).length > 0;
  const industrial = systems?.industrial;
  const regionProfile = (field: 'industry' | 'energy' | 'resources' | 'agriculture') => {
    const counts = new Map<string, number>();
    for (const rg of meta?.regions ?? []) for (const tagKey of rg[field]) counts.set(tagKey, (counts.get(tagKey) ?? 0) + 1);
    return [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  };
  const gdpCents = Math.round(c.gdpMicro / 10_000);
  const taxRateDraft = corp + pop;
  const annualRevenue = Math.round((gdpCents * taxRateDraft) / 10_000);
  const monthlyRevenue = Math.round(annualRevenue / 12);
  const monthlySpend = Math.round((monthlyRevenue * c.spendEnvelopeBps) / 10_000);
  const monthlyBalance = monthlyRevenue - monthlySpend;
  const draftMonthlySpend = Math.round((monthlyRevenue * spend) / 10_000);
  const draftBalance = monthlyRevenue - draftMonthlySpend;
  const debtGate = proj.constants.restructuringGateBps;
  const debtRiskPct = Math.min(100, Math.max(0, (c.debtRatioBps / Math.max(1, debtGate)) * 100));
  const taxDirty = corp !== c.taxCorpBps || pop !== c.taxPopBps;
  const policyDirty = policy !== c.policyRateBps;
  const spendDirty = spend !== c.spendEnvelopeBps;
  const laws = c.laws.filter((l) => ECONOMIC_LAWS.has(proj.catalogs.laws.find((d) => d.law === l.law)?.key ?? ''));
  const ready = snap.state.ready;

  const submit = async (key: string, action: string, args: Record<string, number>) => {
    if (busy) return;
    setBusy(key);
    setFeedback(null);
    const ack = await store.submitSim({ action, ...args });
    setBusy(null);
    setFeedback(ack.ok ? { key: 'economy.applied', tone: 'ok' } : { key: 'sys.error', tone: 'bad', code: ack.code });
  };

  const changeLaw = async (law: number, stance: number) => {
    const key = `law-${law}`;
    if (busy) return;
    setBusy(key);
    const ack = await store.submitSim({ action: 'changeLaw', country: c.slot, law, stance });
    setBusy(null);
    setFeedback(ack.ok ? { key: 'economy.lawApplied', tone: 'ok' } : { key: 'sys.error', tone: 'bad', code: ack.code });
  };

  const monthlyFmt = (cents: number) => money(cents, true);

  return (
    <div className={`economy-panel ${wide ? 'wide' : ''}`} data-testid="economy-panel">
      <div className="econ-head">
        <Flag tag={tag} size={18} />
        <strong>{t('economy.title')}</strong>
        <span className="muted small">{t('economy.subtitle', { country: t(`country.${tag}`) })}</span>
        <HelpButton chapter="budget" testId="help-budget" />
        {!wide && (
          <button type="button" className="btn small ghost econ-expand" data-testid="economy-expand" onClick={() => uiStore.openNational('economy')}>
            <Icon name="layers" size={12} /> {t('national.openShort')}
          </button>
        )}
      </div>

      <div className="econ-hero">
        <div className="econ-hero-main">
          <span className="hud-label">{t('hud.treasury')}</span>
          <strong data-testid="economy-treasury">{money(c.treasury, true)}</strong>
          <small>{t('economy.debtService', { pct: pct(c.debtRatioBps) })} · {t('economy.interestRate', { pct: pct(c.interestRateBps) })}</small>
        </div>
        <div className="econ-hero-side">
          <span><small>{t('economy.gdp')}</small><b data-testid="economy-gdp">{money(gdpCents, true)}</b></span>
          <span><small>{t('hud.debt')}</small><b>{money(c.debt, true)}</b></span>
          <span><small>{t('hud.policyRate')}</small><b>{pct(c.policyRateBps)}</b></span>
        </div>
      </div>

      <div className="econ-kpi-grid">
        <div><span>{t('hud.debtRatio')}</span><b>{pct(c.debtRatioBps)}</b><i className={c.restructuring ? 'risk bad' : 'risk'}><em style={{ width: `${debtRiskPct}%` }} /></i></div>
        <div><span>{t('economy.interestRateLabel')}</span><b>{pct(c.interestRateBps)}</b><small>{t('economy.interestDerived')}</small></div>
        <div><span>{t('hud.inflation')}</span><b>{pct(c.inflationAnnualBps)}</b><small>{t('economy.inflationQuarter', { pct: pct(c.inflationQuarterBps) })}</small></div>
        <div><span>{t('economy.growth')}</span><b>{pct(c.potentialGrowthBps)}</b><small>{t(`economy.cycle.${cycleKey}`)}</small></div>
        <div><span>{t('economy.balance')}</span><b>{pct(c.lastBalanceBps)}</b><small>{t('economy.balanceDerived', { value: monthlyFmt(monthlyBalance) })}</small></div>
        <div><span>{t('economy.spending')}</span><b>{pct(c.spendEnvelopeBps)}</b><small>{t('economy.spendingDerived', { value: monthlyFmt(monthlySpend) })}</small></div>
        <div><span>{t('economy.fx')}</span><b>{pct(c.fxBps)}</b></div>
        <div><span>{t('economy.restructuring')}</span><b className={c.restructuring ? 'bad-text' : 'ok-text'}>{t(c.restructuring ? 'economy.atRisk' : 'economy.stable')}</b></div>
      </div>

      {feedback && (
        <p className={`econ-feedback ${feedback.tone}`} data-testid="econ-feedback" role="status">
          {t(feedback.key, feedback.code ? { code: t(feedback.code) } : {})}
        </p>
      )}

      {appt.finance && (
        <button type="button" className="econ-minister" onClick={() => appt.finance && uiStore.openCharacter(appt.finance.id)}>
          <Portrait character={appt.finance} size={46} />
          <span className="econ-minister-body">
            <small>{t('role.finance')}</small>
            <strong>{appt.finance.name}</strong>
            <TraitChips c={appt.finance} state={snap.state} compact />
          </span>
          <Icon name="chevronRight" size={14} />
        </button>
      )}

      <section className="econ-section" data-testid="econ-levers">
        <h3 className="econ-section-title">{t('economy.leversTitle')}</h3>
        <p className="econ-note"><Icon name="info" size={12} /> {t('economy.leversNote')}</p>
        <div className="econ-levers">
          <div className="econ-lever-card">
            <div className="econ-lever-head">
              <strong>{t('economy.taxRates')}</strong>
              <b data-testid="econ-tax-total">{pct(taxRateDraft)}</b>
            </div>
            <label className="econ-slider">
              <span>{t('economy.corpTax')} <b>{pct(corp)}</b></span>
              <input type="range" min={0} max={6000} step={50} value={corp} data-testid="econ-corp-tax" onChange={(e) => setCorp(Number(e.target.value))} />
            </label>
            <label className="econ-slider">
              <span>{t('economy.popTax')} <b>{pct(pop)}</b></span>
              <input type="range" min={0} max={6000} step={50} value={pop} data-testid="econ-pop-tax" onChange={(e) => setPop(Number(e.target.value))} />
            </label>
            <div className="econ-lever-preview">
              <span>{t('economy.estAnnualRevenue')}</span>
              <b data-testid="econ-preview-revenue">{money(annualRevenue, true)}</b>
            </div>
            <div className="econ-lever-preview">
              <span>{t('economy.estMonthlyBalance')}</span>
              <b className={draftBalance < 0 ? 'bad-text' : 'ok-text'}>{monthlyFmt(draftBalance)}</b>
            </div>
            <button type="button" className="btn small primary" data-testid="econ-apply-tax" disabled={!taxDirty || !ready || busy !== null} onClick={() => void submit('tax', 'setTaxRates', { country: c.slot, corpBps: corp, popBps: pop })}>
              {t('economy.applyTax')}
            </button>
          </div>

          <div className="econ-lever-card">
            <div className="econ-lever-head">
              <strong>{t('economy.monetary')}</strong>
              <b>{pct(policy)}</b>
            </div>
            <label className="econ-slider">
              <span>{t('hud.policyRate')} <b>{pct(policy)}</b></span>
              <input type="range" min={0} max={2000} step={25} value={policy} data-testid="econ-policy-rate" onChange={(e) => setPolicy(Number(e.target.value))} />
            </label>
            <p className="econ-hint">{t('economy.monetaryHint')}</p>
            <div className="econ-lever-preview">
              <span>{t('economy.interestRateLabel')}</span>
              <b>{pct(c.interestRateBps)}</b>
            </div>
            <button type="button" className="btn small primary" data-testid="econ-apply-policy" disabled={!policyDirty || !ready || busy !== null} onClick={() => void submit('policy', 'setPolicyRate', { country: c.slot, rateBps: policy })}>
              {t('economy.applyPolicy')}
            </button>
          </div>

          <div className="econ-lever-card">
            <div className="econ-lever-head">
              <strong>{t('economy.spendingEnvelope')}</strong>
              <b>{pct(spend)}</b>
            </div>
            <label className="econ-slider">
              <span>{t('economy.spendOfRevenue')} <b>{pct(spend)}</b></span>
              <input type="range" min={5000} max={15000} step={100} value={spend} data-testid="econ-spend-envelope" onChange={(e) => setSpend(Number(e.target.value))} />
            </label>
            <p className="econ-hint">{t('economy.spendingHint')}</p>
            <div className="econ-lever-preview">
              <span>{t('economy.estMonthlySpend')}</span>
              <b>{monthlyFmt(draftMonthlySpend)}</b>
            </div>
            <div className="econ-lever-preview">
              <span>{t('economy.estMonthlyBalance')}</span>
              <b className={draftBalance < 0 ? 'bad-text' : 'ok-text'}>{monthlyFmt(draftBalance)}</b>
            </div>
            <button type="button" className="btn small primary" data-testid="econ-apply-spend" disabled={!spendDirty || !ready || busy !== null} onClick={() => void submit('spend', 'setSpendingEnvelope', { country: c.slot, spendBps: spend })}>
              {t('economy.applySpend')}
            </button>
          </div>
        </div>
      </section>

      <section className="econ-section" data-testid="econ-laws">
        <h3 className="econ-section-title">{t('economy.economicLaws')}</h3>
        <div className="econ-law-list">
          {laws.map((lawState) => {
            const def = proj.catalogs.laws.find((d) => d.law === lawState.law);
            const cooldown = lawState.cooldownUntil !== null && lawState.cooldownUntil > proj.tick;
            const draft = lawDrafts[lawState.law] ?? lawState.stance;
            return (
              <div key={lawState.law} className="econ-law-row" data-testid={`econ-law-row-${lawState.law}`} data-stance={lawState.stance}>
                <span className="econ-law-name"><strong>{t(`politics.law.${def?.key ?? lawState.law}`)}</strong><small>{t(`politics.law.${def?.key}.${lawState.stanceKey}`)}</small></span>
                <select aria-label={t(`politics.law.${def?.key}`)} value={draft} data-testid={`econ-law-${lawState.law}`} disabled={!lawState.unlocked || cooldown || !ready} onChange={(e) => setLawDrafts((prev) => ({ ...prev, [lawState.law]: Number(e.target.value) }))}>
                  {(def?.stances ?? []).map((st) => <option key={st.stance} value={st.stance}>{t(`politics.law.${def?.key}.${st.key}`)}</option>)}
                </select>
                <button type="button" className="btn small" data-testid={`econ-law-apply-${lawState.law}`} disabled={draft === lawState.stance || !lawState.unlocked || cooldown || !ready || busy !== null} onClick={() => void changeLaw(lawState.law, draft)}>
                  {t('politics.law.change')}
                </button>
              </div>
            );
          })}
        </div>
      </section>

      <section className="econ-section" data-testid="econ-industry">
        <h3 className="econ-section-title">{t('economy.industryTitle')}</h3>
        <div className="econ-industry-grid">
          <div><small>{t('economy.industrialCapacity')}</small><b>{num(industrial?.capacity ?? 0)}</b><span className="econ-mini-bar"><i style={{ width: `${Math.min(100, Math.round((industrial?.capacityUseBps ?? 0) / 100))}%` }} /></span><small>{t('economy.capacityUse', { pct: pct(industrial?.capacityUseBps ?? 0) })}</small></div>
          <div><small>{t('economy.factories')}</small><b>{num(industrial?.factoryCount ?? 0)}</b><small>{t('economy.buildingCapacity', { value: num(industrial?.buildingCapacity ?? 0) })}</small></div>
          <div><small>{t('economy.supplyHubs')}</small><b>{num(industrial?.supplyHubCount ?? 0)}</b></div>
          <div><small>{t('economy.linesActive')}</small><b>{num((systems?.lines ?? []).filter((l) => l.active).length)}</b><small>{t('economy.linesTotal', { value: (systems?.lines ?? []).length })}</small></div>
          <div><small>{t('economy.designs')}</small><b>{num(systems?.designs?.length ?? 0)}</b></div>
          <div><small>{t('economy.contracts')}</small><b>{num((systems?.contracts ?? []).filter((k) => k.status === 'active').length)}</b></div>
          <div><small>{t('economy.projectsActive')}</small><b>{building.length}</b></div>
          <div><small>{t('economy.projectsComplete')}</small><b>{completed.length}</b></div>
        </div>
        <div className="econ-industry-foot">
          <span className="muted small">{t('modifier.construction')}: <b>{snap.state.modifiers.constructionSpeedBonus >= 0 ? '+' : ''}{snap.state.modifiers.constructionSpeedBonus}%</b></span>
          <button type="button" className="btn small" data-testid="econ-open-construction" onClick={() => { uiStore.setLeftSection('construction'); if (wide) uiStore.closeNational(); }}>
            <Icon name="factory" size={12} /> {t('construction.title')}
          </button>
        </div>
      </section>

      {(meta?.regions?.length ?? 0) > 0 && (
        <section className="econ-section" data-testid="econ-regional-base">
          <div className="econ-industry-foot">
            <h3 className="econ-section-title">{t('economy.regionalBase')}</h3>
            <button type="button" className="btn small" data-testid="econ-open-regions" onClick={() => uiStore.openNational('regions')}>
              <Icon name="globe" size={12} /> {t('economy.openRegions')}
            </button>
          </div>
          <div className="econ-region-profile">
            {(['industry', 'energy', 'resources', 'agriculture'] as const).map((field) => (
              <div key={field} className="region-tag-row" data-testid={`econ-region-profile-${field}`}>
                <small>{t(`regions.${field}`)}</small>
                <div>{regionProfile(field).map(([k, n]) => <span key={k} className="region-tag">{t(`region.tag.${k}`)} ×{n}</span>)}</div>
              </div>
            ))}
          </div>
          <p className="econ-note"><Icon name="info" size={12} /> {t('regions.coverage')} · {t('regions.note')}</p>
        </section>
      )}

      {hasHistory && (
        <section className="econ-section" data-testid="econ-history">
          <h3 className="econ-section-title">{t('ind.title')}</h3>
          <div className="econ-history-grid">
            <div><small>{t('ind.gdpPc')}</small><b>${num(wb.gdp_per_capita_usd)}</b></div>
            <div><small>{t('ind.unemployment')}</small><b>{pct(wb.unemployment_bps)}</b></div>
            <div><small>{t('ind.inflation')}</small><b>{pct(wb.inflation_annual_bps)}</b></div>
            <div><small>{t('ind.militarySpend')}</small><b>{pct(wb.military_spend_bps_gdp)}</b></div>
            <div><small>{t('ind.armedForces')}</small><b>{num(wb.armed_forces_personnel)}</b></div>
            <div><small>{t('ind.tradeOpenness')}</small><b>{pct(wb.trade_openness_bps_gdp)}</b></div>
            <div><small>{t('ind.electricityAccess')}</small><b>{pct(wb.electricity_access_bps)}</b></div>
            <div><small>{t('ind.energyUse')}</small><b>{num(wb.energy_use_kg_oe_pc)}</b></div>
            <div><small>{t('ind.electricityUse')}</small><b>{num(wb.electricity_use_kwh_pc)}</b></div>
            <div><small>{t('ind.urban')}</small><b>{pct(wb.urban_population_bps)}</b></div>
            <div><small>{t('ind.internet')}</small><b>{pct(wb.internet_users_bps)}</b></div>
            <div><small>{t('ind.lifeExpectancy')}</small><b>{num(wb.life_expectancy_centi_years / 100, 1)}</b></div>
          </div>
          <p className="econ-note"><Icon name="info" size={12} /> {t('ind.source')}</p>
        </section>
      )}

      <section className="econ-section" data-testid="econ-inflation-ring">
        <h3 className="econ-section-title">{t('economy.inflationTitle')}</h3>
        <div className="econ-inflation-bars">
          {c.inflationRingBps.map((v, i) => (
            <span key={i}><small>{t('economy.quarter', { n: i + 1 })}</small><i><em className={v < 0 ? 'neg' : v > 150 ? 'hot' : ''} style={{ height: `${Math.min(100, Math.max(6, Math.abs(v) / 2.5))}%` }} /></i><b>{pct(v)}</b></span>
          ))}
        </div>
        <p className="econ-note"><Icon name="info" size={12} /> {t('economy.note')}</p>
      </section>
    </div>
  );
}

export function ConstructionPanel() {
  const { t, money } = useI18n();
  const { store, snap } = useCampaign();
  const proj = snap.projection;
  if (!proj) return <div className="dock-empty">{t('app.loading')}</div>;
  const tag = snap.state.activeTag;
  const c = activeCountry(snap.state, proj);
  const projects = Object.values(snap.state.constructions).filter((p) => p.tag === tag).sort((a, b) => (a.startedTick - b.startedTick) || a.id.localeCompare(b.id));
  const activeKind = snap.mode === 'construct' ? snap.constructionKind : null;
  const catalog = proj.campaign?.constructionCatalog?.[tag] ?? [];
  const activeDef = activeKind ? catalog.find((d) => d.kind === activeKind) : null;
  return (
    <div className="construction-panel" data-testid="construction-panel">
      <div className="construct-head">
        <Flag tag={tag} size={18} />
        <strong>{t('construction.title')}</strong>
        <span className="muted small">{t('construction.budget', { treasury: money(c.treasury, true) })}</span>
        <HelpButton chapter="budget" testId="help-construction" />
      </div>
      <p className="construct-hint"><Icon name="mapPin" size={12} /> {t('construction.howTo')}</p>
      <div className="construct-grid">
        {catalog.map((def) => {
          const affordable = c.treasury >= def.costCents;
          return (
            <button
              key={def.kind}
              type="button"
              className={`construct-card ${activeKind === def.kind ? 'active' : ''} ${affordable ? '' : 'unaffordable'}`}
              data-testid={`construct-card-${def.kind}`}
              onClick={() => store.setConstructionKind(def.kind as ConstructionKind)}
            >
              <span className="construct-icon"><Icon name={def.icon as IconName} size={18} /></span>
              <span className="construct-body">
                <strong>{t(def.nameKey)}</strong>
                <small>{t(def.descKey)}</small>
                <span className="construct-meta"><b>{money(def.costCents, true)}</b> · {t('construction.days', { days: def.durationTicks })} · {t(def.effectKey)}</span>
              </span>
            </button>
          );
        })}
      </div>
      {activeKind && (
        <div className="construct-active-bar">
          <span><Icon name="mapPin" size={13} /> {t('construction.placing', { kind: t(activeDef?.nameKey ?? 'construction.title') })}</span>
          <button type="button" className="btn small" onClick={() => store.setMode('default')}>{t('common.cancel')}</button>
        </div>
      )}
      <div className="construct-queue-head">
        <h3>{t('construction.queue')}</h3>
        <span className="muted small">{t('construction.queueCount', { count: projects.length })}</span>
      </div>
      {projects.length === 0 ? (
        <p className="muted small" data-testid="construct-empty">{t('construction.empty')}</p>
      ) : (
        <ul className="construct-queue">
          {projects.map((p) => {
            const def = catalog.find((d) => d.kind === p.kind);
            const pctDone = Math.round(p.progress * 100);
            return (
              <li key={p.id} className={`construct-row status-${p.status}`} data-testid={`construct-row-${p.id}`} data-status={p.status}>
                <span className="construct-row-icon"><Icon name={(def?.icon ?? 'factory') as IconName} size={15} /></span>
                <span className="construct-row-main">
                  <span className="construct-row-top">
                    <strong>{t(def?.nameKey ?? p.nameKey)}</strong>
                    <span className={`badge ${p.status === 'complete' ? 'ok' : p.status === 'cancelled' ? 'broken' : 'partial'}`}>{t(`construction.status.${p.status}`)}</span>
                    <b>{pctDone}%</b>
                  </span>
                  <span className="construct-progress"><i style={{ width: `${pctDone}%` }} /></span>
                  <small>{t('construction.startedAt', { tick: p.startedTick })} · {money(p.costCents, true)}</small>
                </span>
                {p.status === 'building' && (
                  <button type="button" className="btn small ghost" aria-label={t('common.cancel')} onClick={() => store.cancelConstruction(p.id)}>
                    <Icon name="close" size={12} />
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
