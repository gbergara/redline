// Detailed battle inspector: a spacious modal reading live front, readiness, supply, terrain and
// field-force data from the simulation projection. The projected advantage and factor breakdown
// come from campaign/battle.ts and never invent casualties, weather or air modifiers that the
// slice does not simulate.
import { useEffect, useMemo, useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { activeSlotFor } from '../campaign/logic';
import { battleAssessment, factorValues } from '../campaign/battle';
import { UNIT_LABEL_KEYS } from '../campaign/model';
import { uiStore, useUi } from './uiState';
import { Flag } from './Flag';
import { Portrait } from './Portrait';
import { Icon } from './icons';
import { InfoTip } from './InfoTip';
import { sound } from '../audio/sound';

const POSTURE_NAMES = ['hold', 'push', 'encircle', 'withdraw', 'reinforce'] as const;

export function BattleInspector() {
  const ui = useUi();
  const { t, pct, num } = useI18n();
  const { store, snap } = useCampaign();
  useEffect(() => {
    if (!ui.battleOpen) return undefined;
    try { window.localStorage.setItem('redline.battle.seen', '1'); } catch { /* ignore */ }
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape' && !document.querySelector('.infotip.open')) { ev.preventDefault(); uiStore.openBattle(false); }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [ui.battleOpen]);
  const proj = snap.projection;
  const front = proj?.fronts[0];
  const activeSlot = proj ? activeSlotFor(snap.state, proj) : null;
  const assessment = useMemo(() => (proj && front ? battleAssessment(proj, front, activeSlot) : null), [proj, front, activeSlot]);
  const [pendingPosture, setPendingPosture] = useState<number | null>(null);
  useEffect(() => { if (pendingPosture !== null && front?.posture === pendingPosture) setPendingPosture(null); }, [front?.posture, pendingPosture]);
  useEffect(() => { if (!ui.battleOpen) setPendingPosture(null); }, [ui.battleOpen]);
  if (!ui.battleOpen || !proj || !front || !assessment) return null;
  const a = assessment;
  const setPosture = (p: number) => {
    sound.play('order');
    setPendingPosture(p);
    void store.submitSim({ action: 'setFrontPosture', front: front.slot, posture: p }).then((res) => { if (!res.ok) setPendingPosture(null); });
  };
  const sideUnits = (units: typeof a.unitsA) => {
    if (units.length === 0) return null;
    const avg = (fn: (u: (typeof units)[number]) => number) => Math.round(units.reduce((n, u) => n + fn(u), 0) / units.length);
    return { strength: avg((u) => u.strength), org: avg((u) => u.organization), supply: avg((u) => u.supply), experience: avg((u) => u.experience) };
  };
  const unitStatsA = sideUnits(a.unitsA);
  const unitStatsB = sideUnits(a.unitsB);
  const playerIsAttacker = a.perspective !== 'defender';
  const trendKey = a.trend > 0 ? 'battle.trend.improving' : a.trend < 0 ? 'battle.trend.worsening' : 'battle.trend.steady';
  const ratingKey = `battle.rating.${a.rating}`;
  const reasonLead = a.leadFactor;
  const leadVals = factorValues(reasonLead);
  const unitName = (kind: string, nameKey: string) => t(UNIT_LABEL_KEYS[kind as keyof typeof UNIT_LABEL_KEYS] ?? nameKey);
  const factorLabel = (id: string) => t(`battle.factor.${id}`);
  const factorHelp: Record<string, string> = {
    strength: t('battle.factorHelp.strength'),
    supply: t('battle.factorHelp.supply'),
    readiness: t('battle.factorHelp.readiness'),
    posture: t('battle.factorHelp.posture'),
    reserves: t('battle.factorHelp.reserves'),
  };
  const guidance: Array<{ key: string; text: string; actionKey: string; onClick: () => void }> = [];
  if (a.advantage < 55) {
    guidance.push({ key: 'supply', text: t('battle.guide.supply'), actionKey: 'battle.guide.openLogistics', onClick: () => { uiStore.openBattle(false); uiStore.openMilitary('logistics'); } });
    if (playerIsAttacker) guidance.push({ key: 'posture', text: t('battle.guide.posture'), actionKey: 'battle.guide.setPush', onClick: () => setPosture(1) });
  } else {
    guidance.push({ key: 'exploit', text: t('battle.guide.exploit'), actionKey: 'battle.guide.openProduction', onClick: () => { uiStore.openBattle(false); uiStore.openMilitary('production'); } });
  }
  if (a.readinessFormationA < 85 || a.readinessFormationB < 85) guidance.push({ key: 'readiness', text: t('battle.guide.readiness'), actionKey: 'battle.guide.openLogistics', onClick: () => { uiStore.openBattle(false); uiStore.openMilitary('logistics'); } });
  if (guidance.length < 3) guidance.push({ key: 'map', text: t('battle.guide.locate'), actionKey: 'battle.guide.locate', onClick: () => { uiStore.openBattle(false); uiStore.focusMap(1107, 176, 4.4); } });

  const sidePanel = (side: 'attacker' | 'defender') => {
    const isA = side === 'attacker';
    const tag = isA ? a.tagA : a.tagB;
    const cmd = isA ? a.commanderA : a.commanderB;
    const strength = isA ? front.strengthA : front.strengthB;
    const supply = isA ? front.supplyA : front.supplyB;
    const network = isA ? front.networkSupplyA : front.networkSupplyB;
    const stateSupply = isA ? front.stateSupplyA : front.stateSupplyB;
    const reserves = isA ? front.reservesA : front.reservesB;
    const ready = isA ? a.readinessA : a.readinessB;
    const formations = isA ? a.formationsA : a.formationsB;
    const equipped = isA ? a.equippedA : a.equippedB;
    const avgReady = isA ? a.readinessFormationA : a.readinessFormationB;
    const air = isA ? a.airPowerA : a.airPowerB;
    const pressure = isA ? a.attritionPressureA : a.attritionPressureB;
    const divisions = isA ? a.divisionsA : a.divisionsB;
    const units = isA ? a.unitsA : a.unitsB;
    const unitStats = isA ? unitStatsA : unitStatsB;
    const terrain = isA ? a.stateA : a.stateB;
    const sideClass = side === 'attacker' ? 'attacker' : 'defender';
    return (
      <section className={`battle-side battle-side-card side-${sideClass}`} data-testid={`battle-side-${sideClass}`}>
        <div className="battle-side-head">
          <Flag tag={tag} size={22} />
          <strong>{t(`country.${tag}`)}</strong>
          <span className={`badge ${sideClass === 'attacker' ? 'broken' : 'ok'}`}>{t(`battle.${sideClass}`)}</span>
        </div>
        <div className="battle-commander">
          <Portrait character={cmd} size={56} onClick={() => cmd && uiStore.openCharacter(cmd.id)} />
          <span>
            <small>{t('battle.commander')}</small>
            <b>{cmd?.name ?? '—'}</b>
            <em>{cmd ? `${t(`role.${cmd.role}`)} · ${t('military.commandScore')} ${cmd.stats.mil}/10` : t('military.unassigned')}</em>
          </span>
        </div>
        <div className="battle-stat-grid">
          <div>
            <span>{t('battle.strength')} <InfoTip title={t('battle.tip.strength.title')} body={t('battle.tip.strength.body')} formula={t('battle.tip.strength.formula')} improve={t('battle.tip.strength.improve')} testId={`tip-${sideClass}-strength`} /></span>
            <b data-testid={`battle-${sideClass}-strength`}>{pct(strength)}</b>
            <div className="battle-meter"><i style={{ width: `${Math.max(2, strength / 100)}%` }} /></div>
          </div>
          <div>
            <span>{t('battle.organization')} <InfoTip title={t('battle.tip.org.title')} body={t('battle.tip.org.body')} improve={t('battle.tip.org.improve')} testId={`tip-${sideClass}-org`} /></span>
            <b>{unitStats ? `${unitStats.org}%` : pct(supply)}</b>
            <div className="battle-meter"><i style={{ width: `${unitStats ? unitStats.org : Math.round(supply / 100)}%` }} /></div>
          </div>
          <div>
            <span>{t('battle.readiness')} <InfoTip title={t('battle.tip.readiness.title')} body={t('battle.tip.readiness.body')} formula={t('battle.tip.readiness.formula')} improve={t('battle.tip.readiness.improve')} testId={`tip-${sideClass}-readiness`} /></span>
            <b>{pct(ready)}</b>
            <div className="battle-meter"><i style={{ width: `${Math.round(ready / 100)}%` }} /></div>
          </div>
          <div>
            <span>{t('front.supply')} <InfoTip title={t('battle.tip.supply.title')} body={t('battle.tip.supply.body')} formula={t('battle.tip.supply.formula')} improve={t('battle.tip.supply.improve')} testId={`tip-${sideClass}-supply`} /></span>
            <b>{pct(supply)}</b>
            <div className="battle-meter"><i style={{ width: `${Math.round(supply / 100)}%` }} /></div>
          </div>
          <div>
            <span>{t('battle.reserves')} <InfoTip title={t('battle.tip.reserves.title')} body={t('battle.tip.reserves.body')} improve={t('battle.tip.reserves.improve')} testId={`tip-${sideClass}-reserves`} /></span>
            <b>{num(reserves)}</b>
          </div>
          <div>
            <span>{t('battle.supplyNetwork')}</span>
            <b>{pct(network)}</b>
          </div>
          <div>
            <span>{t('battle.stateSupply')}</span>
            <b>{pct(stateSupply)}</b>
          </div>
          <div>
            <span>{t('battle.terrain')}</span>
            <b>{t(`battle.terrain.${terrain?.terrain ?? 0}`)}</b>
          </div>
          <div>
            <span>{t('battle.divisions')}</span>
            <b>{num(divisions)} · {formations} {t('battle.formations')}</b>
          </div>
          <div>
            <span>{t('battle.equipment')}</span>
            <b>{t('battle.equippedLine', { equipped, total: formations })} · {avgReady}%</b>
          </div>
          <div>
            <span>{t('battle.airPower')}</span>
            <b>{num(air)}</b>
          </div>
          <div>
            <span>{t('battle.attritionPressure')} <InfoTip title={t('battle.tip.attrition.title')} body={t('battle.tip.attrition.body')} formula={t('battle.tip.attrition.formula')} testId={`tip-${sideClass}-attrition`} /></span>
            <b>{pressure.toFixed(2)}% / {t('time.day')}</b>
          </div>
        </div>
        {units.length > 0 && (
          <div className="battle-units">
            <span className="battle-subhead">{t('battle.fieldDivisions')}</span>
            <ul>
              {units.slice(0, 6).map((u) => (
                <li key={u.id} data-testid={`battle-unit-${u.id}`}>
                  <span className="battle-unit-kind">{unitName(u.kind, u.nameKey)}</span>
                  <span className="battle-unit-bars">
                    <span className="battle-unit-bar"><i style={{ width: `${u.strength}%` }} /></span>
                    <span className="battle-unit-bar supply"><i style={{ width: `${u.supply}%` }} /></span>
                  </span>
                  <em>{u.strength}% / {u.supply}%</em>
                </li>
              ))}
            </ul>
          </div>
        )}
      </section>
    );
  };

  return (
    <div className="battle-modal-backdrop" data-testid="battle-inspector-backdrop" onPointerDown={(e) => { if (e.target === e.currentTarget) uiStore.openBattle(false); }}>
      <section
        className={`battle-inspector battle-inspector-modal tone-${a.rating}`}
        data-testid="battle-inspector"
        data-front={front.slot}
        data-advantage={a.advantage}
        data-rating={a.rating}
        data-trend={a.trend}
        data-perspective={a.perspective}
        role="dialog"
        aria-modal="true"
        aria-label={t('battle.title', { a: t(`country.${a.tagA}`), b: t(`country.${a.tagB}`) })}
      >
        <header className="battle-head">
          <div className="battle-head-title">
            <span className="battle-eyebrow">{t('battle.eyebrow')} · {t('battle.perspective.' + a.perspective)}</span>
            <h3>{t('battle.title', { a: t(`country.${a.tagA}`), b: t(`country.${a.tagB}`) })}</h3>
            <p className="muted small">{t('battle.modalSub')}</p>
          </div>
          <div className="battle-head-adv">
            <div className={`battle-adv-dial ${a.rating}`} data-testid="battle-advantage">
              <span className="battle-adv-value">{a.advantage}</span>
              <small>/100</small>
            </div>
            <div className="battle-adv-copy">
              <strong>{t(ratingKey)}</strong>
              <span className={`battle-trend trend-${a.trend}`} data-testid="battle-trend">{a.trend > 0 ? '▲' : a.trend < 0 ? '▼' : '–'} {t(trendKey)}</span>
              <InfoTip title={t('battle.tip.advantage.title')} body={t('battle.tip.advantage.body')} formula={t('battle.tip.advantage.formula')} improve={t('battle.tip.advantage.improve')} testId="tip-advantage" placement="bottom" />
            </div>
          </div>
          <button type="button" className="btn small battle-close" data-testid="battle-close" aria-label={t('common.close')} onClick={() => uiStore.openBattle(false)}>
            <Icon name="close" size={15} />
          </button>
        </header>
        <div className="battle-modal-body">
          <div className="battle-sides battle-sides-cols">
            {sidePanel('attacker')}
            {sidePanel('defender')}
          </div>
          <div className="battle-analysis">
            <section className="battle-panel">
              <div className="battle-panel-head">
                <h4>{t('battle.why.title')}</h4>
                <span className={`badge ${a.rating === 'winning' ? 'ok' : a.rating === 'contested' ? 'partial' : 'broken'}`}>{t(ratingKey)}</span>
              </div>
              <p className="battle-why-line" data-testid="battle-why">
                {reasonLead.favours === 'even'
                  ? t('battle.why.even', { factor: factorLabel(reasonLead.id), a: leadVals.a, b: leadVals.b })
                  : t('battle.why.summary', { factor: factorLabel(reasonLead.id), side: t(reasonLead.favours === 'attacker' ? 'battle.attacker' : 'battle.defender'), a: leadVals.a, b: leadVals.b })}
              </p>
              <div className="battle-factors" data-testid="battle-factors">
                {a.factors.map((f) => {
                  const fv = factorValues(f);
                  const total = Math.max(1, Math.abs(f.a) + Math.abs(f.b));
                  const share = Math.round((Math.abs(f.a) / total) * 100);
                  return (
                    <div key={f.id} className={`battle-factor ${f.favours}`} data-testid={`battle-factor-${f.id}`}>
                      <div className="battle-factor-head">
                        <span>{factorLabel(f.id)} <InfoTip title={factorLabel(f.id)} body={factorHelp[f.id] ?? ''} testId={`tip-factor-${f.id}`} /></span>
                        <b>{fv.a} <small>vs</small> {fv.b}</b>
                      </div>
                      <div className="battle-factor-bar" aria-hidden="true"><i className="att" style={{ width: `${Math.max(4, share)}%` }} /><i className="def" style={{ width: `${Math.max(4, 100 - share)}%` }} /></div>
                      <span className="battle-factor-side">{t(f.favours === 'attacker' ? 'battle.factorFavoursAttacker' : f.favours === 'defender' ? 'battle.factorFavoursDefender' : 'battle.factorEven')}</span>
                    </div>
                  );
                })}
              </div>
              <p className="battle-formula-note"><Icon name="info" size={12} /> {t('battle.formulaNote')}</p>
            </section>

            <section className="battle-panel">
              <div className="battle-panel-head"><h4>{t('battle.postureOrders')}</h4><span className="muted small">{t('battle.postureHint')}</span></div>
              <div className="battle-postures" role="group" aria-label={t('battle.postureOrders')}>
                {POSTURE_NAMES.map((name, p) => (
                  <button key={name} type="button" className={`chip battle-posture-chip ${front.posture === p ? 'active' : ''} ${pendingPosture === p && front.posture !== p ? 'pending' : ''}`} aria-pressed={front.posture === p} data-testid={`battle-posture-${p}`} onClick={() => setPosture(p)} title={t(`battle.postureHelp.${name}`)}>
                    <b>{t(`posture.${name}`)}</b>
                    <small>{t(`battle.postureHelp.${name}`)}</small>
                  </button>
                ))}
              </div>
              {pendingPosture !== null && front.posture !== pendingPosture && (
                <p className="battle-posture-pending" data-testid="battle-posture-pending">
                  {t('battle.posturePending', { posture: t(`posture.${POSTURE_NAMES[pendingPosture] ?? 'hold'}`) })}
                </p>
              )}
              <div className="battle-conditions">
                <div><span>{t('battle.entrenchment')}</span><b>{t(front.posture === 0 ? 'battle.entrenchment.fortified' : 'battle.entrenchment.moving')}</b></div>
                <div><span>{t('battle.weather')}</span><b>{t('battle.notModeled')}</b></div>
                <div><span>{t('battle.airSupport')}</span><b>{t('battle.airNote')}</b></div>
                <div><span>{t('battle.casualties')}</span><b>{t('battle.casualtiesNote')}</b></div>
              </div>
            </section>

            <section className="battle-panel battle-guidance">
              <div className="battle-panel-head"><h4>{t('battle.guide.title')}</h4><span className="muted small">{t('battle.guide.sub')}</span></div>
              <ul>
                {guidance.slice(0, 3).map((g) => (
                  <li key={g.key} data-testid={`battle-guide-${g.key}`}>
                    <span>{g.text}</span>
                    <button type="button" className="btn small" onClick={g.onClick}>{t(g.actionKey)}</button>
                  </li>
                ))}
              </ul>
              <p className="battle-note"><Icon name="info" size={12} /> {t('battle.noteDetailed')}</p>
            </section>
          </div>
        </div>
      </section>
    </div>
  );
}
