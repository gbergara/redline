import { useI18n } from '../i18n';
import { Icon } from './icons';
import { Flag } from './Flag';
import { Portrait } from './Portrait';
import { leaderFor } from '../campaign/roster';
import { uiStore } from './uiState';
import type { MirrorState } from '../sim/mirror';

export function Hud({ state }: { state: MirrorState }) {
  const { t, num, pct, money, date } = useI18n();
  const lastBytes = num(state.lastDeltaBytes);
  const projection = state.projection;
  const country = projection?.countries.find((c) => c.slot === state.selected) ?? null;
  const meta = country ? projection?.campaign?.catalog?.countries?.find((c) => c.tag === country.tag) : null;
  const leader = country ? leaderFor(country.tag, meta) : null;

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
          <span className="hud-label"><Icon name="calendar" size={11} />{t('hud.date')}</span>
          <span className="hud-value" data-testid="hud-date">
            {date(state.tick)}
          </span>
          <span className="hud-sub" data-testid="hud-tick">
            {t('hud.tick', { tick: state.tick })}
          </span>
        </div>
        <div className="hud-item hud-leader-item">
          {country && <Flag tag={country.tag} size={22} />}
          {leader && <Portrait character={leader} size={40} eager onClick={() => uiStore.openCharacter(leader.id)} title={leader.name} />}
          <div className="hud-leader-text">
            <span className="hud-label"><Icon name="globe" size={11} />{t('hud.selectedCountry')}</span>
            <span className="hud-value" data-testid="hud-country">
              {country ? `${country.tag} — ${t(`country.${country.tag}`)}` : t('common.none')}
            </span>
            {leader && <span className="hud-leader-name">{leader.name} · {leader.title}</span>}
            <span className="hud-sub" data-testid="hud-seed">
              {state.header ? t('hud.seed', { seed: state.header.seed }) : t('common.none')}
            </span>
          </div>
        </div>
        <div className="hud-item">
          <span className="hud-label"><Icon name="radar" size={11} />{t('app.title')}</span>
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
            <span className="hud-label"><Icon name="treasury" size={11} />{t('hud.treasury')}</span>
            <span className="stat-value" data-testid="hud-treasury" data-value={country.treasury}>
              {money(country.treasury, true)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label"><Icon name="debt" size={11} />{t('hud.debt')}</span>
            <span className="stat-value" data-testid="hud-debt">
              {money(country.debt, true)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label"><Icon name="debtRatio" size={11} />{t('hud.debtRatio')}</span>
            <span className="stat-value" data-testid="hud-debt-ratio">
              {pct(country.debtRatioBps)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label"><Icon name="inflation" size={11} />{t('hud.inflation')}</span>
            <span className="stat-value" data-testid="hud-inflation">
              {pct(country.inflationAnnualBps)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label"><Icon name="stability" size={11} />{t('hud.stability')}</span>
            <span className="stat-value" data-testid="hud-stability">
              {pct(country.stabilityBps)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label"><Icon name="warSupport" size={11} />{t('hud.warSupport')}</span>
            <span className="stat-value" data-testid="hud-war-support">
              {pct(country.warSupportBps)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label"><Icon name="pp" size={11} />{t('hud.pp')}</span>
            <span className="stat-value" data-testid="hud-pp">
              {num(country.pp)}
            </span>
          </div>
          <div className="stat">
            <span className="hud-label"><Icon name="policyRate" size={11} />{t('hud.policyRate')}</span>
            <span className="stat-value" data-testid="hud-policy-rate">
              {pct(country.policyRateBps)}
            </span>
          </div>
        </div>
      )}
    </section>
  );
}
