import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import type { MirrorStore, MirrorState } from '../sim/mirror';
import { RejectionBanner } from './RejectionBanner';

export function DiplomacyPanel({ state, store }: { state: MirrorState; store: MirrorStore }) {
  const { t, num, pct } = useI18n();
  const projection = state.projection;
  const [motion, setMotion] = useState('2');
  const [target, setTarget] = useState(1);
  const [rate, setRate] = useState('5');
  const [natoTarget, setNatoTarget] = useState(1);

  useEffect(() => {
    if (!projection) return;
    const selected = state.selected;
    if (target === selected) {
      const next = projection.countries.find((c) => c.slot !== selected);
      if (next) setTarget(next.slot);
    }
    if (natoTarget === selected) {
      const next = projection.countries.find((c) => c.slot !== selected);
      if (next) setNatoTarget(next.slot);
    }
  }, [state.selected, target, natoTarget, projection]);

  if (!projection) return null;
  const selected = state.selected;
  const country = projection.countries.find((c) => c.slot === selected);
  if (!country) return null;
  const ready = state.status === 'ready';
  const constants = projection.constants;
  const un = projection.un;
  const nato = projection.nato;
  const tagOf = (slot: number) => projection.countries.find((c) => c.slot === slot)?.tag ?? `#${slot}`;
  const nameOf = (slot: number) => `${tagOf(slot)} — ${t(`country.${tagOf(slot)}`)}`;
  const motionDef = projection.catalogs.unMotions.find((m) => m.motion === Number(motion));
  const effectiveTarget = target === selected ? (projection.countries.find((c) => c.slot !== selected)?.slot ?? 0) : target;
  const effectiveNatoTarget =
    natoTarget === selected ? (projection.countries.find((c) => c.slot !== selected)?.slot ?? 0) : natoTarget;
  const isLeader = nato.leader === selected;
  const tierDef = projection.catalogs.subjectTiers.find((s) => s.tier === country.subjectTier);
  const subjects = projection.countries.filter(
    (c) => c.slot !== selected && c.subjectOverlord === selected && c.subjectTier > 0,
  );
  const tagsOrNone = (slots: number[]) =>
    slots.length === 0 ? t('diplomacy.nato.none') : slots.map((s) => tagOf(s)).join(', ');

  return (
    <section className="panel diplomacy-panel" data-testid="diplomacy-panel">
      <div className="panel-head">
        <h2>{t('diplomacy.title')}</h2>
        <span className="muted small">
          {country.tag} — {t(`country.${country.tag}`)}
        </span>
      </div>
      <RejectionBanner state={state} panel="diplomacy" />

      <h3>{t('diplomacy.un.title')}</h3>
      <div className="un-status" data-testid="un-status">
        <p className="muted small">
          {t('diplomacy.un.members', { count: un.gaMembers })} ·{' '}
          {t('diplomacy.un.budgetRate', { rate: pct(un.budgetRateBps, 2) })}
        </p>
        {un.active ? (
          <div className="un-proposal" data-testid="un-proposal" data-active="true">
            <p>
              <strong>{t(`diplomacy.motion.${un.motionKey}`)}</strong>{' '}
              <span className="muted small">{un.chamber.toUpperCase()}</span>
            </p>
            <p className="muted small">
              {t('diplomacy.un.proposer', { country: tagOf(un.proposer) })} ·{' '}
              {t('diplomacy.un.target', { country: tagOf(un.target) })}
            </p>
            <p className="small">
              {t('diplomacy.un.tally', { yes: un.yes, no: un.no, abstain: un.abstain })} ·{' '}
              {t('diplomacy.un.pending', { count: un.pendingVoters })}
            </p>
            <p className="muted small">
              {t('diplomacy.un.closes', { tick: un.closesTick })}
              {un.p5Veto ? ` · ${t('diplomacy.un.veto')}` : ''}
            </p>
          </div>
        ) : (
          <p className="muted small" data-testid="un-proposal" data-active="false">
            {t('diplomacy.un.none')}
          </p>
        )}
        {un.lastResultTick > 0 && (
          <p className="small" data-testid="un-last-result">
            {t('diplomacy.un.lastResult', {
              result: t(un.lastResultPassed ? 'diplomacy.un.passed' : 'diplomacy.un.failed'),
              tick: un.lastResultTick,
            })}
          </p>
        )}
      </div>

      <div className="un-form">
        <label className="field">
          <span>{t('diplomacy.un.motion')}</span>
          <select data-testid="un-motion" value={motion} onChange={(e) => setMotion(e.target.value)}>
            {projection.catalogs.unMotions.map((m) => (
              <option key={m.motion} value={String(m.motion)}>
                {t(`diplomacy.motion.${m.key}`)}
              </option>
            ))}
          </select>
        </label>
        <label className="field">
          <span>{t('diplomacy.un.target')}</span>
          <select
            data-testid="un-target"
            value={effectiveTarget}
            onChange={(e) => setTarget(Number(e.target.value))}
          >
            {projection.countries.map((c) => (
              <option key={c.slot} value={c.slot}>
                {nameOf(c.slot)}
              </option>
            ))}
          </select>
        </label>
        <label className="field">
          <span>
            {t('diplomacy.un.rate', {
              min: constants.unBudgetRateMinBps,
              max: constants.unBudgetRateMaxBps,
            })}
          </span>
          <input
            type="number"
            data-testid="un-rate"
            min={constants.unBudgetRateMinBps}
            max={constants.unBudgetRateMaxBps}
            value={rate}
            onChange={(e) => setRate(e.target.value)}
          />
        </label>
      </div>
      {motionDef && (
        <p className="muted small">
          {t('diplomacy.un.cost', {
            pp: num(motionDef.ppCost),
            days: motionDef.cooldownDays,
          })}
        </p>
      )}
      <button
        type="button"
        className="btn primary"
        data-testid="un-propose"
        disabled={!ready}
        onClick={() =>
          void store.submit({
            action: 'proposeUn',
            country: selected,
            motion: Number(motion),
            target: effectiveTarget,
            rateBps: Number.parseInt(rate, 10) || 0,
          })
        }
      >
        {t('diplomacy.un.propose')}
      </button>

      <h3>{t('diplomacy.nato.title')}</h3>
      <div className="nato-info" data-testid="nato-info">
        <p className="small">{t('diplomacy.nato.leader', { country: tagOf(nato.leader) })}</p>
        <p className="muted small">
          {t('diplomacy.nato.members')}: {tagsOrNone(nato.members)}
        </p>
        <p className="muted small">
          {t('diplomacy.nato.pending')}: {tagsOrNone(nato.pending)}
        </p>
        <p className="muted small">
          {t('diplomacy.nato.blacklisted')}: {tagsOrNone(nato.blacklisted)}
        </p>
        <p className="small" data-testid="nato-status" data-status={country.natoStatusKey}>
          {t('diplomacy.nato.status', { status: t(`diplomacy.nato.status.${country.natoStatusKey}`) })}
          {country.natoBlacklisted ? ` · ${t('diplomacy.nato.blacklisted')}` : ''}
          {country.article5Active ? ` · ${t('diplomacy.nato.article5Active')}` : ''}
        </p>
      </div>
      <div className="button-row">
        {country.natoStatus === 0 && (
          <button
            type="button"
            className="btn primary"
            data-testid="nato-apply"
            disabled={!ready}
            onClick={() => void store.submit({ action: 'natoApply', country: selected })}
          >
            {t('diplomacy.nato.apply')}
          </button>
        )}
        {country.natoStatus === 2 && (
          <>
            <button
              type="button"
              className="btn"
              data-testid="nato-leave"
              disabled={!ready}
              onClick={() => void store.submit({ action: 'natoLeave', country: selected })}
            >
              {t('diplomacy.nato.leave')}
            </button>
            <button
              type="button"
              className="btn"
              data-testid="nato-article5"
              disabled={!ready}
              onClick={() => void store.submit({ action: 'invokeArticle5', country: selected })}
            >
              {t('diplomacy.nato.article5')}
            </button>
          </>
        )}
      </div>
      <div className="button-row nato-target-row">
        <label className="field">
          <span>{t('diplomacy.nato.blacklist')}</span>
          <select
            data-testid="nato-target"
            value={effectiveNatoTarget}
            onChange={(e) => setNatoTarget(Number(e.target.value))}
          >
            {projection.countries
              .filter((c) => c.slot !== selected)
              .map((c) => (
                <option key={c.slot} value={c.slot}>
                  {nameOf(c.slot)}
                </option>
              ))}
          </select>
        </label>
        <button
          type="button"
          className="btn"
          data-testid="nato-blacklist"
          disabled={!ready || !isLeader}
          onClick={() =>
            void store.submit({
              action: 'natoBlacklist',
              actor: selected,
              target: effectiveNatoTarget,
            })
          }
        >
          {t('diplomacy.nato.blacklist')}
        </button>
      </div>
      {!isLeader && <p className="muted small">{t('diplomacy.nato.leaderOnly')}</p>}
      <ul className="hint-list muted small">
        <li>
          {t('diplomacy.nato.applyCost', {
            pp: num(constants.natoApplyPpCost),
            days: constants.natoProcessingDays,
          })}
        </li>
        <li>
          {t('diplomacy.nato.leaveCost', {
            pp: num(constants.natoLeavePpCost),
            days: constants.natoReapplyCooldownDays,
          })}
        </li>
        <li>{t('diplomacy.nato.article5Info', { days: constants.natoArticle5Days })}</li>
      </ul>

      <h3>{t('diplomacy.subjects.title')}</h3>
      <div className="subjects" data-testid="subjects">
        <p className="small" data-testid="subject-status" data-tier={country.subjectTierKey}>
          {t('diplomacy.subjects.status', { tier: t(`subject.${country.subjectTierKey}`) })}
          {country.subjectOverlord !== null
            ? ` · ${t('diplomacy.subjects.overlord', { country: tagOf(country.subjectOverlord) })}`
            : ''}
        </p>
        {tierDef && !tierDef.canDeclareWar && (
          <p className="muted small">{t('diplomacy.subjects.cannotDeclare')}</p>
        )}
        {tierDef && (
          <p className="muted small">
            {t('diplomacy.subjects.tribute', {
              civilian: pct(tierDef.civilianIndustryBps, 1),
              manpower: pct(tierDef.manpowerShareBps, 1),
            })}
          </p>
        )}
        {subjects.length === 0 ? (
          <p className="muted small" data-testid="subjects-none">
            {t('diplomacy.subjects.none')}
          </p>
        ) : (
          <ul className="plain-list" data-testid="subjects-list">
            {subjects.map((s) => (
              <li key={s.slot} data-testid={`subject-row-${s.slot}`}>
                {t('diplomacy.subjects.list', {
                  country: s.tag,
                  tier: t(`subject.${s.subjectTierKey}`),
                })}
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}
