// Prioritised recommendations ("Command guidance") derived from the live simulation projection.
// Every recommendation names the issue, its consequence and a direct action; low-signal noise is
// excluded and resolved items disappear automatically.
import { useMemo, useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { useSystems } from './useSystems';
import { battleAssessment } from '../campaign/battle';
import { activeSlotFor } from '../campaign/logic';
import { uiStore } from './uiState';
import { HelpButton } from './HelpButton';
import { Flag } from './Flag';
import { Icon } from './icons';

export interface GuidanceItem {
  id: string;
  severity: 'critical' | 'warn' | 'info';
  titleKey: string;
  bodyKey: string;
  actionKey: string;
  vars?: Record<string, string | number>;
  onAction: () => void;
}

export function computeGuidance(args: {
  projection: NonNullable<ReturnType<typeof useCampaign>['snap']['projection']>;
  activeTag: string;
  activeSlot: number;
  campaignReady: boolean;
  formations: Array<{ id: string; readiness: { readiness: number; categories: Array<{ category: string; short: number }>; fullyEquipped: boolean } }>;
  researchCurrent: string | null;
  availableTechCount: number;
  activeLines: number;
  designsCount: number;
  budgetCents: number;
  linesBudgetOk: boolean;
  units: Array<{ id: string; tag: string; order: unknown; orderQueue: unknown[]; status: string }>;
  armyIds: string[];
  openBattle: () => void;
  openMilitary: (section: 'overview' | 'army' | 'equipment' | 'templates' | 'production' | 'logistics' | 'commanders' | 'doctrine') => void;
  selectUnit: (id: string) => void;
  focusMap: (x: number, y: number, zoom?: number) => void;
}): GuidanceItem[] {
  const { projection, activeTag, activeSlot } = args;
  const items: GuidanceItem[] = [];
  const country = projection.countries.find((c) => c.tag === activeTag);
  // Battle in progress: prioritise imminent loss or a contested fight involving the player.
  const front = projection.fronts.find((f) => f.a === activeSlot || f.b === activeSlot);
  if (front) {
    const battle = battleAssessment(projection, front, activeSlot);
    if (battle.advantage <= 38) {
      items.push({
        id: 'battle-losing', severity: 'critical', titleKey: 'guidance.battle-losing.title', bodyKey: 'guidance.battle-losing.body', actionKey: 'guidance.action.openBattle',
        vars: { value: battle.advantage, rating: battle.rating }, onAction: args.openBattle,
      });
    } else if (battle.advantage < 55) {
      items.push({
        id: 'battle-contested', severity: 'warn', titleKey: 'guidance.battle-contested.title', bodyKey: 'guidance.battle-contested.body', actionKey: 'guidance.action.openBattle',
        vars: { value: battle.advantage }, onAction: args.openBattle,
      });
    }
  }
  if (args.campaignReady) {
    const shortCats = args.formations.reduce((n, f) => n + f.readiness.categories.filter((c) => c.short > 0).length, 0);
    if (shortCats > 0 && args.activeLines === 0) {
      items.push({
        id: 'shortage-idle', severity: 'warn', titleKey: 'guidance.shortage-idle.title', bodyKey: 'guidance.shortage-idle.body', actionKey: 'guidance.action.production',
        vars: { count: shortCats }, onAction: () => args.openMilitary('logistics'),
      });
    } else if (shortCats > 0) {
      items.push({
        id: 'shortage', severity: 'warn', titleKey: 'guidance.shortage.title', bodyKey: 'guidance.shortage.body', actionKey: 'guidance.action.logistics',
        vars: { count: shortCats }, onAction: () => args.openMilitary('logistics'),
      });
    }
    const lowSupply = args.formations.filter((f) => f.readiness.readiness < 80).length;
    if (lowSupply > 0) {
      items.push({
        id: 'readiness', severity: 'warn', titleKey: 'guidance.readiness.title', bodyKey: 'guidance.readiness.body', actionKey: 'guidance.action.logistics',
        vars: { count: lowSupply }, onAction: () => args.openMilitary('logistics'),
      });
    }
    if (!args.researchCurrent && args.availableTechCount > 0) {
      items.push({
        id: 'research', severity: 'info', titleKey: 'guidance.research.title', bodyKey: 'guidance.research.body', actionKey: 'guidance.action.doctrine',
        vars: { count: args.availableTechCount }, onAction: () => args.openMilitary('doctrine'),
      });
    }
    if (args.designsCount > 0 && args.activeLines === 0) {
      items.push({
        id: 'production', severity: 'info', titleKey: 'guidance.production.title', bodyKey: 'guidance.production.body', actionKey: 'guidance.action.production',
        vars: { count: args.designsCount }, onAction: () => args.openMilitary('production'),
      });
    } else if (args.designsCount === 0) {
      items.push({
        id: 'design', severity: 'info', titleKey: 'guidance.design.title', bodyKey: 'guidance.design.body', actionKey: 'guidance.action.equipment',
        onAction: () => args.openMilitary('equipment'),
      });
    }
  }
  const idleUnits = args.units.filter((u) => u.tag === activeTag && !u.order && (u.orderQueue?.length ?? 0) === 0);
  if (idleUnits.length > 0) {
    const unit = idleUnits[0];
    items.push({
      id: 'idle-units', severity: 'info', titleKey: 'guidance.idle-units.title', bodyKey: 'guidance.idle-units.body', actionKey: 'guidance.action.select',
      vars: { count: idleUnits.length }, onAction: () => args.selectUnit(unit.id),
    });
  }
  // Fiscal guardrails only when genuinely urgent (existing Intel alerts carry detail).
  type CountryLike = { debtRatioBps?: number; stabilityBps?: number };
  const cl = country as unknown as CountryLike | undefined;
  if (cl && typeof cl.debtRatioBps === 'number' && cl.debtRatioBps >= 9000) {
    items.push({
      id: 'debt', severity: 'critical', titleKey: 'guidance.debt.title', bodyKey: 'guidance.debt.body', actionKey: 'guidance.action.economy',
      onAction: () => uiStore.setLeftSection('economy'),
    });
  }
  const order = { critical: 0, warn: 1, info: 2 };
  return items.sort((a, b) => order[a.severity] - order[b.severity] || a.id.localeCompare(b.id));
}

export function GuidancePanel() {
  const { t } = useI18n();
  const { store, snap } = useCampaign();
  const { camp, view, tag } = useSystems();
  const [showAll, setShowAll] = useState(false);
  const proj = snap.projection;
  const items = useMemo<GuidanceItem[]>(() => {
    if (!proj) return [];
    const activeSlot = activeSlotFor(snap.state, proj);
    const units = Object.values(snap.state.units);
    const formations = view?.formations ?? [];
    const availableTechCount = view && camp?.catalog ? camp.catalog.techs.filter((tech) => !view.techs.includes(tech.id) && tech.prerequisites.every((p) => view.techs.includes(p))).length : 0;
    return computeGuidance({
      projection: proj,
      activeTag: snap.state.activeTag,
      activeSlot,
      campaignReady: !!camp?.loaded && !!view,
      formations,
      researchCurrent: view?.research.current ?? null,
      availableTechCount,
      activeLines: view?.lines.filter((l) => l.active).length ?? 0,
      designsCount: view?.designs.filter((d) => d.status !== 'retired').length ?? 0,
      budgetCents: view?.budgetCents ?? 0,
      linesBudgetOk: true,
      units,
      armyIds: Object.values(snap.state.armies).filter((a) => a.tag === tag).map((a) => a.id),
      openBattle: () => uiStore.openBattle(true),
      openMilitary: (section) => uiStore.openMilitary(section),
      selectUnit: (id) => store.selectUnit(id),
      focusMap: (x, y, zoom) => uiStore.focusMap(x, y, zoom),
    });
  }, [proj, snap.state.activeTag, snap.state.units, snap.state.armies, view, camp, tag, store]);
  if (!proj) return null;
  const visible = showAll ? items : items.slice(0, 2);
  return (
    <section className="panel guidance-panel" data-testid="guidance-panel">
      <div className="panel-head">
        <h2><Icon name="compassNorth" size={15} /> {t('guidance.title')}</h2>
        <span className="guidance-head-actions">
          <span className={`badge ${items.some((i) => i.severity === 'critical') ? 'broken' : items.some((i) => i.severity === 'warn') ? 'partial' : 'ok'}`} data-testid="guidance-count">{items.length}</span>
          <HelpButton chapter="battle" testId="help-guidance" />
        </span>
      </div>
      {items.length === 0 ? (
        <p className="muted small" data-testid="guidance-empty">{t('guidance.empty')}</p>
      ) : (
        <ul className="guidance-list" data-testid="guidance-list">
          {visible.map((item) => (
            <li key={item.id} className={`guidance-item tone-${item.severity}`} data-testid={`guidance-item-${item.id}`}>
              <div className="guidance-item-head">
                <span className="guidance-dot" aria-hidden="true" />
                <strong>{t(item.titleKey, item.vars)}</strong>
              </div>
              <p>{t(item.bodyKey, item.vars)}</p>
              <button type="button" className="btn small" data-testid={`guidance-action-${item.id}`} onClick={() => { item.onAction(); }}>
                {t(item.actionKey)} <Icon name="chevronRight" size={12} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {items.length > 2 && (
        <button type="button" className="btn small ghost guidance-more" data-testid="guidance-toggle" onClick={() => setShowAll((v) => !v)}>
          {showAll ? t('guidance.showLess') : t('guidance.showAll', { count: items.length })}
        </button>
      )}
      <p className="guidance-foot muted small"><Flag tag={tag} size={12} /> {t('guidance.foot')}</p>
    </section>
  );
}
