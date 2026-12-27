import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import type { MirrorStore, MirrorState } from '../sim/mirror';
import { RejectionBanner } from './RejectionBanner';

export function InfluencePanel({ state, store }: { state: MirrorState; store: MirrorStore }) {
  const { t, num, pct } = useI18n();
  const projection = state.projection;
  const [target, setTarget] = useState<number>(1);

  useEffect(() => {
    if (!projection) return;
    if (target === state.selected) {
      const next = projection.countries.find((c) => c.slot !== state.selected);
      if (next) setTarget(next.slot);
    }
  }, [state.selected, target, projection]);

  if (!projection) return null;
  const selected = state.selected;
  const effectiveTarget =
    target === selected
      ? (projection.countries.find((c) => c.slot !== selected)?.slot ?? 0)
      : target;
  const edge = projection.influenceEdges.find(
    (e) => e.owner === selected && e.target === effectiveTarget,
  );
  const shareBps = edge?.shareBps ?? 0;
  const constants = projection.constants;
  const coupUnlocked = shareBps >= constants.coupGateBps;
  const autonomyUnlocked = shareBps >= constants.reduceAutonomyGateBps;
  const satelliteUnlocked = shareBps >= constants.satelliteGateBps;
  const tagOf = (slot: number) => projection.countries.find((c) => c.slot === slot)?.tag ?? `#${slot}`;
  const nameOf = (slot: number) => {
    const tag = tagOf(slot);
    return `${tag} — ${t(`country.${tag}`)}`;
  };
  const ready = state.status === 'ready';

  return (
    <section className="panel influence-panel" data-testid="influence-panel">
      <div className="panel-head">
        <h2>{t('influence.title')}</h2>
        <span className="muted small">{tagOf(selected)}</span>
      </div>
      <RejectionBanner state={state} panel="influence" />

      <h3>{t('influence.edges')}</h3>
      {projection.influenceEdges.length === 0 ? (
        <p className="muted small" data-testid="influence-none">
          {t('influence.none')}
        </p>
      ) : (
        <ul className="plain-list" data-testid="influence-edges">
          {projection.influenceEdges.map((e) => (
            <li key={e.slot} data-testid={`influence-edge-${e.owner}-${e.target}`}>
              {t('influence.edge', {
                owner: tagOf(e.owner),
                target: tagOf(e.target),
                share: pct(e.shareBps),
              })}
            </li>
          ))}
        </ul>
      )}

      <div className="influence-actions">
        <p className="muted small">
          {t('influence.from')}: <strong>{tagOf(selected)}</strong>
        </p>
        <label className="field">
          <span>{t('influence.to')}</span>
          <select
            data-testid="influence-target"
            value={effectiveTarget}
            onChange={(e) => setTarget(Number(e.target.value))}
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
        <p className="muted small">{t('influence.share')}: {pct(shareBps)}</p>

        <div className="button-row">
          <button
            type="button"
            className="btn primary"
            data-testid="influence-spread"
            disabled={!ready}
            onClick={() =>
              void store.submit({
                action: 'spreadInfluence',
                from: selected,
                to: effectiveTarget,
              })
            }
          >
            {t('influence.action.spread')}
          </button>
          <button
            type="button"
            className="btn"
            data-testid="influence-coup"
            disabled={!ready || !coupUnlocked}
            title={coupUnlocked ? undefined : t('influence.coup.locked')}
            onClick={() =>
              void store.submit({
                action: 'attemptCoup',
                from: selected,
                to: effectiveTarget,
              })
            }
          >
            {t('influence.action.coup')}
          </button>
          <button
            type="button"
            className="btn"
            data-testid="influence-autonomy"
            disabled={!ready || !autonomyUnlocked}
            onClick={() =>
              void store.submit({
                action: 'reduceAutonomy',
                from: selected,
                to: effectiveTarget,
              })
            }
          >
            {t('influence.action.autonomy')}
          </button>
          <button
            type="button"
            className="btn"
            data-testid="influence-satellite"
            disabled={!ready || !satelliteUnlocked}
            title={satelliteUnlocked ? undefined : t('influence.satellite.locked')}
            onClick={() =>
              void store.submit({
                action: 'makeSatellite',
                from: selected,
                to: effectiveTarget,
              })
            }
          >
            {t('influence.action.satellite')}
          </button>
        </div>

        <ul className="hint-list muted small">
          <li>
            {t('influence.cost.spread', {
              pp: num(constants.manualSpreadPpCost),
              days: constants.manualSpreadCooldownDays,
              gain: num(constants.manualSpreadBaseBps),
            })}
          </li>
          <li>{t('influence.cost.autonomy', { pp: num(constants.reduceAutonomyPpCost), share: pct(constants.reduceAutonomyGateBps), days: constants.reduceAutonomyCooldownDays })}</li>
          <li>
            {coupUnlocked
              ? t('influence.cost.coup', { share: pct(constants.coupGateBps) })
              : `${t('influence.gate.coup', { share: pct(constants.coupGateBps) })} · ${t('influence.coup.locked')}`}
          </li>
          <li>
            {autonomyUnlocked
              ? t('influence.gate.autonomy', { share: pct(constants.reduceAutonomyGateBps) })
              : t('influence.gate.autonomy', { share: pct(constants.reduceAutonomyGateBps) })}
          </li>
          <li>
            {t('influence.cost.satellite', {
              pp: num(constants.makeSatellitePpCost),
              share: pct(constants.satelliteGateBps),
            })}
          </li>
        </ul>
      </div>
    </section>
  );
}
