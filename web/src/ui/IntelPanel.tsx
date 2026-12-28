// Intelligence & plans: national alerts, operational plans (activate/cancel) and event archive.

import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { activeCountry, activeSlotFor, armyReadiness, hostileFront, unitSupply } from '../campaign/logic';
import { uiStore } from './uiState';
import { HelpButton } from './HelpButton';
import { Flag } from './Flag';
import { Icon } from './icons';
import { eventTitle } from './EventCenter';
import { IntelAgencyBlock } from './SystemsIntel';
import type { OperationStatus } from '../campaign/types';

function statusBadgeKey(s: OperationStatus): { key: string; tone: string } {
  switch (s) {
    case 'active': return { key: 'operation.status.active', tone: 'partial' };
    case 'completed': return { key: 'operation.status.completed', tone: 'ok' };
    case 'cancelled': return { key: 'operation.status.cancelled', tone: 'broken' };
    default: return { key: 'operation.status.draft', tone: '' };
  }
}

/** Mirrors the engine's even distribution of armies along a plan axis (0-based point slot). */
function armyPointSlot(pointCount: number, index: number, total: number): number {
  if (pointCount <= 0) return 0;
  if (total <= 1 || pointCount <= 1) return pointCount - 1;
  return Math.floor((index * (pointCount - 1)) / (total - 1));
}

