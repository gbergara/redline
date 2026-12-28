// Economy, production overview and map-based construction queue.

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

export function EconomyPanel() {
  const { t, money, pct, num } = useI18n();
  const { snap } = useCampaign();
  const proj = snap.projection;
  if (!proj) return <div className="dock-empty">{t('app.loading')}</div>;
  const tag = snap.state.activeTag;
  const c = activeCountry(snap.state, proj);
  const appt = activeAppointments(snap.state, tag);
  const cycleKey = ['trough', 'recovery', 'expansion', 'peak', 'slowdown'][c.cycleStage] ?? 'expansion';
  const gdp = c.gdpMicro / 1_000_000;
  const completed = Object.values(snap.state.constructions).filter((p) => p.tag === tag && p.status === 'complete');
  const building = Object.values(snap.state.constructions).filter((p) => p.tag === tag && p.status === 'building');
  return (
    <div className="economy-panel" data-testid="economy-panel">
      <div className="econ-head">
        <Flag tag={tag} size={18} />
        <strong>{t('economy.title')}</strong>
        <span className="muted small">{t('economy.subtitle', { country: t(`country.${tag}`) })}</span>
        <HelpButton chapter="budget" testId="help-budget" />
      </div>
      <div className="econ-hero">
        <div className="econ-hero-main">
          <span className="hud-label">{t('hud.treasury')}</span>
          <strong>{money(c.treasury, true)}</strong>
          <small>{t('economy.debtService', { pct: pct(c.debtRatioBps) })}</small>
        </div>
        <div className="econ-hero-side">
          <span><small>{t('economy.gdp')}</small><b>${num(Math.round(gdp))}M</b></span>
          <span><small>{t('hud.debt')}</small><b>{money(c.debt, true)}</b></span>
          <span><small>{t('hud.policyRate')}</small><b>{pct(c.policyRateBps)}</b></span>
        </div>
      </div>
      <div className="econ-grid">
        <div><span>{t('hud.inflation')}</span><b>{pct(c.inflationAnnualBps)}</b></div>
        <div><span>{t('economy.growth')}</span><b>{pct(c.potentialGrowthBps)}</b></div>
        <div><span>{t('economy.cycle')}</span><b>{t(`economy.cycle.${cycleKey}`)}</b></div>
        <div><span>{t('economy.spending')}</span><b>{pct(c.spendEnvelopeBps)}</b></div>
        <div><span>{t('economy.balance')}</span><b>{pct(c.lastBalanceBps)}</b></div>
        <div><span>{t('economy.fx')}</span><b>{pct(c.fxBps)}</b></div>
      </div>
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
      <div className="econ-modifiers">
        <div><Icon name="factory" size={12} /><span>{t('modifier.construction')}</span><b>{snap.state.modifiers.constructionSpeedBonus >= 0 ? '+' : ''}{snap.state.modifiers.constructionSpeedBonus}%</b></div>
        <div><Icon name="treasury" size={12} /><span>{t('economy.projectsComplete')}</span><b>{completed.length}</b></div>
        <div><Icon name="road" size={12} /><span>{t('economy.projectsActive')}</span><b>{building.length}</b></div>
      </div>
      <p className="econ-note"><Icon name="info" size={12} /> {t('economy.note')}</p>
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
