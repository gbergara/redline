import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import type { MirrorStore, MirrorState } from '../sim/mirror';
import type { LawDef, LawStateProjection } from '../sim/types';
import { RejectionBanner } from './RejectionBanner';
import { getCharacter, roleCharacter } from '../campaign/roster';
import { Flag } from './Flag';
import { Portrait } from './Portrait';
import { Icon } from './icons';
import { uiStore } from './uiState';
import { useCampaign } from '../campaign/CampaignContext';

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

export function PoliticsPanel({ state, store, wide = false }: { state: MirrorState; store: MirrorStore; wide?: boolean }) {
  const { t, num, pct, date, money } = useI18n();
  const { store: campStore } = useCampaign();
  const projection = state.projection;
  const [archetype, setArchetype] = useState('1');
  const [rallyBusy, setRallyBusy] = useState(false);
  const [rallyMsg, setRallyMsg] = useState<{ key: string; ok: boolean; vars?: Record<string, string> } | null>(null);
  if (!projection) return null;
  const country = projection.countries.find((c) => c.slot === state.selected);
  if (!country) return null;
  const ready = state.status === 'ready';
  const constants = projection.constants;
  const factionDefs = projection.catalogs.factions;
  const meta = projection.campaign?.catalog?.countries?.find((c) => c.tag === country.tag);
  const leader = roleCharacter(country.tag, 'leader');
  const partyKey = meta?.government?.partyKey;
  const rulingPartyLabel = partyKey ? t(partyKey) : t(`politics.sub.${country.subideologyKey}`);
  const appointments = projection.campaign?.appointments?.[country.tag] ?? {};
  const politics = projection.campaign?.countries?.[country.tag]?.politics;
  const tick = projection.tick ?? 0;
  const cabinetRoles = ['finance', 'foreign', 'defence', 'general'] as const;
  const holdRally = async () => {
    if (rallyBusy) return;
    setRallyBusy(true);
    setRallyMsg(null);
    const ack = await campStore.systemCommand('hold_rally', { tag: country.tag });
    setRallyBusy(false);
    setRallyMsg(ack.ok
      ? { key: 'politics.rallyDone', ok: true, vars: { value: pct(politics?.rallyApprovalBps ?? 350) } }
      : { key: `sys.error.${ack.code ?? 'reject.unknown'}`, ok: false });
  };

  return (
    <section className={`panel politics-panel ${wide ? 'wide' : ''}`} data-testid="politics-panel">
      <div className="panel-head">
        <h2>{t('politics.title')}</h2>
        <span className="muted small" data-testid="politics-country">
          {country.tag} — {t(`country.${country.tag}`)}
        </span>
        {!wide && (
          <button type="button" className="btn small ghost econ-expand" data-testid="politics-expand" onClick={() => uiStore.openNational('politics')}>
            <Icon name="layers" size={12} /> {t('national.openShort')}
          </button>
        )}
      </div>
      <RejectionBanner state={state} panel="politics" />
      <p className="muted small">{t('politics.note')}</p>

      <div className="politics-leader-card" data-testid="politics-leader">
        {leader && (
          <Portrait character={leader} size={66} eager onClick={() => uiStore.openCharacter(leader.id)} title={leader.name} />
        )}
        <div className="politics-leader-meta">
          <span className="hud-label">{t('landing.leaderLabel')}</span>
          <strong>{leader?.name ?? '—'}</strong>
          <small>{leader?.title ?? ''}{meta?.government.termEnd ? ` · ${t('politics.termEnd', { date: meta.government.termEnd })}` : ''}</small>
          <span className="politics-party-line"><Flag tag={country.tag} size={14} /> {rulingPartyLabel}</span>
        </div>
      </div>

      <div className="politics-summary" data-testid="ruling-party">
        <div className="stat">
          <span className="hud-label">{t('politics.ruling')}</span>
          <span className="stat-value" data-testid="politics-ruling-name">{rulingPartyLabel}</span>
        </div>
        <div className="stat">
          <span className="hud-label">{t('politics.ideology')}</span>
          <span className="stat-value">{t(`politics.sub.${country.subideologyKey}`)}</span>
        </div>
        <div className="stat">
          <span className="hud-label">{t('politics.powerRank', { rank: t(`powerRank.${country.powerRankKey}`) })}</span>
          <span className="stat-value">
            {t('politics.funding', { value: num(country.campaignFunding) })}
          </span>
        </div>
      </div>

      <div className="politics-stat-grid">
        <div><small>{t('hud.stability')}</small><b>{pct(country.stabilityBps)}</b><i><em style={{ width: `${country.stabilityBps / 100}%` }} /></i></div>
        <div><small>{t('hud.warSupport')}</small><b>{pct(country.warSupportBps)}</b><i><em className="war" style={{ width: `${country.warSupportBps / 100}%` }} /></i></div>
        <div><small>{t('hud.pp')}</small><b>{num(country.pp)}</b></div>
        <div><small>{t('politics.corruption')}</small><b>{pct(country.corruptionBps)}</b><i><em className="corrupt" style={{ width: `${Math.min(100, country.corruptionBps / 100)}%` }} /></i></div>
        <div><small>{t('politics.coalitionSeats')}</small><b>{pct(country.coalitionSeatsBps)}</b></div>
        <div data-testid="politics-approval"><small>{t('politics.approval')}</small><b>{pct(politics?.approvalBps ?? 0)}</b><i><em style={{ width: `${(politics?.approvalBps ?? 0) / 100}%` }} /></i></div>
      </div>

      {politics && (
        <>
          <div className="politics-summary" data-testid="politics-election">
            <div className="stat">
              <span className="hud-label">{t('politics.nextElection')}</span>
              <span className="stat-value">{date(politics.nextElectionTick)}</span>
              <span className="muted small">{t('politics.electionDays', { days: Math.max(0, politics.nextElectionTick - tick) })}</span>
            </div>
            <div className="stat">
              <span className="hud-label">{t('politics.lastElection')}</span>
              <span className="stat-value">{politics.lastElectionOutcome ? t(`politics.electionOutcome.${politics.lastElectionOutcome}`) : t('politics.noElection')}</span>
              {politics.lastElectionTick !== null && (
                <span className="muted small">{date(politics.lastElectionTick)} · {pct(politics.lastElectionApprovalBps ?? 0)}</span>
              )}
            </div>
            <div className="stat">
              <span className="hud-label">{t('politics.holdRally', { cost: money(politics.rallyCostCents, true) })}</span>
              <button
                type="button"
                className="btn small"
                data-testid="politics-rally"
                disabled={!ready || rallyBusy || politics.rallyCooldownRemaining > 0}
                onClick={() => void holdRally()}
              >
                <Icon name="politics" size={12} /> {politics.rallyCooldownRemaining > 0 ? t('politics.rallyCooldown', { days: politics.rallyCooldownRemaining }) : t('politics.holdRally', { cost: money(politics.rallyCostCents, true) })}
              </button>
              {rallyMsg && (
                <span className={`muted small ${rallyMsg.ok ? 'ok-text' : 'bad-text'}`} data-testid="politics-rally-feedback" role="status">
                  {t(rallyMsg.key, rallyMsg.vars)}
                </span>
              )}
            </div>
          </div>
          <p className="muted small politics-election-note" data-testid="politics-election-note">{t('politics.electionNote')}</p>
        </>
      )}

      <h3>{t('politics.cabinet')}</h3>
      <div className="politics-cabinet-grid" data-testid="politics-cabinet">
        {cabinetRoles.map((role) => {
          const ch = getCharacter(appointments[role]);
          return (
            <button key={role} type="button" className="politics-minister-card" data-testid={`politics-minister-${role}`} disabled={!ch} onClick={() => ch && uiStore.openCharacter(ch.id)}>
              {ch ? <Portrait character={ch} size={40} /> : <span className="portrait portrait-empty" style={{ width: 40, height: 50 }}>◈</span>}
              <span>
                <small>{t(`role.${role}`)}</small>
                <strong>{ch?.name ?? t('politics.vacant')}</strong>
              </span>
            </button>
          );
        })}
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
                {meta?.parties?.[p.slot] ? t(meta.parties[p.slot].nameKey) : (p.slot === 0 && partyKey ? t(partyKey) : t('politics.party', { n: p.slot + 1 }))}
                {' '}· {t(`politics.sub.${p.subideologyKey}`)}
                {meta?.parties?.[p.slot] && (
                  <span className={`party-role-tag role-${meta.parties[p.slot].role}`}>{t(`politics.partyRole.${meta.parties[p.slot].role}`)}</span>
                )}
              </strong>
              <span className="muted small">
                {t('politics.seats')}: {pct(p.seatsBps)} · {t('politics.distance', { value: pct(p.distanceBps) })}
                {p.inCoalition && p.slot !== 0 ? ` · ${t('politics.refund')}` : ''}
              </span>
              <span className="party-seat-bar"><i style={{ width: `${p.seatsBps / 100}%` }} /></span>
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
      {meta?.parties && <p className="muted small politics-parties-note" data-testid="politics-parties-note">{t('politics.partiesHistorical')}</p>}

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
