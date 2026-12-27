import { useI18n } from '../i18n';
import type { MirrorState } from '../sim/mirror';

export function Hud({ state }: { state: MirrorState }) {
  const { t, num, pct, money, date } = useI18n();
  const lastBytes = num(state.lastDeltaBytes);
  const projection = state.projection;
  const country = projection?.countries.find((c) => c.slot === state.selected) ?? null;

  return (
    <section
      className="panel hud"
      data-testid="hud"
      data-tick={String(state.tick)}
      data-status={state.status}
      data-delta-rev-before={state.lastDelta ? String(state.lastDelta.revBefore) : ''}
      data-delta-rev-after={state.lastDelta ? String(state.lastDelta.revAfter) : ''}
      data-delta-rows={state.lastDelta ? String(state.lastDelta.changedRows) : ''}
      data-delta-fenced={state.lastDelta ? String(state.lastDelta.fenced) : ''}
      aria-label={t('hud.selectedCountry')}
    >
      <div className="hud-row hud-top">
        <div className="hud-item">
          <span className="hud-label">{t('hud.date')}</span>
          <span className="hud-value" data-testid="hud-date">
            {date(state.tick)}
          </span>
          <span className="hud-sub" data-testid="hud-tick">
            {t('hud.tick', { tick: state.tick })}
          </span>
        </div>
        <div className="hud-item">
          <span className="hud-label">{t('hud.selectedCountry')}</span>
          <span className="hud-value" data-testid="hud-country">
            {country ? `${country.tag} — ${t(`country.${country.tag}`)}` : t('common.none')}
          </span>
          <span className="hud-sub" data-testid="hud-seed">
            {state.header ? t('hud.seed', { seed: state.header.seed }) : t('common.none')}
          </span>
        </div>
        <div className="hud-item">
          <span className="hud-label">{t('app.title')}</span>
          <span className="hud-value hud-status" data-testid="sim-status">
            {state.status === 'ready'
              ? t('app.ready')
              : state.status === 'loading'
                ? t('app.loading')
                : t('app.failed', { code: state.errorCode ?? 'sim.error' })}
          </span>
          <span className="hud-sub">
            {state.lastHash ? `${state.lastHash.slice(0, 10)} · ${lastBytes}` : t('common.none')}
          </span>
        </div>
      </div>

      {country && projection && (
        <div className="hud-row hud-stats">
          <div className="stat">
            <span className="hud-label">{t('hud.treasury')}</span>
            <span className="stat-value" data-testid="hud-treasury">
              {money(country.treasury, true)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label">{t('hud.debt')}</span>
            <span className="stat-value" data-testid="hud-debt">
              {money(country.debt, true)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label">{t('hud.debtRatio')}</span>
            <span className="stat-value" data-testid="hud-debt-ratio">
              {pct(country.debtRatioBps)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label">{t('hud.inflation')}</span>
            <span className="stat-value" data-testid="hud-inflation">
              {pct(country.inflationAnnualBps)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label">{t('hud.stability')}</span>
            <span className="stat-value" data-testid="hud-stability">
              {pct(country.stabilityBps)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label">{t('hud.warSupport')}</span>
            <span className="stat-value" data-testid="hud-war-support">
              {pct(country.warSupportBps)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label">{t('hud.pp')}</span>
            <span className="stat-value" data-testid="hud-pp">
              {num(country.pp)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label">{t('hud.policyRate')}</span>
            <span className="stat-value" data-testid="hud-policy-rate">
              {pct(country.policyRateBps)}
            </span>
          </div>
        </div>
      )}
    </section>
  );
}
