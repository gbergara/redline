// Bottom command bar: contextual orders, commander portrait, formation stats and mode controls.

import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { armyCommander, armyReadiness, unitSupply } from '../campaign/logic';
import { getCharacter } from '../campaign/roster';
import { Portrait } from './Portrait';
import { Flag } from './Flag';
import { Icon } from './icons';
import { uiStore } from './uiState';
import { sound } from '../audio/sound';
import type { Unit } from '../campaign/types';

function NoticeToast() {
  const { t } = useI18n();
  const { store, snap } = useCampaign();
  const notice = snap.state.notice;
  useEffect(() => {
    if (!notice) return undefined;
    if (notice.tone === 'bad') sound.play('alert');
    const id = window.setTimeout(() => store.dismissNotice(), 4600);
    return () => window.clearTimeout(id);
  }, [notice?.id, notice?.tone, store, notice]);
  if (!notice) return null;
  const vars = notice.vars ? { ...notice.vars } : undefined;
  if (vars && typeof vars.nameKey === 'string') {
    vars.name = t(vars.nameKey);
    delete vars.nameKey;
  }
  return (
    <div className={`notice-toast tone-${notice.tone}`} role="status" data-testid="campaign-notice" data-key={notice.key}>
      <Icon name={notice.tone === 'bad' ? 'crisis' : notice.tone === 'warn' ? 'warning' : notice.tone === 'good' ? 'check' : 'info'} size={14} />
      <span>{t(notice.key, vars)}</span>
      <button type="button" className="notice-close" aria-label={t('common.close')} onClick={() => store.dismissNotice()}><Icon name="close" size={12} /></button>
    </div>
  );
}

