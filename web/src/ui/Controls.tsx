import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import { Icon } from './icons';
import { sound } from '../audio/sound';
import { uiStore, useUi } from './uiState';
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
  const ui = useUi();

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
          <Icon name="stepDay" size={14} />
          {t('controls.advanceDay')}
        </button>
        <button
          type="button"
          className="btn"
          data-testid="advance-week"
          disabled={!ready || busy}
          onClick={() => void store.advance(7)}
        >
          <Icon name="stepWeek" size={14} />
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
          <Icon name={autoRun ? 'pause' : 'play'} size={13} />
          {t('controls.auto')}
        </button>
        <button
          type="button"
          className="btn"
          data-testid="pause"
          disabled={!autoRun}
          onClick={() => onAutoRun(false)}
        >
          <Icon name="pause" size={13} />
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
          <Icon name="refresh" size={13} />
          {t('controls.newCampaign')}
        </button>
      </div>
      <p className="muted small shortcuts-hint" data-testid="shortcuts-hint">{t('controls.shortcutsHint')}</p>
      <div className="sound-row" data-testid="sound-controls">
        <span className="control-label">{t('sound.title')}</span>
        <button type="button" className={`chip ${!ui.soundMuted ? 'active' : ''}`} data-testid="sound-enable" aria-pressed={!ui.soundMuted} onClick={() => { uiStore.setSoundMuted(false); sound.play('click'); }}>{t('sound.on')}</button>
        <button type="button" className={`chip ${ui.soundMuted ? 'active' : ''}`} data-testid="sound-mute" aria-pressed={ui.soundMuted} onClick={() => uiStore.setSoundMuted(true)}>{t('sound.off')}</button>
        <button type="button" className={`chip ${ui.musicOn ? 'active' : ''}`} data-testid="music-toggle" aria-pressed={ui.musicOn} onClick={() => { uiStore.setMusicOn(!ui.musicOn); sound.play('click'); }}>{t('sound.music')}</button>
        <input type="range" min="0" max="1" step="0.05" value={ui.soundVolume} aria-label={t('sound.volume')} data-testid="sound-volume" onChange={(e) => uiStore.setSoundVolume(Number(e.target.value))} />
      </div>
    </section>
  );
}
