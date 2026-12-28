import { useI18n } from '../i18n';
import type { MirrorState } from '../sim/mirror';
import { HelpButton } from './HelpButton';

export function WarPanel({ state }: { state: MirrorState }) {
  const { t, num, pct } = useI18n();
  const projection = state.projection;
  if (!projection) return null;
  const selected = state.selected;
  const country = projection.countries.find((c) => c.slot === selected);
  if (!country) return null;
  const tagOf = (slot: number) => projection.countries.find((c) => c.slot === slot)?.tag ?? `#${slot}`;
  const stateBySlot = new Map(projection.states.map((s) => [s.slot, s]));
  const regionName = (slot: number): string | null => {
    const st = stateBySlot.get(slot);
    if (!st) return null;
    const ownerTag = tagOf(st.owner);
    const meta = projection.campaign?.catalog?.countries?.find((c) => c.tag === ownerTag);
    const idx = ((slot % 5) + 5) % 5;
    const rg = meta?.regions?.[idx];
    return rg ? t(rg.nameKey) : null;
  };
  const ownStates = projection.states.filter(
    (s) => s.owner === selected || s.controller === selected,
  );
  const occupied = projection.occupiedStates
    .map((slot) => stateBySlot.get(slot))
    .filter((s): s is NonNullable<typeof s> => Boolean(s));
  const war = projection.catalogs.war;
  const supply = war.supply;
  const constants = projection.constants;

  return (
    <section className="panel war-panel" data-testid="war-panel">
      <div className="panel-head">
        <h2>{t('war.title')}</h2>
        <span className="muted small">
          {country.tag} — {t(`country.${country.tag}`)}
        </span>
        <HelpButton chapter="battle" />
      </div>

      <h3>{t('war.states.title')}</h3>
      <p className="muted small">{t('war.states.country', { country: tagOf(selected) })}</p>
      {ownStates.length === 0 ? (
        <p className="muted small">{t('war.states.none')}</p>
      ) : (
        <div className="table-scroll">
          <table className="state-table" data-testid="state-table">
            <thead>
              <tr>
                <th>{t('war.state', { slot: '#' })}</th>
                <th>{t('war.owner')}</th>
                <th>{t('war.controller')}</th>
                <th>{t('war.supply')}</th>
                <th>{t('war.control')}</th>
                <th>{t('war.resistance')}</th>
                <th>{t('war.garrison')}</th>
              </tr>
            </thead>
            <tbody>
              {ownStates.map((st) => (
                <tr
                  key={st.slot}
                  data-testid={`state-row-${st.slot}`}
                  data-supply={st.supplyBps}
                  data-control={st.controlBps}
                  data-resistance={st.resistanceBps}
                  data-occupied={st.occupied}
                >
                  <td>
                    {st.slot}
                    {regionName(st.slot) && <small className="state-region-name">{regionName(st.slot)}</small>}
                    {st.occupied && <span className="badge broken">{t('war.occupied')}</span>}
                  </td>
                  <td>{tagOf(st.owner)}</td>
                  <td>{tagOf(st.controller)}</td>
                  <td>{pct(st.supplyBps)}</td>
                  <td>{pct(st.controlBps)}</td>
                  <td>{pct(st.resistanceBps)}</td>
                  <td>{pct(st.garrisonBps)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      <h3>{t('war.occupiedStates')}</h3>
      {occupied.length === 0 ? (
        <p className="muted small" data-testid="occupied-states-none">
          {t('war.occupiedStates.none')}
        </p>
      ) : (
        <ul className="plain-list" data-testid="occupied-states">
          {occupied.map((st) => (
            <li key={st.slot} data-testid={`occupied-state-${st.slot}`}>
              {t('war.occupiedStates.item', {
                state: `${t('war.state', { slot: st.slot })}${regionName(st.slot) ? ` (${regionName(st.slot)})` : ''}`,
                controller: tagOf(st.controller),
                owner: tagOf(st.owner),
              })}
            </li>
          ))}
        </ul>
      )}

      <h3>{t('war.theatre.title')}</h3>
      <div className="war-rule-card" data-testid="war-theatre">
        <p className="muted small">{t('war.theatre.note')}</p>
        <p className="small">
          {t('war.theatre.cap', { value: pct(constants.missionBudgetMaxBps, 0) })}
        </p>
        <p className="small">
          {t('war.theatre.attrition', {
            air: pct(constants.airAttritionRateBps, 0),
            naval: pct(constants.navalAttritionRateBps, 0),
          })}
        </p>
        <p className="muted small">{t('war.theatre.air')}</p>
        <ul className="tag-list">
          {war.airMissions.map((key) => (
            <li key={key}>{t(`war.theatre.air.${key}`)}</li>
          ))}
        </ul>
        <p className="muted small">{t('war.theatre.naval')}</p>
        <ul className="tag-list">
          {war.navalMissions.map((key) => (
            <li key={key}>{t(`war.theatre.naval.${key}`)}</li>
          ))}
        </ul>
      </div>

      <h3>{t('war.nuclear.title')}</h3>
      <div className="war-rule-card" data-testid="war-nuclear">
        <p className="muted small">{t('war.nuclear.note')}</p>
        <p className="small">
          {t('war.nuclear.cap', { value: num(constants.nuclearSurvivableCapWarheads) })}
        </p>
        <p className="small">{t('war.nuclear.formula')}</p>
        <p className="small" data-testid="nuclear-score" data-score={country.nuclearDeterrence}>
          {t('war.nuclear.score', {
            country: tagOf(selected),
            value: num(country.nuclearDeterrence),
          })}
        </p>
      </div>

      <h3>{t('war.supply.title')}</h3>
      <div className="war-rule-card" data-testid="war-supply">
        <p className="small">
          {t('war.supply.range', {
            hops: num(supply.maxRangeHops ?? 0),
            falloff: pct(supply.rangeFalloffPerHopBps ?? 0, 0),
          })}
        </p>
        <p className="small">
          {t('war.supply.corridor', {
            base: pct(supply.corridorBaseBps ?? 0, 0),
            bonus: pct(supply.corridorRailBonusBps ?? 0, 0),
          })}
        </p>
        <p className="small">
          {t('war.supply.cut', {
            drain: pct(supply.cutDrainPerDayBps ?? 0, 0),
            strength: num(supply.cutStrengthLossPerDay ?? 0),
          })}
        </p>
      </div>
    </section>
  );
}
