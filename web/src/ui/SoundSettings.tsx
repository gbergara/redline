// Audio controls: master mute + 0–100 master volume, separate interface / effects / ambience
// buses and the optional ambient drone. Used on the landing page and in the in-game top bar.
// Every change applies immediately and is persisted in the UI preferences store.

import { useI18n } from '../i18n';
import { sound } from '../audio/sound';
import { uiStore, useUi } from './uiState';
import { Icon } from './icons';

export function SoundSettings(props: { compact?: boolean; testPrefix?: string }) {
  const { t } = useI18n();
  const ui = useUi();
  const pre = props.testPrefix ?? 'audio';
  const pct = (v: number) => Math.round(v * 100);
  return (
    <div className={`audio-settings ${props.compact ? 'compact' : ''}`} data-testid={`${pre}-settings`}>
      <div className="audio-row audio-master">
        <button
          type="button"
          className={`chip ${ui.soundMuted ? '' : 'active'}`}
          data-testid={`${pre}-master-mute`}
          aria-pressed={ui.soundMuted}
          onClick={() => { uiStore.setSoundMuted(!ui.soundMuted); if (ui.soundMuted) sound.play('click'); }}
        >
          <Icon name="sliders" size={13} /> {t(ui.soundMuted ? 'audio.muted' : 'audio.master')}
        </button>
        <input
          type="range" min="0" max="100" step="1"
          value={pct(ui.soundVolume)}
          aria-label={t('audio.masterVolume')}
          data-testid={`${pre}-master-volume`}
          onChange={(e) => { uiStore.setSoundVolume(Number(e.target.value) / 100); sound.play('click'); }}
        />
        <span className="audio-value" data-testid={`${pre}-master-value`}>{pct(ui.soundVolume)}</span>
      </div>
      <div className="audio-row">
        <label className="audio-label" htmlFor={`${pre}-ui`}>{t('audio.interface')}</label>
        <input id={`${pre}-ui`} type="range" min="0" max="100" step="1" value={pct(ui.uiVolume)} data-testid={`${pre}-ui-volume`}
          onChange={(e) => { uiStore.setUiVolume(Number(e.target.value) / 100); sound.play('click'); }} />
        <span className="audio-value">{pct(ui.uiVolume)}</span>
      </div>
      <div className="audio-row">
        <label className="audio-label" htmlFor={`${pre}-fx`}>{t('audio.effects')}</label>
        <input id={`${pre}-fx`} type="range" min="0" max="100" step="1" value={pct(ui.effectsVolume)} data-testid={`${pre}-effects-volume`}
          onChange={(e) => { uiStore.setEffectsVolume(Number(e.target.value) / 100); sound.play('order'); }} />
        <span className="audio-value">{pct(ui.effectsVolume)}</span>
      </div>
      <div className="audio-row">
        <label className="audio-label" htmlFor={`${pre}-amb`}>{t('audio.ambience')}</label>
        <input id={`${pre}-amb`} type="range" min="0" max="100" step="1" value={pct(ui.ambienceVolume)} data-testid={`${pre}-ambience-volume`}
          onChange={(e) => { uiStore.setAmbienceVolume(Number(e.target.value) / 100); sound.play('click'); }} />
        <span className="audio-value">{pct(ui.ambienceVolume)}</span>
      </div>
      <div className="audio-row audio-drone">
        <button
          type="button"
          className={`chip ${ui.musicOn ? 'active' : ''}`}
          aria-pressed={ui.musicOn}
          data-testid={`${pre}-ambience-toggle`}
          onClick={() => { uiStore.setMusicOn(!ui.musicOn); sound.play('click'); }}
        >
          <Icon name={ui.musicOn ? 'pause' : 'play'} size={12} /> {t('audio.drone')}
        </button>
        <span className="audio-note">{t('audio.note')}</span>
      </div>
    </div>
  );
}
