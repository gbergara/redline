// Right-dock military overview: theaters, armies, commander cards, division rosters, orders and
// the active-engagement inspector. Every stat is derived from the authoritative simulation
// projection + campaign orders.

import { useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { useUi, uiStore } from './uiState';
import { activeAppointments, activeCountry, armyCommander, armyReadiness, armyStrength, unitSupply, unitStatusKey } from '../campaign/logic';
import { charactersOf } from '../campaign/roster';
import { battleAssessment } from '../campaign/battle';
import { UNIT_SHORT_KEYS } from '../campaign/model';
import { Portrait } from './Portrait';
import { Flag } from './Flag';
import { Icon } from './icons';
import { TraitChips } from './CharacterInspector';
import type { Army, Unit } from '../campaign/types';

function Bar(props: { value: number; tone?: 'good' | 'warn' | 'bad' | 'info' }) {
  const v = Math.max(0, Math.min(100, Math.round(props.value)));
  const tone = props.tone ?? (v >= 60 ? 'good' : v >= 35 ? 'warn' : 'bad');
  return <span className={`micro-bar tone-${tone}`}><i style={{ width: `${v}%` }} /></span>;
}

function orderSummary(t: (k: string, v?: Record<string, string | number>) => string, u: Unit): string {
  if (!u.order) {
    if (u.orderQueue.length > 0) return t('military.queuedOrders', { count: u.orderQueue.length });
    return t(`status.${u.status}`);
  }
  const k = u.order.kind === 'move' ? 'military.order.move' : u.order.kind === 'attack' ? 'military.order.attack' : u.order.kind === 'defend' ? 'military.order.defend' : 'military.order.hold';
  if (u.order.etaTicks <= 0 || u.order.progress >= 1) return t(k);
  const remaining = Math.max(0, Math.ceil(u.order.etaTicks * (1 - u.order.progress)));
  return t('military.order.progress', { order: t(k), days: remaining, pct: Math.round(u.order.progress * 100) });
}

function UnitRow(props: { unit: Unit; active: boolean }) {
  const { t } = useI18n();
  const { store, snap } = useCampaign();
  const ui = useUi();
  const u = props.unit;
  const supply = unitSupply(snap.state, u);
  const statusKey = unitStatusKey(u, supply);
  const statusTone = u.status === 'attacking' ? 'bad' : u.status === 'moving' ? 'info' : u.status === 'defending' ? 'good' : supply < 32 ? 'warn' : 'good';
  return (
    <button
      type="button"
      className={`unit-row ${props.active ? 'selected' : ''} ${ui.inspectedArmyId === u.armyId ? 'hovered' : ''}`}
      data-testid={`unit-row-${u.id}`}
      data-unit-kind={u.kind}
      onClick={(ev) => store.selectUnit(u.id, ev.shiftKey)}
      onDoubleClick={() => uiStore.focusMap(u.x, u.y, 8.2)}
      onMouseEnter={() => store.setHoverUnit(u.id)}
      onMouseLeave={() => store.setHoverUnit(null)}
    >
      <span className={`unit-kind-badge kind-${u.kind}`} title={t(`gallery.unit.${u.kind}`)}>
        <Icon name={['fighter', 'heli'].includes(u.kind) ? 'plane' : ['frigate', 'carrier', 'submarine'].includes(u.kind) ? 'anchor' : 'tank'} size={13} />
      </span>
      <span className="unit-row-main">
        <span className="unit-row-top">
          <strong>{t(UNIT_SHORT_KEYS[u.kind])}</strong>
          <span className={`unit-status tone-${statusTone}`}>{t(statusKey)}</span>
          <span className="unit-strength">{u.strength}%</span>
        </span>
        <span className="unit-row-bars">
          <span title={t('military.strength')}><Bar value={u.strength} /></span>
          <span title={t('military.organization')}><Bar value={u.organization} tone="info" /></span>
          <span title={t('military.supply')}><Bar value={supply} /></span>
        </span>
        <span className="unit-row-order">{orderSummary(t, u)}</span>
      </span>
    </button>
  );
}

function ArmyCard(props: { army: Army }) {
  const { t } = useI18n();
  const { store, snap } = useCampaign();
  const ui = useUi();
  const [expanded, setExpanded] = useState(false);
  const [assigning, setAssigning] = useState(false);
  const army = props.army;
  const units = army.unitIds.map((id) => snap.state.units[id]).filter(Boolean);
  const commander = armyCommander(snap.state, army);
  const readiness = armyReadiness(snap.state, army);
  const agg = armyStrength(snap.state, army);
  const selectedArmy = snap.selectedArmyId === army.id || (snap.selectedUnitIds.length > 0 && snap.selectedUnitIds.every((id) => army.unitIds.includes(id)));
  const candidates = charactersOf(army.tag).filter((c) => c.role === 'general' || c.role === 'defence' || c.role === 'deputy' || c.id === commander?.id);
  return (
    <article className={`army-card ${selectedArmy ? 'selected' : ''}`} data-testid={`army-card-${army.id}`} data-readiness={readiness}>
      <div className="army-head">
        <Portrait character={commander} size={54} onClick={() => commander && uiStore.openCharacter(commander.id)} />
        <div className="army-head-main">
          <button type="button" className="army-name-btn" onClick={() => { store.selectArmy(army.id); }} data-testid={`army-select-${army.id}`}>
            <span className="army-eyebrow">{t('military.army')} · {units.length} {t('military.divisions')}</span>
            <strong>{t(army.nameKey)}</strong>
            <span className="army-commander">{commander?.name ?? '—'} · {commander ? t(`role.${commander.role}`) : ''}</span>
          </button>
          <span className="army-readiness" title={t('military.readiness')}>
            <b>{readiness}%</b>
            <Bar value={readiness} />
          </span>
        </div>
        <button type="button" className="army-expand" aria-expanded={expanded} aria-label={t('military.toggleRoster')} data-testid={`army-toggle-${army.id}`} onClick={() => setExpanded((v) => !v)}>
          <Icon name={expanded ? 'chevronDown' : 'chevronRight'} size={15} />
        </button>
      </div>
      <div className="army-stats-row">
        <span><small>{t('military.strength')}</small><b>{agg.strength}%</b><Bar value={agg.strength} /></span>
        <span><small>{t('military.organization')}</small><b>{agg.organization}%</b><Bar value={agg.organization} tone="info" /></span>
        <span><small>{t('military.supply')}</small><b>{agg.supply}%</b><Bar value={agg.supply} /></span>
        <span><small>{t('military.experience')}</small><b>{agg.experience}%</b><Bar value={agg.experience} tone="info" /></span>
      </div>
      {commander && <div className="army-traits"><TraitChips c={commander} state={snap.state} compact /></div>}
      <div className="army-actions">
        <button type="button" className="btn small" onClick={() => store.selectArmy(army.id)} data-testid={`army-select-btn-${army.id}`}>{t('military.selectArmy')}</button>
        <button type="button" className="btn small" onClick={() => setAssigning((v) => !v)} data-testid={`army-commander-${army.id}`}>{t('military.assignCommander')}</button>
        <button type="button" className="btn small" onClick={() => uiStore.focusMap(units[0]?.x ?? 1024, units[0]?.y ?? 512, 5.6)} data-testid={`army-focus-${army.id}`}>
          <Icon name="mapPin" size={12} /> {t('military.locate')}
        </button>
        {snap.selectedUnitIds.length > 0 && !snap.selectedUnitIds.every((id) => army.unitIds.includes(id)) && (
          <button type="button" className="btn small" onClick={() => store.assignSelectionToArmy(army.id)}>{t('military.assignSelected')}</button>
        )}
      </div>
      {assigning && (
        <div className="commander-picker" data-testid={`commander-picker-${army.id}`}>
          {candidates.map((c) => (
            <button key={c.id} type="button" className="commander-option" data-testid={`commander-option-${army.id}-${c.id}`}
              disabled={c.id === commander?.id}
              onClick={() => { store.assignCommander(army.id, c.id); setAssigning(false); }}>
              <Portrait character={c} size={40} />
              <span><strong>{c.name}</strong><small>{t(`role.${c.role}`)} · {t('military.commandScore')} {c.stats.mil}/10</small></span>
            </button>
          ))}
        </div>
      )}
      {expanded && (
        <div className="army-roster" data-testid={`army-roster-${army.id}`}>
          {units.map((u) => <UnitRow key={u.id} unit={u} active={snap.selectedUnitIds.includes(u.id)} />)}
        </div>
      )}
      {ui.inspectedArmyId === army.id && <span className="sr-only">{t('military.selected')}</span>}
    </article>
  );
}

export function MilitaryPanel() {
  const { t, pct } = useI18n();
  const { store, snap } = useCampaign();
  const ui = useUi();
  const proj = snap.projection;
  const [pickerOpen, setPickerOpen] = useState(false);
  if (!proj) return <div className="dock-empty">{t('app.loading')}</div>;
  const tag = snap.state.activeTag;
  const country = activeCountry(snap.state, proj);
  const armies = Object.values(snap.state.armies).filter((a) => a.tag === tag);
  const units = Object.values(snap.state.units).filter((u) => u.tag === tag);
  const ready = armies.length ? Math.round(armies.reduce((s, a) => s + armyReadiness(snap.state, a), 0) / armies.length) : 0;
  const front = proj.fronts[0];
  const hostileTag = front ? (front.a === country.slot ? proj.countries.find((c) => c.slot === front.b)?.tag : front.b === country.slot ? proj.countries.find((c) => c.slot === front.a)?.tag : null) : null;
  const appt = activeAppointments(snap.state, tag);
  const frontATag = front ? proj.countries.find((c) => c.slot === front.a)?.tag ?? '' : '';
  const frontBTag = front ? proj.countries.find((c) => c.slot === front.b)?.tag ?? '' : '';
  const frontTitle = front ? t('battle.title', { a: frontATag ? t(`country.${frontATag}`) : '', b: frontBTag ? t(`country.${frontBTag}`) : '' }) : '';
  const postureNames = ['hold', 'push', 'encircle', 'withdraw', 'reinforce'];
  const frontPostureKey = front ? postureNames[front.posture] ?? 'hold' : 'hold';
  const battle = front ? battleAssessment(proj, front, country.slot) : null;
  return (
    <div className="military-panel" data-testid="military-panel">
      <div className="mil-head">
        <Flag tag={tag} size={20} />
        <div>
          <strong>{t('military.title')}</strong>
          <span>{t(`country.${tag}`)} · {units.length} {t('military.divisions')}</span>
        </div>
        <span className="mil-ready" title={t('military.readiness')}><b>{ready}%</b><small>{t('military.ready')}</small></span>
      </div>
      <div className="mil-commander-line">
        <button type="button" className="mil-c-inline" onClick={() => appt.general && uiStore.openCharacter(appt.general.id)}>
          <Portrait character={appt.general} size={38} />
          <span><small>{t('military.highCommand')}</small><strong>{appt.general?.name ?? '—'}</strong></span>
        </button>
        {appt.defence && (
          <button type="button" className="mil-c-inline" onClick={() => { const d = appt.defence; if (d) uiStore.openCharacter(d.id); }}>
            <Portrait character={appt.defence} size={38} />
            <span><small>{t('role.defence')}</small><strong>{appt.defence.name}</strong></span>
          </button>
        )}
      </div>

      {front && battle && (
        <button type="button" className={`mil-front-card battle-card tone-${battle.rating} ${ui.battleOpen ? 'active' : ''}`} data-testid="battle-open" data-rating={battle.rating} data-advantage={battle.advantage} onClick={() => uiStore.openBattle(!ui.battleOpen)}>
          <span className="mil-front-adv"><b>{battle.advantage}</b><small>/100</small></span>
          <span className="mil-front-body">
            <small>{t('battle.eyebrow')} · {t(`battle.rating.${battle.rating}`)} {battle.trend > 0 ? '▲' : battle.trend < 0 ? '▼' : '–'}</small>
            <strong>{frontTitle}</strong>
            <span>{t('battle.strength')} {pct(front.strengthA)} vs {pct(front.strengthB)} · {t(`posture.${frontPostureKey}`)}</span>
          </span>
          <Icon name="chevronRight" size={15} />
        </button>
      )}

      <div className="mil-section-head">
        <h3>{t('military.orderOfBattle')}</h3>
        <div className="mil-section-actions">
          <button type="button" className="btn small" disabled={snap.selectedUnitIds.length === 0} data-testid="army-create" onClick={() => { store.createArmyFromSelection(); }}>
            <Icon name="layers" size={12} /> {t('military.newArmy')}
          </button>
          <button type="button" className="btn small" onClick={() => setPickerOpen((v) => !v)} title={t('military.theaters')}>
            <Icon name="layers" size={12} /> {t('military.theaters')}
          </button>
        </div>
      </div>

      {pickerOpen && (
        <div className="theater-picker" data-testid="theater-picker">
          <div className="theater-group">
            <span className="theater-name">{t('military.armyGroup', { country: t(`country.${tag}`) })}</span>
            {armies.map((a) => (
              <button key={a.id} type="button" className="theater-army" onClick={() => { store.selectArmy(a.id); setPickerOpen(false); }}>
                <Portrait character={armyCommander(snap.state, a)} size={32} />
                <span>{t(a.nameKey)}</span><b>{a.unitIds.length}</b>
              </button>
            ))}
          </div>
          {hostileTag && (
            <div className="theater-group enemy">
              <span className="theater-name">{t('military.enemyTheatre', { country: t(`country.${hostileTag}`) })}</span>
              <span className="muted small">{t('military.enemyNote')}</span>
            </div>
          )}
        </div>
      )}

      <div className="army-list">
        {armies.map((a) => <ArmyCard key={a.id} army={a} />)}
        {armies.length === 0 && <p className="muted small">{t('military.noArmies')}</p>}
      </div>
    </div>
  );
}
