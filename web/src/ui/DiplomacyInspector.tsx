// Map-connected diplomacy inspector: clicking a country on the map opens this panel without
// leaving the map. Actions submit real simulation commands; intelligence is gated by influence.

import { useMemo, useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { useUi, uiStore } from './uiState';
import { useWorldData } from '../map/useWorld';
import { activeCountry, activeSlotFor, hostileFront } from '../campaign/logic';
import { leaderFor } from '../campaign/roster';
import { Portrait } from './Portrait';
import { Flag } from './Flag';
import { Icon } from './icons';
import { TraitChips } from './CharacterInspector';

export function DiplomacyInspector() {
  const { t, pct, num, money } = useI18n();
  const { store, snap } = useCampaign();
  const ui = useUi();
  const world = useWorldData();
  const proj = snap.projection;
  const [tab, setTab] = useState<'overview' | 'actions' | 'intel'>('overview');
  const [motion, setMotion] = useState('2');

  const targetTag = ui.inspectedCountryTag ?? snap.state.activeTag;
  const active = proj ? activeCountry(snap.state, proj) : null;
  const wc = useMemo(() => world?.countries.find((c) => c.t === targetTag) ?? null, [world, targetTag]);
  if (!proj || !active) return <div className="dock-empty">{t('app.loading')}</div>;
  const target = proj.countries.find((c) => c.tag === targetTag) ?? null;
  const isSelf = targetTag === snap.state.activeTag;
  const activeSlot = activeSlotFor(snap.state, proj);
  const targetSlot = target?.slot ?? null;
  const targetMeta = proj.campaign?.catalog?.countries?.find((c) => c.tag === targetTag);
  const leader = leaderFor(targetTag, targetMeta);
  // Foreign nations show the shared front with the active power; inspecting your own nation
  // surfaces any live front it is fighting so its war status is never hidden.
  const ownFront = targetSlot !== null && targetSlot === activeSlot
    ? proj.fronts.find((f) => f.a === targetSlot || f.b === targetSlot) ?? null
    : null;
  const front = targetSlot !== null ? hostileFront(proj, activeSlot, targetSlot) ?? ownFront : null;

  const outgoing = targetSlot !== null ? proj.influenceEdges.filter((e) => e.owner === activeSlot && e.target === targetSlot) : [];
  const incoming = targetSlot !== null ? proj.influenceEdges.filter((e) => e.owner === targetSlot && e.target === activeSlot) : [];
  const shareBps = outgoing.reduce((s, e) => s + e.shareBps, 0);
  const reverseBps = incoming.reduce((s, e) => s + e.shareBps, 0);
  const sharedBlocs = targetSlot !== null ? proj.blocs.filter((b) => b.members.includes(activeSlot) && b.members.includes(targetSlot)).map((b) => b.tag) : [];
  const allianceStatus = front ? 'war' : sharedBlocs.length > 0 || (targetSlot !== null && proj.nato.members.includes(activeSlot) && proj.nato.members.includes(targetSlot)) ? 'allied' : targetSlot === null ? 'nonPlayable' : 'neutral';
  const influencePct = shareBps / 100;
  const intelConfidence = targetSlot === null || !target ? 20 : Math.min(100, 28 + shareBps / 40 + (target.powerRank <= 2 ? 10 : 0));
  const intelLevel = intelConfidence >= 66 ? 'high' : intelConfidence >= 40 ? 'medium' : 'low';
  const relationScore = Math.max(-100, Math.min(100, Math.round((sharedBlocs.length * 20 + influencePct * 0.9 - reverseBps / 200) + (front ? -55 : 0))));
  const canAct = targetSlot !== null && !isSelf && target !== null;
  const shareGate = Math.round(shareBps / 100);

  const run = (action: Record<string, string | number> & { action: string }, noticeKey: string) => {
    store.submitSim(action);
    store.notify(noticeKey, 'info');
  };

  return (
    <div className="diplo-panel" data-testid="diplomacy-inspector" data-country={targetTag}>
      <div className="diplo-head">
        <Flag tag={targetTag} size={26} />
        <div className="diplo-head-main">
          <span className="diplo-tag">{targetTag}</span>
          <strong>{target ? t(`country.${target.tag}`) : wc?.n ?? targetTag}</strong>
        </div>
        {isSelf && <span className="badge ok">{t('diplomacy.ownCountry')}</span>}
        {front && <span className="badge broken">{t('diplomacy.atWar')}</span>}
        {!front && targetSlot !== null && !isSelf && allianceStatus === 'allied' && <span className="badge ok">{t('diplomacy.allied')}</span>}
      </div>

      <div className="diplo-tabs segmented" role="tablist">
        {(['overview', 'actions', 'intel'] as const).map((k) => (
          <button key={k} type="button" role="tab" aria-selected={tab === k} className={`chip ${tab === k ? 'active' : ''}`} data-testid={`diplo-tab-${k}`} onClick={() => setTab(k)}>
            {t(`diplomacy.tab.${k}`)}
          </button>
        ))}
      </div>

      {tab === 'overview' && (
        <div className="diplo-body">
          <div className="diplo-leader-card">
            <Portrait character={leader} size={84} eager onClick={() => leader && uiStore.openCharacter(leader.id)} />
            <div className="diplo-leader-body">
              <span className="gov-eyebrow">{t('role.leader')}</span>
              <strong>{leader?.name ?? '—'}</strong>
              <span className="gov-title">{leader?.title ?? ''}</span>
              {leader && <TraitChips c={leader} state={snap.state} compact />}
              {target && <span className="diplo-ideology">{t(`politics.sub.${target.subideologyKey}`)}</span>}
            </div>
          </div>

          <div className="diplo-stats">
            <div><span>{t('diplomacy.alignment')}</span><b className={`align-${allianceStatus}`}>{t(`diplomacy.alignment.${allianceStatus}`)}</b></div>
            <div><span>{t('diplomacy.relations')}</span>
              <b>{targetSlot !== null ? `${relationScore > 0 ? '+' : ''}${relationScore}` : '—'}</b>
              <span className="diplo-rel-bar"><i style={{ left: `${50 + relationScore / 2}%` }} /></span>
            </div>
            <div><span>{t('diplomacy.influenceOver')}</span><b>{targetSlot !== null ? pct(shareBps) : '—'}</b></div>
            <div><span>{t('diplomacy.influenceOf')}</span><b>{targetSlot !== null ? pct(reverseBps) : '—'}</b></div>
            <div><span>{t('diplomacy.blocs')}</span><b>{targetSlot !== null ? (proj.blocs.filter((b) => b.members.includes(targetSlot)).map((b) => b.tag).join(', ') || t('bloc.none')) : (wc?.continent ?? '—')}</b></div>
            <div><span>{t('diplomacy.natoStatus')}</span><b>{target ? t(`diplomacy.nato.status.${target.natoStatusKey}`) : '—'}</b></div>
            <div><span>{t('diplomacy.subjectStatus')}</span><b>{target ? t(`subject.${target.subjectTierKey}`) : '—'}</b></div>
            <div><span>{t('diplomacy.unStatus')}</span><b>{target ? (target.unScSeat > 0 ? t('diplomacy.unScMember') : target.unMember ? t('diplomacy.unMember') : t('diplomacy.unNone')) : '—'}</b></div>
          </div>

          {target && (
            <div className="diplo-country-grid">
              <div><span>{t('hud.stability')}</span><b>{pct(target.stabilityBps)}</b></div>
              <div><span>{t('hud.warSupport')}</span><b>{pct(target.warSupportBps)}</b></div>
              <div><span>{t('hud.debtRatio')}</span><b>{pct(target.debtRatioBps)}</b></div>
              <div><span>{t('hud.inflation')}</span><b>{pct(target.inflationAnnualBps)}</b></div>
              <div><span>{t('hud.treasury')}</span><b>{money(target.treasury, true)}</b></div>
              <div><span>{t('hud.debt')}</span><b>{money(target.debt, true)}</b></div>
              <div><span>{t('diplomacy.knownStrength')}</span><b>{intelLevel === 'low' ? t('diplomacy.estimate', { value: Math.round(target.stabilityBps / 100) }) : t('diplomacy.strengthValue', { value: Math.round(target.warSupportBps / 100) })}</b></div>
              <div><span>{t('diplomacy.intelConfidence')}</span><b>{t(`diplomacy.confidence.${intelLevel}`)}</b></div>
            </div>
          )}

          {front && (
            <div className="diplo-war-line">
              <Icon name="war" size={14} />
              <span>{t('diplomacy.frontLine', { a: t(`country.${proj.countries.find((c) => c.slot === front.a)?.tag ?? ''}`), b: t(`country.${proj.countries.find((c) => c.slot === front.b)?.tag ?? ''}`) })}</span>
              <button type="button" className="btn small" onClick={() => uiStore.openBattle(true)}>{t('battle.open')}</button>
            </div>
          )}

          {!target && wc && (
            <div className="diplo-country-grid">
              <div><span>{t('map.tooltip.population')}</span><b>{num(wc.p)}</b></div>
              <div><span>{t('map.tooltip.gdp')}</span><b>${num(wc.g)}M</b></div>
              <div><span>{t('diplomacy.continent')}</span><b>{wc.continent}</b></div>
              <div><span>{t('diplomacy.subregion')}</span><b>{wc.subregion}</b></div>
            </div>
          )}
          {!target && (
            <p className="diplo-note"><Icon name="info" size={12} /> {t('diplomacy.nonPlayableNote')}</p>
          )}

          <div className="diplo-foot-actions">
            <button type="button" className="btn small" onClick={() => uiStore.focusMap((wc?.l[0] ?? 1024) / 10, (wc?.l[1] ?? 512) / 10, 3.4)}>
              <Icon name="mapPin" size={13} /> {t('diplomacy.focusMap')}
            </button>
            {!isSelf && targetSlot !== null && (
              <button type="button" className="btn small" onClick={() => store.setMode('attack')}>
                <Icon name="war" size={13} /> {t('diplomacy.planOffensive')}
              </button>
            )}
          </div>
        </div>
      )}

      {tab === 'actions' && (
        <div className="diplo-body">
          {!canAct && (
            <p className="diplo-note"><Icon name="lock" size={12} /> {isSelf ? t('diplomacy.ownActionsNote') : t('diplomacy.nonPlayableNote')}</p>
          )}
          {canAct && (
            <>
              <div className="diplo-action-grid">
                <button type="button" className="diplo-action" disabled={active.pp < proj.constants.manualSpreadPpCost || (target?.lastSpreadTick !== null && target?.lastSpreadTick !== undefined && target.lastSpreadTick + proj.constants.manualSpreadCooldownDays > snap.tick)}
                  data-testid="diplo-spread"
                  onClick={() => run({ action: 'spreadInfluence', from: activeSlot, to: targetSlot! }, 'diplomacy.sent.spread')}
                  title={t('diplomacy.action.spreadHint', { pp: proj.constants.manualSpreadPpCost })}>
                  <Icon name="diplomacy" size={15} />
                  <span><b>{t('diplomacy.action.spread')}</b><small>{t('diplomacy.action.spreadCost', { pp: proj.constants.manualSpreadPpCost })}</small></span>
                </button>
                <button type="button" className="diplo-action" disabled={shareBps < proj.constants.reduceAutonomyGateBps}
                  data-testid="diplo-reduce-autonomy"
                  onClick={() => run({ action: 'reduceAutonomy', from: activeSlot, to: targetSlot! }, 'diplomacy.sent.reduceAutonomy')}>
                  <Icon name="shield" size={15} />
                  <span><b>{t('diplomacy.action.reduceAutonomy')}</b><small>{t('diplomacy.action.gate', { pct: pct(proj.constants.reduceAutonomyGateBps) })}</small></span>
                </button>
                <button type="button" className="diplo-action" disabled={shareBps < proj.constants.satelliteGateBps}
                  data-testid="diplo-make-satellite"
                  onClick={() => run({ action: 'makeSatellite', from: activeSlot, to: targetSlot! }, 'diplomacy.sent.satellite')}>
                  <Icon name="globe" size={15} />
                  <span><b>{t('diplomacy.action.makeSatellite')}</b><small>{t('diplomacy.action.gate', { pct: pct(proj.constants.satelliteGateBps) })}</small></span>
                </button>
                <button type="button" className="diplo-action danger" disabled={shareBps < proj.constants.coupGateBps}
                  data-testid="diplo-coup"
                  onClick={() => run({ action: 'attemptCoup', from: activeSlot, to: targetSlot! }, 'diplomacy.sent.coup')}>
                  <Icon name="crisis" size={15} />
                  <span><b>{t('diplomacy.action.coup')}</b><small>{t('diplomacy.action.gate', { pct: pct(proj.constants.coupGateBps) })}</small></span>
                </button>
                <button type="button" className="diplo-action" disabled={front !== null || target?.natoStatus !== 0}
                  data-testid="diplo-nato-apply"
                  onClick={() => run({ action: 'natoApply', country: activeSlot }, 'diplomacy.sent.natoApply')}
                  title={t('diplomacy.action.natoHint')}>
                  <Icon name="shield" size={15} />
                  <span><b>{t('diplomacy.action.natoApply')}</b><small>{t('diplomacy.action.natoCost', { pp: proj.constants.natoApplyPpCost })}</small></span>
                </button>
                {front ? (
                  <>
                    <button type="button" className="diplo-action danger" data-testid="diplo-war-orders" onClick={() => { store.setMode('attack'); store.notify('order.pickTarget', 'info'); }}>
                      <Icon name="war" size={15} />
                      <span><b>{t('diplomacy.action.offensiveOrders')}</b><small>{t('diplomacy.action.offensiveHint')}</small></span>
                    </button>
                    <button type="button" className="diplo-action" disabled data-testid="diplo-peace" title={t('diplomacy.action.peaceUnavailable')}>
                      <Icon name="diplomacy" size={15} />
                      <span><b>{t('diplomacy.action.peace')}</b><small>{t('diplomacy.action.peaceUnavailable')}</small></span>
                    </button>
                  </>
                ) : (
                  <button type="button" className="diplo-action danger" disabled data-testid="diplo-declare-war" title={t('diplomacy.action.warUnavailable')}>
                    <Icon name="crisis" size={15} />
                    <span><b>{t('diplomacy.action.declareWar')}</b><small>{t('diplomacy.action.warUnavailable')}</small></span>
                  </button>
                )}
              </div>

              {front && (
                <div className="diplo-war-buttons">
                  <span className="muted small">{t('diplomacy.frontPosture')}</span>
                  {[0, 1, 2, 3, 4].map((p) => (
                    <button key={p} type="button" className={`chip ${front.posture === p ? 'active' : ''}`} data-testid={`diplo-posture-${p}`}
                      onClick={() => run({ action: 'setFrontPosture', front: front.slot, posture: p }, 'diplomacy.sent.posture')}>
                      {t(`posture.${['hold', 'push', 'encircle', 'withdraw', 'reinforce'][p]}`)}
                    </button>
                  ))}
                </div>
              )}

              <div className="diplo-un-box">
                <h3>{t('diplomacy.unQuick')}</h3>
                <div className="diplo-un-row">
                  <select aria-label={t('diplomacy.un.motion')} value={motion} onChange={(e) => setMotion(e.target.value)} data-testid="diplo-un-motion">
                    {proj.catalogs.unMotions.map((m) => (
                      <option key={m.motion} value={m.motion}>{t(`diplomacy.motion.${m.key}`)}</option>
                    ))}
                  </select>
                  <button type="button" className="btn small" data-testid="diplo-un-propose"
                    disabled={!active.unMember || active.pp < 15}
                    onClick={() => run({ action: 'proposeUn', country: activeSlot, motion: Number(motion), target: targetSlot!, rateBps: Math.max(proj.constants.unBudgetRateMinBps, Math.min(proj.constants.unBudgetRateMaxBps, proj.un.budgetRateBps)) }, 'diplomacy.sent.un')}>
                    {t('diplomacy.un.propose')}
                  </button>
                </div>
                <p className="muted small">{t('diplomacy.action.gateShare', { pct: `${shareGate}%` })}</p>
              </div>
              <p className="diplo-note"><Icon name="info" size={12} /> {t('diplomacy.actionsNote')}</p>
            </>
          )}
        </div>
      )}

      {tab === 'intel' && (
        <div className="diplo-body">
          <div className="intel-card">
            <div className="intel-head"><Icon name="gauge" size={14} /><span>{t('diplomacy.intel.title')}</span><b>{t(`diplomacy.confidence.${intelLevel}`)}</b></div>
            <div className="intel-meter"><i style={{ width: `${intelConfidence}%` }} /></div>
            <p className="muted small">{t('diplomacy.intel.note')}</p>
          </div>
          {target ? (
            <ul className="intel-list">
              <li><span>{t('diplomacy.intel.knownForces')}</span><b>{intelLevel === 'low' ? t('diplomacy.confidence.low') : t('diplomacy.strengthValue', { value: Math.round(target.warSupportBps / 100) })}</b></li>
              <li><span>{t('diplomacy.intel.debt')}</span><b>{pct(target.debtRatioBps)}</b></li>
              <li><span>{t('diplomacy.intel.inflation')}</span><b>{pct(target.inflationAnnualBps)}</b></li>
              <li><span>{t('diplomacy.intel.unrest')}</span><b>{pct(10_000 - target.stabilityBps)}</b></li>
              <li><span>{t('diplomacy.intel.alliance')}</span><b>{t(`nato.${target.natoStatusKey}`)}</b></li>
              <li><span>{t('diplomacy.intel.nuclear')}</span><b>{target.nuclearDeterrence > 0 ? num(target.nuclearDeterrence) : t('diplomacy.intel.none')}</b></li>
              <li><span>{t('diplomacy.intel.influence')}</span><b>{pct(reverseBps)} {t('diplomacy.intel.inbound')}</b></li>
            </ul>
          ) : (
            <p className="diplo-note"><Icon name="lock" size={12} /> {t('diplomacy.nonPlayableNote')}</p>
          )}
          <p className="diplo-note"><Icon name="info" size={12} /> {t('diplomacy.intel.fog')}</p>
        </div>
      )}
    </div>
  );
}
