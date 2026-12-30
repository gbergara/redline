// Full-screen national management workspace: dedicated Economy and Politics screens with the
// same authoritative projection and commands as the dock tabs, laid out for breadth and detail.

import { useEffect } from 'react';
import { useI18n } from '../i18n';
import type { MirrorState, MirrorStore } from '../sim/mirror';
import { sound } from '../audio/sound';
import { EconomyPanel } from './EconomyPanel';
import { PoliticsPanel } from './PoliticsPanel';
import { RegionsPanel } from './RegionsPanel';
import { StrategicPanel } from './StrategicPanel';
import { BrandMark } from './brandMark';
import { Icon, type IconName } from './icons';
import { uiStore, useUi } from './uiState';

const SECTIONS: Array<{ id: 'economy' | 'politics' | 'regions' | 'strategic'; key: string; icon: IconName; testId: string }> = [
  { id: 'economy', key: 'national.section.economy', icon: 'treasury', testId: 'national-nav-economy' },
  { id: 'politics', key: 'national.section.politics', icon: 'politics', testId: 'national-nav-politics' },
  { id: 'regions', key: 'national.section.regions', icon: 'globe', testId: 'national-nav-regions' },
  { id: 'strategic', key: 'national.section.strategic', icon: 'radar', testId: 'national-nav-strategic' },
];

export function NationalCommandCenter(props: { state: MirrorState; store: MirrorStore }) {
  const { state, store } = props;
  const { t } = useI18n();
  const ui = useUi();
  const open = ui.nationalOpen;

  useEffect(() => {
    if (!open) return undefined;
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape' && !document.querySelector('.infotip.open')) {
        ev.preventDefault();
        uiStore.closeNational();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open]);

  if (!open) return null;
  const country = state.projection?.countries.find((c) => c.slot === state.selected);

  return (
    <div className="national-backdrop" role="dialog" aria-modal="true" aria-label={t('national.title')} data-testid="national-center">
      <div className="national-shell">
        <header className="national-head">
          <div className="national-title">
            <BrandMark size={34} />
            <div>
              <span className="national-eyebrow">{t('national.eyebrow')}</span>
              <h2>{t('national.title')}</h2>
              <p>{country ? `${country.tag} · ${t(`country.${country.tag}`)} · ${t('national.simDate')}` : t('national.subtitle')}</p>
            </div>
          </div>
          <div className="national-head-right">
            <span className="national-live"><i /> {t('national.live')}</span>
            <button type="button" className="btn small" data-testid="national-close" onClick={() => { sound.play('click'); uiStore.closeNational(); }}>
              <Icon name="close" size={13} /> {t('common.close')}
            </button>
          </div>
        </header>
        <nav className="national-nav" aria-label={t('national.sections')}>
          {SECTIONS.map((s) => (
            <button
              key={s.id}
              type="button"
              className={`national-nav-btn ${ui.nationalSection === s.id ? 'active' : ''}`}
              data-testid={s.testId}
              aria-pressed={ui.nationalSection === s.id}
              onClick={() => { sound.play('click'); uiStore.setNationalSection(s.id); }}
            >
              <Icon name={s.icon} size={16} />
              <span>{t(s.key)}</span>
            </button>
          ))}
        </nav>
        <div className="national-body" data-testid="national-body">
          {ui.nationalSection === 'economy'
            ? <EconomyPanel wide />
            : ui.nationalSection === 'regions'
              ? <RegionsPanel onSelectSlot={(slot) => store.setSelected(slot)} />
              : ui.nationalSection === 'strategic'
                ? <StrategicPanel />
                : <PoliticsPanel state={state} store={store} wide />}
        </div>
      </div>
    </div>
  );
}
