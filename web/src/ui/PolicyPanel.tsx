import { useI18n } from '../i18n';
import type { MirrorStore, MirrorState } from '../sim/mirror';
import type { PolicyCatalogEntry } from '../sim/types';
import { RejectionBanner } from './RejectionBanner';

function signedPct(pct: (bps: number, digits?: number) => string, bps: number): string {
  const formatted = pct(Math.abs(bps), 2);
  if (bps > 0) return `+${formatted}`;
  if (bps < 0) return `-${formatted}`;
  return formatted;
}

function effectLines(entry: PolicyCatalogEntry, t: (k: string, v?: Record<string, string | number>) => string, pct: (bps: number, digits?: number) => string, money: (cents: number, compact?: boolean) => string): string[] {
  const lines: string[] = [];
  const im = entry.immediate;
  if (im.stabilityBps !== 0) {
    lines.push(t('policy.effect.stability', { value: signedPct(pct, im.stabilityBps) }));
  }
  if (im.warSupportBps !== 0) {
    lines.push(t('policy.effect.warSupport', { value: signedPct(pct, im.warSupportBps) }));
  }
  if (im.treasury !== 0) {
    lines.push(t('policy.effect.treasury', { value: money(im.treasury) }));
  }
  if (im.taxCorpBps !== 0) {
    lines.push(t('policy.effect.taxCorp', { value: signedPct(pct, im.taxCorpBps) }));
  }
  if (im.taxPopBps !== 0) {
    lines.push(t('policy.effect.taxPop', { value: signedPct(pct, im.taxPopBps) }));
  }
  if (im.policyRateBps !== 0) {
    lines.push(t('policy.effect.policyRate', { value: signedPct(pct, im.policyRateBps) }));
  }
  const on = entry.ongoing;
  if (on.growthBps !== 0) {
    lines.push(t('policy.effect.growth', { value: signedPct(pct, on.growthBps) }));
  }
  if (on.inflationBps !== 0) {
    lines.push(t('policy.effect.inflation', { value: signedPct(pct, on.inflationBps) }));
  }
  if (on.stabilityPerMonthBps !== 0) {
    lines.push(t('policy.effect.stabilityMonth', { value: signedPct(pct, on.stabilityPerMonthBps) }));
  }
  if (on.spendingOffsetBps !== 0) {
    lines.push(t('policy.effect.spending', { value: signedPct(pct, on.spendingOffsetBps) }));
  }
  return lines;
}

export function PolicyPanel({ state, store }: { state: MirrorState; store: MirrorStore }) {
  const { t, num, pct, money } = useI18n();
  const projection = state.projection;
  if (!projection) return null;
  const country = projection.countries.find((c) => c.slot === state.selected);
  if (!country) return null;
  const catalogById = new Map(projection.policyCatalog.map((p) => [p.id, p]));
  const slotsTotal = projection.constants.policySlots;

  return (
    <section className="panel policy-panel" data-testid="policy-panel">
      <div className="panel-head">
        <h2>{t('policy.title')}</h2>
        <span className="muted small">
          {country.tag} · {t('policy.slots', { used: country.policies.length, total: slotsTotal })}
        </span>
      </div>
      <p className="muted small">{t('policy.note')}</p>
      <RejectionBanner state={state} panel="policy" />

      <div className="active-policies">
        <h3>{t('policy.active')}</h3>
        {country.policies.length === 0 ? (
          <p className="muted small" data-testid="policy-none">
            {t('policy.none')}
          </p>
        ) : (
          <ul className="plain-list">
            {country.policies.map((p) => {
              const entry = catalogById.get(p.id);
              const remaining = Math.max(0, p.untilTick - projection.tick);
              return (
                <li key={p.slot} data-testid={`active-policy-${p.id}`}>
                  <strong>{entry ? t(entry.key) : `#${p.id}`}</strong>{' '}
                  <span className="muted small">{t('policy.remaining', { days: remaining })}</span>
                </li>
              );
            })}
          </ul>
        )}
      </div>

      <div className="policy-list">
        {projection.policyCatalog.map((entry) => (
          <article className="policy-card" key={entry.id} data-testid={`policy-card-${entry.id}`}>
            <div className="policy-card-head">
              <h3>{t(entry.key)}</h3>
              <button
                type="button"
                className="btn primary small"
                data-testid={`policy-enact-${entry.id}`}
                disabled={state.status !== 'ready'}
                onClick={() =>
                  void store.submit({
                    action: 'enactPolicy',
                    country: country.slot,
                    policy: entry.id,
                  })
                }
              >
                {t('policy.enact')}
              </button>
            </div>
            <p className="muted small">
              {t('policy.ppCost', { pp: num(entry.costPp) })} · {t('policy.duration', { days: entry.durationDays })}
            </p>
            <dl className="effect-list">
              {effectLines(entry, t, pct, money).map((line) => (
                <dd key={line}>{line}</dd>
              ))}
            </dl>
          </article>
        ))}
      </div>
    </section>
  );
}
