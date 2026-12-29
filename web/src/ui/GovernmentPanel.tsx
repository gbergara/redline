// Map-first government panel: leadership portraits, cabinet appointment cards, national mood and
// modifiers. All appointments persist in the campaign layer and modify operational formulas.

import { useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { activeAppointments, activeCountry } from '../campaign/logic';
import { charactersOf, getCharacter, roleCharacter, TRAIT_DEFS } from '../campaign/roster';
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
  const leader = roleCharacter(tag, 'leader');
  const deputy = roleCharacter(tag, 'deputy');
  const pool = charactersOf(tag);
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
