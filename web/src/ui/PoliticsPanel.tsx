import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import type { MirrorStore, MirrorState } from '../sim/mirror';
import type { LawDef, LawStateProjection } from '../sim/types';
import { RejectionBanner } from './RejectionBanner';

function signedPct(pct: (bps: number, digits?: number) => string, bps: number): string {
  const formatted = pct(Math.abs(bps), 2);
  if (bps > 0) return `+${formatted}`;
  if (bps < 0) return `-${formatted}`;
  return formatted;
}

function LawRow(props: {
  law: LawStateProjection;
  def: LawDef | undefined;
  tick: number;
  ready: boolean;
  countrySlot: number;
  store: MirrorStore;
}) {
  const { law, def, tick, ready, countrySlot, store } = props;
  const { t, num, pct } = useI18n();
  const [stance, setStance] = useState(law.stance);

  useEffect(() => {
    setStance(law.stance);
  }, [law.stance]);

  const stanceDef = def?.stances.find((s) => s.stance === law.stance);
  const cooldownActive = law.cooldownUntil !== null && law.cooldownUntil > tick;
  const changeDisabled = !ready || !law.unlocked || cooldownActive;

  return (
    <article className="law-row" data-testid={`law-row-${law.law}`} data-stance={law.stance}>
      <div className="law-head">
        <strong>{t(`politics.law.${law.key}`)}</strong>
        {!law.unlocked && <span className="badge broken">{t('politics.law.locked')}</span>}
      </div>
      <p className="muted small">
        {t(`politics.law.${law.key}.${law.stanceKey}`)} · {t('politics.law.cost', { pp: num(law.costPp) })}
        {stanceDef && (
          <>
            {' '}
            · {t('politics.law.effect.stability', { value: signedPct(pct, stanceDef.stabilityPerMonthBps) })} ·{' '}
            {t('politics.law.effect.warSupport', { value: signedPct(pct, stanceDef.warSupportPerMonthBps) })}
          </>
        )}
      </p>
      <div className="law-controls">
        <label className="field">
          <span>{t('politics.law.stance')}</span>
          <select
            data-testid={`law-stance-${law.law}`}
            value={stance}
            disabled={!law.unlocked}
            onChange={(e) => setStance(Number(e.target.value))}
          >
            {(def?.stances ?? []).map((s) => (
              <option key={s.stance} value={s.stance}>
                {t(`politics.law.${law.key}.${s.key}`)}
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          className="btn small"
          data-testid={`law-change-${law.law}`}
          disabled={changeDisabled || stance === law.stance}
          onClick={() =>
            void store.submit({
              action: 'changeLaw',
              country: countrySlot,
              law: law.law,
              stance,
            })
          }
        >
          {t('politics.law.change')}
        </button>
        {cooldownActive && law.cooldownUntil !== null && (
          <span className="muted small">
            {t('politics.law.cooldown', { tick: law.cooldownUntil })}
          </span>
        )}
      </div>
    </article>
  );
}

export function PoliticsPanel({ state, store }: { state: MirrorState; store: MirrorStore }) {
  const { t, num, pct } = useI18n();
  const projection = state.projection;
  const [archetype, setArchetype] = useState('1');
  if (!projection) return null;
  const country = projection.countries.find((c) => c.slot === state.selected);
  if (!country) return null;
  const ready = state.status === 'ready';
  const constants = projection.constants;
  const factionDefs = projection.catalogs.factions;

  return (
    <section className="panel politics-panel" data-testid="politics-panel">
      <div className="panel-head">
        <h2>{t('politics.title')}</h2>
        <span className="muted small" data-testid="politics-country">
          {country.tag} — {t(`country.${country.tag}`)}
        </span>
      </div>
      <RejectionBanner state={state} panel="politics" />
      <p className="muted small">{t('politics.note')}</p>

      <div className="politics-summary" data-testid="ruling-party">
        <div className="stat">
          <span className="hud-label">{t('politics.ruling')}</span>
          <span className="stat-value">
            {t(`politics.sub.${country.subideologyKey}`)}
          </span>
        </div>
        <div className="stat">
          <span className="hud-label">{t('politics.ideology')}</span>
          <span className="stat-value">{t(`politics.group.${country.ideologyGroupKey}`)}</span>
        </div>
        <div className="stat">
          <span className="hud-label">{t('politics.powerRank', { rank: t(`powerRank.${country.powerRankKey}`) })}</span>
          <span className="stat-value">
            {t('politics.funding', { value: num(country.campaignFunding) })}
          </span>
        </div>
      </div>

      <h3>{t('politics.coalition')}</h3>
      <p className="coalition-line">
        <span
          className={`badge ${country.coalitionGoverns ? 'ok' : 'broken'}`}
          data-testid="coalition-status"
          data-governs={String(country.coalitionGoverns)}
        >
          {country.coalitionGoverns ? t('politics.governing') : t('politics.minority')}
        </span>{' '}
        <span className="muted small">
          {t('politics.seats')}: {pct(country.coalitionSeatsBps)}
        </span>
      </p>
      <ul className="plain-list party-list">
        {country.parties.map((p) => (
          <li key={p.slot} className="party-row" data-testid={`party-row-${p.slot}`}>
            <div className="party-info">
              <strong>
                {t('politics.party', { n: p.slot + 1 })} · {t(`politics.sub.${p.subideologyKey}`)}
              </strong>
              <span className="muted small">
                {t('politics.seats')}: {pct(p.seatsBps)} · {t('politics.distance', { value: pct(p.distanceBps) })}
                {p.inCoalition && p.slot !== 0 ? ` · ${t('politics.refund')}` : ''}
              </span>
            </div>
            {p.inCoalition ? (
              <div className="party-actions">
                <span className="muted small">{t('politics.inCoalition')}</span>
                {p.slot !== 0 && (
                  <button
                    type="button"
                    className="btn small"
                    data-testid={`party-dismiss-${p.slot}`}
                    disabled={!ready}
                    onClick={() =>
                      void store.submit({
                        action: 'dismissCoalition',
                        country: country.slot,
                        party: p.slot,
                      })
                    }
                  >
                    {t('politics.dismiss')}
                  </button>
                )}
              </div>
            ) : p.eligible ? (
              <button
                type="button"
                className="btn small"
                data-testid={`party-invite-${p.slot}`}
                disabled={!ready}
                onClick={() =>
                  void store.submit({
                    action: 'inviteCoalition',
                    country: country.slot,
                    party: p.slot,
                  })
                }
              >
                {t('politics.inviteCost', { pp: num(p.inviteCostPp) })}
              </button>
            ) : null}
          </li>
        ))}
      </ul>

      <h3>{t('politics.factions')}</h3>
      <p className="muted small">
        {t('politics.faction.seatCost', {
          pp: num(constants.factionSeatPpCost),
          slots: `${country.factions.length}/${constants.factionSlots}`,
        })}
      </p>
      {country.factions.length === 0 ? (
        <p className="muted small" data-testid="factions-none">
          {t('politics.factions.none')}
        </p>
      ) : (
        <ul className="plain-list">
          {country.factions.map((f) => (
            <li key={f.slot} className="faction-row" data-testid={`faction-row-${f.slot}`}>
              <strong>{t(`politics.faction.${f.key}`)}</strong>{' '}
              <span className="muted small">
                {t('politics.faction.opinion', { value: num(f.opinion) })} ·{' '}
                {t(`politics.tier.${f.tier}`)} · {t('politics.funding', { value: num(f.electionFunding) })}
              </span>{' '}
              <button
                type="button"
                className="btn small"
                data-testid={`faction-dismiss-${f.slot}`}
                disabled={!ready}
                onClick={() =>
                  void store.submit({
                    action: 'dismissFaction',
                    country: country.slot,
                    slot: f.slot,
                  })
                }
              >
                {t('politics.dismiss')}
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="button-row faction-seat-row">
        <label className="field">
          <span>{t('politics.faction.archetype')}</span>
          <select
            data-testid="faction-archetype"
            value={archetype}
            onChange={(e) => setArchetype(e.target.value)}
          >
            {factionDefs.map((f) => (
              <option key={f.id} value={String(f.id)}>
                {t(`politics.faction.${f.key}`)}
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          className="btn small"
          data-testid="faction-seat"
          disabled={!ready}
          onClick={() =>
            void store.submit({
              action: 'seatFaction',
              country: country.slot,
              archetype: Number(archetype),
            })
          }
        >
          {t('politics.faction.seat')}
        </button>
      </div>

      <h3>{t('politics.laws')}</h3>
      <div className="law-list">
        {country.laws.map((law) => (
          <LawRow
            key={law.law}
            law={law}
            def={projection.catalogs.laws.find((d) => d.law === law.law)}
            tick={projection.tick}
            ready={ready}
            countrySlot={country.slot}
            store={store}
          />
        ))}
      </div>
    </section>
  );
}