export function IntelPanel() {
  const { t, date, pct } = useI18n();
  const { store, snap } = useCampaign();
  const proj = snap.projection;
  if (!proj) return <div className="dock-empty">{t('app.loading')}</div>;
  const tag = snap.state.activeTag;
  const country = activeCountry(snap.state, proj);
  const activeSlot = activeSlotFor(snap.state, proj);
  const operations = Object.values(snap.state.operations).sort((a, b) => (b.createdTick - a.createdTick) || a.id.localeCompare(b.id));
  const ownArmies = Object.values(snap.state.armies).filter((a) => a.tag === tag);
  const events = [...snap.state.events].reverse().slice(0, 18);

  const alerts: Array<{ id: string; severity: 'bad' | 'warn' | 'info'; key: string; vars?: Record<string, string | number>; section?: 'government' | 'economy' | 'construction' | 'diplomacy'; actionKey: string }> = [];
  if (country.debtRatioBps >= proj.constants.restructuringGateBps) alerts.push({ id: 'debt', severity: 'bad', key: 'alert.debtGate', vars: { pct: pct(country.debtRatioBps) }, section: 'economy', actionKey: 'alert.openEconomy' });
  else if (country.debtRatioBps >= 6000) alerts.push({ id: 'debt', severity: 'warn', key: 'alert.debtHigh', vars: { pct: pct(country.debtRatioBps) }, section: 'economy', actionKey: 'alert.openEconomy' });
  if (country.stabilityBps < 5000) alerts.push({ id: 'stab', severity: 'bad', key: 'alert.stabilityLow', vars: { pct: pct(country.stabilityBps) }, section: 'government', actionKey: 'alert.openGovernment' });
  if (!country.coalitionGoverns) alerts.push({ id: 'coalition', severity: 'warn', key: 'alert.minorityGovernment', vars: { seats: pct(country.coalitionSeatsBps) }, section: 'government', actionKey: 'alert.openGovernment' });
  const enemySlot = proj.fronts.find((f) => f.a === activeSlot)?.b ?? proj.fronts.find((f) => f.b === activeSlot)?.a ?? null;
  const front = proj.fronts.find((f) => f.a === activeSlot || f.b === activeSlot);
  if (front && front.status !== 0) alerts.push({ id: 'front', severity: 'bad', key: 'alert.frontBroken', section: 'diplomacy', actionKey: 'alert.openBattle' });
  const lowSupply = Object.values(snap.state.units).filter((u) => u.tag === tag && unitSupply(snap.state, u) < 35).length;
  if (lowSupply > 0) alerts.push({ id: 'supply', severity: 'warn', key: 'alert.supplyLow', vars: { count: lowSupply }, section: 'construction', actionKey: 'alert.openConstruction' });
  if (enemySlot !== null && hostileFront(proj, activeSlot, enemySlot)) {
    alerts.push({ id: 'war', severity: 'info', key: 'alert.atWar', vars: { country: t(`country.${proj.countries.find((c) => c.slot === enemySlot)?.tag ?? ''}`) }, section: 'diplomacy', actionKey: 'alert.openDiplomacy' });
  }
  const unread = snap.state.events.filter((e) => !e.read).length;

  return (
    <div className="intel-panel" data-testid="intel-panel">
      <IntelAgencyBlock />
      <div className="intel-section-head">
        <h3>{t('intel.alerts')}</h3>
        <span className="muted small">{t('intel.alertCount', { count: alerts.length })}</span>
        <HelpButton chapter="intel" />
      </div>
      {alerts.length === 0 ? (
        <p className="muted small">{t('intel.noAlerts')}</p>
      ) : (
        <ul className="alert-list" data-testid="alert-list">
          {alerts.map((a) => (
            <li key={a.id} className={`alert-row tone-${a.severity}`} data-testid={`alert-${a.id}`}>
              <span className="alert-icon"><Icon name={a.severity === 'bad' ? 'crisis' : a.severity === 'warn' ? 'warning' : 'info'} size={14} /></span>
              <span className="alert-body">{t(a.key, a.vars)}</span>
              <button
                type="button"
                className="btn small ghost"
                onClick={() => {
                  if (a.actionKey === 'alert.openBattle') uiStore.openBattle(true);
                  else if (a.section) uiStore.setLeftSection(a.section);
                }}
              >
                {t(a.actionKey)}
              </button>
            </li>
          ))}
        </ul>
      )}

      <div className="intel-section-head">
        <h3>{t('intel.operations')}</h3>
        <button type="button" className="btn small" data-testid="operation-new" onClick={() => store.setMode('plan')}>
          <Icon name="mapPin" size={12} /> {t('intel.newOperation')}
        </button>
      </div>
      <p className="muted small intel-note"><Icon name="info" size={12} /> {t('intel.operationsNote')}</p>
      {operations.length === 0 ? (
        <p className="muted small">{t('intel.noOperations')}</p>
      ) : (
        <ul className="operation-list" data-testid="operation-list">
          {operations.map((op) => {
            const badge = statusBadgeKey(op.status);
            const armies = op.armyIds.map((id) => snap.state.armies[id]).filter(Boolean);
            const avgReady = armies.length ? Math.round(armies.reduce((s, a) => s + armyReadiness(snap.state, a), 0) / armies.length) : 0;
            const own = op.tag === tag;
            const pausedActive = op.status === 'active' && !!op.paused;
            const editable = own && (op.status === 'draft' || pausedActive);
            const pointCount = Math.floor(op.points.length / 2);
            const editing = snap.planEditId === op.id;
            return (
              <li key={op.id} className={`operation-row status-${op.status}${pausedActive ? ' is-paused' : ''}${editing ? ' is-editing' : ''}`} data-testid={`operation-row-${op.id}`} data-status={op.status} data-paused={pausedActive ? 'true' : 'false'}>
                <div className="operation-top">
                  <Flag tag={op.tag} size={15} />
                  <strong>{t(op.nameKey)}</strong>
                  <span className="muted small">{t(`operation.kind.${op.kind}`)}</span>
                  {pausedActive && <span className="badge partial" data-testid={`operation-paused-badge-${op.id}`}>{t('operation.status.paused')}</span>}
                  <span className={`badge ${badge.tone}`}>{t(badge.key)}</span>
                </div>
                <div className="operation-meta">
                  <span>{t('operation.armies', { count: armies.length })} · {armies.map((a) => t(a.nameKey)).join(', ') || t('operation.noArmy')}</span>
                  <span>{t('operation.readiness')} <b>{avgReady}%</b></span>
                  <span>{t('operation.created', { tick: op.createdTick })}</span>
                  <span>{t('plan.points', { count: pointCount })}</span>
                </div>
                {op.status !== 'draft' && (
                  <div className="operation-progress"><i style={{ width: `${Math.round(op.progress * 100)}%` }} /></div>
                )}
                {pausedActive && <p className="operation-paused-hint">{t('operation.pausedHint')}</p>}
                {editable && (
                  <div className="operation-armies" data-testid={`operation-armies-${op.id}`}>
                    <div className="operation-armies-head">
                      <span>{t('plan.assignArmies')}</span>
                      <small>{t('plan.autoDistribute')}</small>
                    </div>
                    <div className="operation-army-list">
                      {ownArmies.map((army) => {
                        const checked = op.armyIds.includes(army.id);
                        const slot = op.armyIds.indexOf(army.id);
                        return (
                          <label key={army.id} className={`operation-army-option${checked ? ' is-checked' : ''}`}>
                            <input
                              type="checkbox"
                              checked={checked}
                              data-testid={`operation-army-${op.id}-${army.id}`}
                              onChange={() => {
                                const next = checked ? op.armyIds.filter((id) => id !== army.id) : [...op.armyIds, army.id];
                                store.updatePlanArmies(op.id, next);
                              }}
                            />
                            <span className="operation-army-name">{t(army.nameKey)}</span>
                            {checked && (
                              <small className="operation-army-slot">
                                {t('operation.armySlot', {
                                  point: armyPointSlot(pointCount, slot, op.armyIds.length) + 1,
                                  count: pointCount,
                                })}
                              </small>
                            )}
                          </label>
                        );
                      })}
                    </div>
                  </div>
                )}
                <div className="operation-actions">
                  {own && op.status === 'draft' && (
                    <button type="button" className="btn small primary" data-testid={`operation-activate-${op.id}`} onClick={() => store.activateOperation(op.id)}>
                      <Icon name="play" size={12} /> {t('operation.activate')}
                    </button>
                  )}
                  {own && op.status === 'active' && !op.paused && (
                    <button type="button" className="btn small" data-testid={`operation-pause-${op.id}`} onClick={() => store.pauseOperation(op.id)}>
                      <Icon name="pause" size={12} /> {t('operation.pause')}
                    </button>
                  )}
                  {own && pausedActive && (
                    <button type="button" className="btn small primary" data-testid={`operation-resume-${op.id}`} onClick={() => store.resumeOperation(op.id)}>
                      <Icon name="play" size={12} /> {t('operation.resume')}
                    </button>
                  )}
                  {editable && (
                    <button
                      type="button"
                      className="btn small"
                      data-testid={`operation-edit-${op.id}`}
                      onClick={() => {
                        if (store.editOperation(op.id)) uiStore.focusMap(op.objectiveX, op.objectiveY, 4.0, true);
                      }}
                    >
                      <Icon name="edit" size={12} /> {t('operation.edit')}
                    </button>
                  )}
                  {own && (op.status === 'active' || op.status === 'draft') && (
                    <button type="button" className="btn small" data-testid={`operation-cancel-${op.id}`} onClick={() => store.cancelOperation(op.id)}>
                      {t('operation.cancel')}
                    </button>
                  )}
                  {own && (op.status === 'draft' || op.status === 'cancelled' || op.status === 'completed') && (
                    <button type="button" className="btn small ghost" data-testid={`operation-delete-${op.id}`} onClick={() => store.deletePlan(op.id)}>
                      {t('operation.delete')}
                    </button>
                  )}
                  <button type="button" className="btn small ghost" onClick={() => uiStore.focusMap(op.objectiveX, op.objectiveY, 4.0)}>
                    <Icon name="mapPin" size={12} /> {t('operation.locate')}
                  </button>
                </div>
              </li>
            );
          })}
        </ul>
      )}

      <div className="intel-section-head">
        <h3>{t('intel.history')}</h3>
        <span className="muted small">{t('intel.unread', { count: unread })}</span>
      </div>
      {events.length === 0 ? (
        <p className="muted small">{t('intel.noHistory')}</p>
      ) : (
        <ul className="event-history" data-testid="event-history">
          {events.map((ev) => (
            <li key={ev.id} className={`event-history-row kind-${ev.kind} ${ev.read ? 'read' : 'unread'} ${ev.resolvedChoice ? 'resolved' : ''}`}>
              <button
                type="button"
                className="event-history-btn"
                data-testid={`event-history-${ev.id}`}
                onClick={() => { store.markEventRead(ev.id); uiStore.openEvent(ev.id); }}
              >
                <span className="event-history-kind"><Icon name={ev.kind === 'military' ? 'war' : ev.kind === 'diplomatic' ? 'diplomacy' : ev.kind === 'decision' ? 'crisis' : ev.kind === 'global' ? 'globe' : 'politics'} size={12} /></span>
                <span className="event-history-body">
                  <strong>{eventTitle(ev, t)}</strong>
                  <small>{date(ev.tick)} · {t(`event.kind.${ev.kind}`)}{ev.resolvedChoice ? ` · ${t('event.resolvedShort')}` : !ev.read ? ` · ${t('event.unread')}` : ''}</small>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
