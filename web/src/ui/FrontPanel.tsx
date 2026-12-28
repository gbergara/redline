import { useI18n } from '../i18n';
import type { MirrorStore, MirrorState } from '../sim/mirror';
import { RejectionBanner } from './RejectionBanner';
import { HelpButton } from './HelpButton';

const POSTURE_KEYS = ['posture.hold', 'posture.push', 'posture.encircle', 'posture.withdraw', 'posture.reinforce'];

export function FrontPanel({ state, store }: { state: MirrorState; store: MirrorStore }) {
  const { t, pct, num } = useI18n();
  const projection = state.projection;
  if (!projection) return null;
  const front = projection.fronts[0];
  const tagOf = (slot: number) => projection.countries.find((c) => c.slot === slot)?.tag ?? `#${slot}`;

  return (
    <section className="panel front-panel" data-testid="front-panel">
      <div className="panel-head">
        <h2>{t('front.title')}</h2>
        {front && (
          <span className={`badge ${front.status === 0 ? 'ok' : 'broken'}`} data-testid="front-status">
            {t(front.status === 0 ? 'front.intact' : 'front.broken')}
          </span>
        )}
        <HelpButton chapter="battle" />
      </div>
      <RejectionBanner state={state} panel="front" />
      {!front ? (
        <p className="muted small">{t('front.none')}</p>
      ) : (
        <>
          <table className="front-table">
            <thead>
              <tr>
                <th />
                <th>{t('front.attacker')}</th>
                <th>{t('front.defender')}</th>
              </tr>
            </thead>
            <tbody>
              <tr>
                <th>{t('front.side')}</th>
                <td data-testid="front-a">
                  {tagOf(front.a)} — {t(`country.${tagOf(front.a)}`)}
                </td>
                <td data-testid="front-b">
                  {tagOf(front.b)} — {t(`country.${tagOf(front.b)}`)}
                </td>
              </tr>
              <tr>
                <th>{t('front.strength')}</th>
                <td data-testid="front-strength-a">{pct(front.strengthA)}</td>
                <td data-testid="front-strength-b">{pct(front.strengthB)}</td>
              </tr>
              <tr>
                <th>{t('front.supply')}</th>
                <td data-testid="front-supply-a">{pct(front.supplyA)}</td>
                <td data-testid="front-supply-b">{pct(front.supplyB)}</td>
              </tr>
              <tr>
                <th>{t('war.front.anchors')}</th>
                <td data-testid="front-anchor-a">{t('war.state', { slot: front.stateA })}</td>
                <td data-testid="front-anchor-b">{t('war.state', { slot: front.stateB })}</td>
              </tr>
              <tr>
                <th>{t('war.front.reserves')}</th>
                <td data-testid="front-reserves-a" data-value={String(front.reservesA)}>
                  {num(front.reservesA)}
                </td>
                <td data-testid="front-reserves-b" data-value={String(front.reservesB)}>
                  {num(front.reservesB)}
                </td>
              </tr>
              <tr>
                <th>{t('war.front.network')}</th>
                <td data-testid="front-network-a">{pct(front.networkSupplyA)}</td>
                <td data-testid="front-network-b">{pct(front.networkSupplyB)}</td>
              </tr>
              <tr>
                <th>{t('war.front.stateSupply')}</th>
                <td data-testid="front-state-supply-a">{pct(front.stateSupplyA)}</td>
                <td data-testid="front-state-supply-b">{pct(front.stateSupplyB)}</td>
              </tr>
            </tbody>
          </table>

          <div className="posture-row" role="group" aria-label={t('front.posture')}>
            <span className="control-label">{t('front.posture')}</span>
            {POSTURE_KEYS.slice(0, projection.constants.postureCount).map((key, posture) => (
              <button
                key={key}
                type="button"
                className={`chip ${front.posture === posture ? 'active' : ''}`}
                aria-pressed={front.posture === posture}
                data-testid={`front-posture-${posture}`}
                disabled={state.status !== 'ready' || front.status !== 0}
                onClick={() =>
                  void store.submit({
                    action: 'setFrontPosture',
                    front: front.slot,
                    posture,
                  })
                }
              >
                {t(key)}
              </button>
            ))}
          </div>
        </>
      )}
    </section>
  );
}
