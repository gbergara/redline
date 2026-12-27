import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import type { MirrorStore, MirrorState } from '../sim/mirror';

export function Controls(props: {
  state: MirrorState;
  store: MirrorStore;
  autoRun: boolean;
  onAutoRun: (on: boolean) => void;
}) {
  const { state, store, autoRun, onAutoRun } = props;
  const { t } = useI18n();
  const [seedText, setSeedText] = useState(String(state.header?.seed ?? 42));

  useEffect(() => {
    if (state.header) setSeedText(String(state.header.seed));
  }, [state.header?.seed]);

  const ready = state.status === 'ready';
  const busy = state.advancing;

  return (
    <section className="panel controls" data-testid="controls">
      <div className="panel-head">
        <h2>{t('controls.title')}</h2>
        <span className="muted small" data-testid="auto-status">
          {autoRun ? t('controls.autoOn') : t('controls.autoOff')}
          {busy ? ` · ${t('controls.pending')}` : ''}
        </span>
      </div>
      <div className="button-row">
        <button
          type="button"
          className="btn primary"
          data-testid="advance-day"
          disabled={!ready || busy}
          onClick={() => void store.advance(1)}
        >
          {t('controls.advanceDay')}
        </button>
        <button
          type="button"
          className="btn"
          data-testid="advance-week"
          disabled={!ready || busy}
          onClick={() => void store.advance(7)}
        >
          {t('controls.advanceWeek')}
        </button>
        <button
          type="button"
          className={`btn ${autoRun ? 'active' : ''}`}
          data-testid="auto-run"
          disabled={!ready}
          aria-pressed={autoRun}
          onClick={() => onAutoRun(!autoRun)}
        >
          {t('controls.auto')}
        </button>
        <button
          type="button"
          className="btn"
          data-testid="pause"
          disabled={!autoRun}
          onClick={() => onAutoRun(false)}
        >
          {t('controls.pause')}
        </button>
      </div>
      <div className="button-row new-campaign">
        <label className="field">
          <span>{t('controls.seed')}</span>
          <input
            type="number"
            inputMode="numeric"
            data-testid="seed-input"
            value={seedText}
            onChange={(e) => setSeedText(e.target.value)}
          />
        </label>
        <button
          type="button"
          className="btn"
          data-testid="new-campaign"
          disabled={state.status === 'loading'}
          onClick={() => {
            const parsed = Number.parseInt(seedText, 10);
            const seed = Number.isFinite(parsed) && parsed >= 0 ? parsed : 42;
            onAutoRun(false);
            void store.init(seed);
          }}
        >
          {t('controls.newCampaign')}
        </button>
      </div>
    </section>
  );
}