export function CommandBar() {
  const { t } = useI18n();
  const { store, snap } = useCampaign();
  const [showOrders, setShowOrders] = useState(true);
  const proj = snap.projection;
  if (!proj) return <NoticeToast />;
  const tag = snap.state.activeTag;
  const units = snap.selectedUnitIds.map((id) => snap.state.units[id]).filter(Boolean) as Unit[];
  const firstArmyId = units[0]?.armyId ?? snap.selectedArmyId;
  const army = firstArmyId ? snap.state.armies[firstArmyId] : null;
  const sameArmy = units.length > 0 && !!army && units.every((u) => u.armyId === army.id);
  const commander = sameArmy && army ? armyCommander(snap.state, army) : snap.selectedArmyId && snap.state.armies[snap.selectedArmyId] ? armyCommander(snap.state, snap.state.armies[snap.selectedArmyId]) : null;
  const avg = (fn: (u: Unit) => number) => (units.length ? Math.round(units.reduce((s, u) => s + fn(u), 0) / units.length) : 0);
  const strength = avg((u) => u.strength);
  const org = avg((u) => u.organization);
  const supply = avg((u) => unitSupply(snap.state, u));
  const readiness = sameArmy && army ? armyReadiness(snap.state, army) : strength;
  const firstOrder = units.find((u) => u.order)?.order ?? null;
  const eta = firstOrder && firstOrder.etaTicks > 0 ? Math.max(0, Math.ceil(firstOrder.etaTicks * (1 - firstOrder.progress))) : 0;
  const drawing = snap.mode === 'plan' || snap.mode === 'frontline';
  const constructing = snap.mode === 'construct';
  const constructDef = snap.constructionKind
    ? proj.campaign?.constructionCatalog?.[tag]?.find((d) => d.kind === snap.constructionKind) ?? null
    : null;

  return (
    <>
      <NoticeToast />
      <div className={`command-bar ${units.length === 0 && !drawing && !constructing ? 'command-bar-empty' : ''}`} data-testid="command-bar" data-mode={snap.mode}>
        {drawing ? (
          <div className="cmd-draw">
            <span className="cmd-draw-icon"><Icon name="mapPin" size={16} /></span>
            <div className="cmd-draw-body">
              <strong>
                {snap.planEditId
                  ? t('plan.editingTitle', { name: t(snap.state.operations[snap.planEditId]?.nameKey ?? 'plan.title') })
                  : t(snap.mode === 'plan' ? 'plan.title' : 'plan.frontlineTitle')}
              </strong>
              <span>{t(snap.planEditId ? 'map.hint.planEdit' : snap.mode === 'plan' ? 'map.hint.plan' : 'map.hint.frontline')}</span>
            </div>
            <span className="cmd-draw-count">{t('plan.points', { count: snap.planDraft.length / 2 })}</span>
            <div className="cmd-actions">
              <button type="button" className="btn small" disabled={snap.planDraft.length < 2} onClick={() => { sound.play('click'); store.undoPlanPoint(); }} data-testid="cmd-plan-undo">{t('plan.undoPoint')}</button>
              <button type="button" className="btn small primary" disabled={snap.planDraft.length < 4} onClick={() => { sound.play('paper'); store.finishPlan(); }} data-testid="cmd-plan-finish">{t(snap.planEditId ? 'plan.save' : 'plan.finish')}</button>
              <button type="button" className="btn small" onClick={() => { sound.play('click'); store.cancelPlanDraft(); }} data-testid="cmd-plan-cancel">{t('plan.cancel')}</button>
            </div>
          </div>
        ) : constructing ? (
          <div className="cmd-draw">
            <span className="cmd-draw-icon"><Icon name="factory" size={16} /></span>
            <div className="cmd-draw-body">
              <strong>{constructDef ? t(constructDef.nameKey) : t('construction.title')}</strong>
              <span>{t('map.hint.construct')}</span>
            </div>
            <div className="cmd-actions">
              <button type="button" className="btn small" onClick={() => { sound.play('click'); store.setMode('default'); }} data-testid="cmd-construct-exit">{t('common.done')}</button>
            </div>
          </div>
        ) : units.length > 0 ? (
          <div className="cmd-selected">
            <div className="cmd-commander">
              <Portrait character={commander} size={46} onClick={() => commander && uiStore.openCharacter(commander.id)} />
              <div className="cmd-ident">
                <span className="cmd-eyebrow"><Flag tag={tag} size={12} /> {sameArmy && army ? t(army.nameKey) : t('military.taskForce')} · {units.length} {t('military.divisions')}</span>
                <strong>{commander?.name ?? t('military.unassigned')}</strong>
                <small>{commander ? t(`role.${commander.role}`) : t('military.chooseCommander')}</small>
              </div>
            </div>
            <div className="cmd-stats">
              <span><small>{t('military.readiness')}</small><b>{readiness}%</b></span>
              <span><small>{t('military.strength')}</small><b>{strength}%</b></span>
              <span><small>{t('military.organization')}</small><b>{org}%</b></span>
              <span><small>{t('military.supply')}</small><b>{supply}%</b></span>
            </div>
            <div className="cmd-status" data-testid="command-status">
              <span className="cmd-status-kind">{t(`status.${units[0].status}`)}</span>
              {firstOrder && (
                <span className="cmd-eta" data-testid="command-eta">
                  {t('military.order.move')} · {t('military.eta', { days: eta })}
                </span>
              )}
              {!firstOrder && units.length > 0 && <span className="cmd-eta muted">{t('military.idle')}</span>}
            </div>
            <div className="cmd-actions" role="group" aria-label={t('military.orders')}>
              <button type="button" className={`cmd-order ${snap.mode === 'move' ? 'active' : ''}`} data-testid="order-move" title={t('order.move')} onClick={() => { sound.play('click'); store.setMode(snap.mode === 'move' ? 'default' : 'move'); }}>
                <Icon name="arrowRight" size={15} /><span>{t('order.move')}</span>
              </button>
              <button type="button" className={`cmd-order danger ${snap.mode === 'attack' ? 'active' : ''}`} data-testid="order-attack" title={t('order.attack')} onClick={() => { sound.play('click'); store.setMode(snap.mode === 'attack' ? 'default' : 'attack'); }}>
                <Icon name="war" size={15} /><span>{t('order.attack')}</span>
              </button>
              <button type="button" className="cmd-order" data-testid="order-defend" title={t('order.defend')} onClick={() => { sound.play('order'); store.issueImmediate('defend'); }}>
                <Icon name="shield" size={15} /><span>{t('order.defend')}</span>
              </button>
              <button type="button" className="cmd-order" data-testid="order-hold" title={t('order.hold')} onClick={() => { sound.play('order'); store.issueImmediate('hold'); }}>
                <Icon name="pause" size={14} /><span>{t('order.hold')}</span>
              </button>
              <button type="button" className={`cmd-order ${snap.mode === 'plan' ? 'active' : ''}`} data-testid="order-plan" title={t('order.plan')} onClick={() => { sound.play('click'); store.setMode('plan'); }}>
                <Icon name="mapPin" size={15} /><span>{t('order.plan')}</span>
              </button>
              <button type="button" className="cmd-order" data-testid="order-cancel" title={t('order.cancel')} onClick={() => { sound.play('click'); store.cancelOrders(); }}>
                <Icon name="close" size={14} /><span>{t('order.cancel')}</span>
              </button>
            </div>
          </div>
        ) : (
          <div className="cmd-idle">
            <span className="cmd-idle-icon"><Icon name="command" size={15} /></span>
            <span>{t('command.emptyHint')}</span>
            {snap.mode !== 'default' && (
              <button type="button" className="btn small" onClick={() => store.setMode('default')}>{t('plan.cancel')}</button>
            )}
            {showOrders && (
              <button type="button" className="btn small ghost" onClick={() => setShowOrders(false)}>{t('command.hideHint')}</button>
            )}
          </div>
        )}
      </div>
    </>
  );
}

export { getCharacter };
