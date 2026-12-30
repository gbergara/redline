// Map-first government panel: leadership portraits, cabinet appointment cards, national mood and
// modifiers. All appointments persist in the campaign layer and modify operational formulas.

import { useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { activeAppointments, activeCountry } from '../campaign/logic';
import { charactersOf, getCharacter, leaderFor, roleCharacter, TRAIT_DEFS } from '../campaign/roster';
import { Portrait } from './Portrait';
import { Flag } from './Flag';
import { Icon } from './icons';
import { uiStore } from './uiState';
import { TraitChips } from './CharacterInspector';
import { HelpButton } from './HelpButton';

type CabinetRole = 'finance' | 'foreign' | 'defence' | 'general';
const CABINET: CabinetRole[] = ['finance', 'foreign', 'defence', 'general'];

function Meter(props: { labelKey: string; valueBps: number; tone?: 'good' | 'warn' | 'bad' }) {
  const { t, pct } = useI18n();
  const v = Math.max(0, Math.min(100, Math.round(props.valueBps / 100)));
  const tone = props.tone ?? (v >= 60 ? 'good' : v >= 40 ? 'warn' : 'bad');
  return (
    <div className={`gov-meter tone-${tone}`}>
      <span className="gov-meter-label">{t(props.labelKey)}</span>
      <span className="gov-meter-track"><i style={{ width: `${v}%` }} /></span>
      <b>{pct(props.valueBps)}</b>
    </div>
  );
}

function EffectPills(props: { effects: Array<{ type: string; value?: unknown; key?: string | null; days?: number | null }> }) {
  const { t, money, num } = useI18n();
  return (
    <>
      {props.effects.map((ef, i) => {
        let label = ef.type;
        if (ef.type === 'flag') label = t('path.effect.flag', { value: String(ef.value ?? '') });
        else if (ef.type === 'modifier') label = t('path.effect.modifier', { key: String(ef.key ?? ''), value: num(Number(ef.value ?? 0)), days: num(Number(ef.days ?? 0)) });
        else if (ef.type === 'budget_cents') label = t('path.effect.budget_cents', { value: money(Number(ef.value ?? 0), true) });
        else if (ef.type === 'research_progress') label = t('path.effect.research_progress', { value: num(Number(ef.value ?? 0)) });
        else if (ef.type === 'intel_security') label = t('path.effect.intel_security', { value: num(Number(ef.value ?? 0)) });
        return <span key={`${ef.type}-${i}`} className="eq-pill">{label}</span>;
      })}
    </>
  );
}

function PathPanel() {
  const { t, money, date, pct, num } = useI18n();
  const { store, snap } = useCampaign();
  const proj = snap.projection;
  const tag = snap.state.activeTag;
  const camp = proj?.campaign;
  const view = camp?.countries?.[tag];
  const paths = view?.paths ?? [];
  if (paths.length === 0) return null;
  return (
    <section className="panel" data-testid="path-panel">
      <div className="panel-head">
        <h2>{t('path.title')}</h2>
        <span className="muted small">{t('path.subtitle')}</span>
      </div>
      <div className="sys-list">
        {paths.map((p) => {
          const active = p.activeStep;
          const statusKey = p.status === 'available' ? 'available' : p.status === 'active' ? 'active' : p.status === 'awaiting' ? 'awaiting' : 'completed';
          const tone = p.status === 'completed' ? 'ok' : p.status === 'active' ? 'partial' : p.status === 'awaiting' ? 'warn' : '';
          return (
            <div key={p.id} className="sys-card" data-testid={`path-card-${p.id}`} data-status={p.status}>
              <div className="row-between">
                <strong>{t(p.nameKey)}</strong>
                <span className={`badge ${tone}`} data-testid={`path-status-${p.id}`}>{t(`path.${statusKey}`)}</span>
              </div>
              {active && (
                <div data-testid={`path-active-${p.id}`}>
                  <div className="row-between small">
                    <span>{t(active.nameKey)} · {t('path.progress', { done: num(active.elapsedDays), total: num(active.durationDays), remaining: num(active.remainingDays) })}</span>
                    <span className="mono small">{pct(active.progressBps)}</span>
                  </div>
                  <div className="bar-track"><i style={{ width: `${Math.min(100, Math.round(active.progressBps / 100))}%` }} /></div>
                  <div className="design-preview small"><EffectPills effects={active.effects} /></div>
                </div>
              )}
              {(p.status === 'available' || p.status === 'awaiting') && p.options.map((opt) => (
                <div key={opt.id} data-testid={`path-option-${p.id}-${opt.id}`}>
                  <div className="row-between small">
                    <span>{t(opt.nameKey)} · {t('path.cost', { cost: money(opt.costCents, true) })} · {t('path.progress', { done: 0, total: num(opt.durationDays), remaining: num(opt.durationDays) })}</span>
                    <button
                      type="button"
                      className="btn small primary"
                      data-testid={p.status === 'available' ? `path-start-${p.id}` : `path-next-${p.id}-${opt.id}`}
                      disabled={!!opt.blocked}
                      title={opt.blocked ? t('path.locked', { code: t(`sys.error.${opt.blocked}`) }) : ''}
                      onClick={() => void store.systemCommand(p.status === 'available' ? 'start_path' : 'choose_path_step', p.status === 'available' ? { tag, path: p.id } : { tag, path: p.id, step: opt.id })}
                    >
                      {p.status === 'available' ? t('path.start') : t('path.continue')}
                    </button>
                  </div>
                  <div className="design-preview small"><EffectPills effects={opt.effects} /></div>
                  {opt.blocked && <span className="badge warn">{t(`sys.error.${opt.blocked}`)}</span>}
                </div>
              ))}
              {p.status === 'completed' && (
                <div className="muted small" data-testid={`path-completed-${p.id}`}>{t('path.completedOn')}{p.completedTick !== null ? ` ${date(p.completedTick)}` : ' —'}</div>
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}

export function GovernmentPanel() {
  const { t, pct, date, money } = useI18n();
  const { store, snap } = useCampaign();
  const [appointing, setAppointing] = useState<CabinetRole | null>(null);
  const [showAllModifiers, setShowAllModifiers] = useState(false);
  const proj = snap.projection;
  if (!proj) return <div className="dock-empty">{t('app.loading')}</div>;
  const tag = snap.state.activeTag;
  const country = activeCountry(snap.state, proj);
  const appt = activeAppointments(snap.state, tag);
  const infrastructureCost = proj.campaign?.constructionCatalog?.[tag]?.find((d) => d.kind === 'infrastructure')?.costCents ?? 0;
  const meta = proj.campaign?.catalog?.countries?.find((c) => c.tag === tag);
  const leader = leaderFor(tag, meta);
  const deputy = roleCharacter(tag, 'deputy');
  const pool = charactersOf(tag).filter((c) => c.role !== 'leader' || c.id === leader?.id);
  const slot = country.slot;
  const term = 1460;
  const offset = (slot * 137) % term;
  const politics = proj.campaign?.countries?.[tag]?.politics;
  const daysToElection = politics ? Math.max(0, politics.nextElectionTick - snap.tick) : term - ((snap.tick + offset) % term);
  const nextElectionTick = politics?.nextElectionTick ?? snap.tick + daysToElection;
  const legitimacy = Math.max(0, Math.min(10_000, Math.round(country.coalitionSeatsBps * 0.55 + country.stabilityBps * 0.45)));
  const approval = politics?.approvalBps ?? Math.max(0, Math.min(10_000, Math.round(country.stabilityBps * 0.7 + country.warSupportBps * 0.3)));
  const govTitleKey = tag === 'DEU' ? 'role.leader' : 'role.leader';

  return (
    <div className="gov-panel" data-testid="government-panel">
      <div className="gov-lead">
        <div className="gov-lead-portraits">
          {leader && (
            <div className="gov-leader">
              <Portrait character={leader} size={96} eager onClick={() => uiStore.openCharacter(leader.id)} />
              <div className="gov-leader-meta">
                <span className="gov-eyebrow">{t(govTitleKey)}</span>
                <strong>{leader.name}</strong>
                <span className="gov-title">{leader.title} · {t('dossier.ageShort', { age: leader.age })}</span>
                <TraitChips c={leader} state={snap.state} compact />
              </div>
            </div>
          )}
          {deputy && (
            <button type="button" className="gov-deputy" onClick={() => uiStore.openCharacter(deputy.id)} title={deputy.name}>
              <Portrait character={deputy} size={52} eager />
              <span>
                <small>{t('government.deputy')}</small>
                <strong>{deputy.name}</strong>
              </span>
            </button>
          )}
        </div>
        <div className="gov-country-line">
          <Flag tag={tag} size={16} />
          <span>{t(`country.${tag}`)}</span>
          <span className="gov-sep" />
          <span>{t(`politics.sub.${country.subideologyKey}`)}</span>
          <span className="gov-sep" />
          <span className="gov-power">{t(`powerRank.${country.powerRankKey}`)}</span>
          <HelpButton chapter="overview" testId="help-government" />
        </div>
        <div className="gov-meters">
          <Meter labelKey="government.approval" valueBps={approval} />
          <Meter labelKey="hud.stability" valueBps={country.stabilityBps} />
          <Meter labelKey="hud.warSupport" valueBps={country.warSupportBps} />
          <Meter labelKey="government.legitimacy" valueBps={legitimacy} />
        </div>
        <div className="gov-election">
          <Icon name="calendar" size={12} />
          <span>{t('government.nextElection', { date: date(nextElectionTick), days: daysToElection })}</span>
          <span className="gov-sep" />
          <span>{t('government.seats', { seats: pct(country.coalitionSeatsBps) })}</span>
        </div>
      </div>

      <PathPanel />

      <div className="gov-section-head">
        <h3>{t('government.cabinet')}</h3>
        <span className="muted small">{t('government.cabinetHint')}</span>
      </div>
      <div className="cabinet-grid">
        {CABINET.map((role) => {
          const c = appt[role];
          const statKey = role === 'finance' ? 'stat.econ' : role === 'foreign' ? 'stat.diplo' : 'stat.mil';
          return (
            <article key={role} className={`cabinet-card role-${role}`} data-testid={`cabinet-${role}`}>
              <div className="cabinet-card-head">
                <Portrait character={c} size={56} onClick={() => c && uiStore.openCharacter(c.id)} />
                <div className="cabinet-card-body">
                  <span className="cabinet-role">{t(`role.${role}`)}</span>
                  <strong>{c?.name ?? '—'}</strong>
                  {c && <span className="cabinet-stat">{t(statKey)} {c.stats[role === 'finance' ? 'econ' : role === 'foreign' ? 'diplo' : 'mil']}/10</span>}
                </div>
              </div>
              {c && <TraitChips c={c} state={snap.state} compact />}
              <div className="cabinet-card-foot">
                <button type="button" className="btn small" data-testid={`appoint-open-${role}`} onClick={() => setAppointing(appointing === role ? null : role)}>
                  {t('government.appoint')}
                </button>
                <button type="button" className="btn small ghost" onClick={() => c && uiStore.openCharacter(c.id)}>
                  {t('government.dossier')}
                </button>
              </div>
              {appointing === role && (
                <div className="appoint-list" data-testid={`appoint-list-${role}`}>
                  <div className="appoint-title">{t('government.chooseMinister', { role: t(`role.${role}`) })}</div>
                  {pool.filter((cand) => cand.id !== c?.id).map((cand) => {
                    const stat = role === 'finance' ? cand.stats.econ : role === 'foreign' ? cand.stats.diplo : cand.stats.mil;
                    return (
                      <button
                        key={cand.id}
                        type="button"
                        className="appoint-candidate"
                        data-testid={`appoint-${role}-${cand.id}`}
                        onClick={() => { store.appointMinister(tag, role, cand.id); setAppointing(null); }}
                      >
                        <Portrait character={cand} size={40} />
                        <span className="appoint-candidate-body">
                          <strong>{cand.name}</strong>
                          <small>{t(`role.${cand.role}`)} · {t('government.candidateStat', { stat: t(statKey), value: stat })}</small>
                          <TraitChips c={cand} state={snap.state} compact />
                        </span>
                        <Icon name="chevronRight" size={14} />
                      </button>
                    );
                  })}
                </div>
              )}
            </article>
          );
        })}
      </div>

      <div className="gov-section-head">
        <h3>{t('government.modifiers')}</h3>
        <button type="button" className="btn small ghost" onClick={() => setShowAllModifiers((v) => !v)}>
          {showAllModifiers ? t('common.less') : t('common.more')}
        </button>
      </div>
      <div className="modifier-list">
        <div className="modifier-row">
          <Icon name="war" size={13} />
          <span>{t('modifier.readiness')}</span>
          <b className={snap.state.modifiers.readinessBonus >= 0 ? 'pos' : 'neg'}>{snap.state.modifiers.readinessBonus >= 0 ? '+' : ''}{snap.state.modifiers.readinessBonus}</b>
        </div>
        <div className="modifier-row">
          <Icon name="factory" size={13} />
          <span>{t('modifier.construction')}</span>
          <b className={snap.state.modifiers.constructionSpeedBonus >= 0 ? 'pos' : 'neg'}>{snap.state.modifiers.constructionSpeedBonus >= 0 ? '+' : ''}{snap.state.modifiers.constructionSpeedBonus}%</b>
        </div>
        <div className="modifier-row">
          <Icon name="diplomacy" size={13} />
          <span>{t('modifier.diplomacy')}</span>
          <b className={snap.state.modifiers.diplomacyBonus >= 0 ? 'pos' : 'neg'}>{snap.state.modifiers.diplomacyBonus >= 0 ? '+' : ''}{snap.state.modifiers.diplomacyBonus}</b>
        </div>
        {showAllModifiers && (
          <>
            <div className="modifier-row">
              <Icon name="treasury" size={13} />
              <span>{t('modifier.constructionNext')}</span>
              <b>{money(infrastructureCost, true)}</b>
            </div>
            <div className="modifier-row">
              <Icon name="politics" size={13} />
              <span>{t('modifier.election')}</span>
              <b>{t('modifier.electionDays', { days: daysToElection })}</b>
            </div>
            {appt.finance && (
              <div className="modifier-note">
                <Icon name={TRAIT_DEFS[appt.finance.traits[0]]?.icon ?? 'gauge'} size={12} />
                <span>{t('modifier.financeNote', { name: appt.finance.name })}</span>
              </div>
            )}
            {getCharacter(snap.state.appointments[tag]?.general) && (
              <div className="modifier-note">
                <Icon name="war" size={12} />
                <span>{t('modifier.generalNote', { name: getCharacter(snap.state.appointments[tag]?.general)?.name ?? '' })}</span>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}
