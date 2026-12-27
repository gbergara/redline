import { useState } from 'react';
import { useI18n } from '../i18n';
import { TokenSvg } from './TokenSvg';
import { UnitShowcase } from './UnitShowcase';
import { PALETTES, PALETTE_IDS, UNIT_IDS, type Palette } from './tokens';

export function TokenLab() {
  const { t } = useI18n();
  const [palette, setPalette] = useState<Palette>('amber');
  const [motion, setMotion] = useState(true);

  return (
    <section className="panel tokenlab" data-testid="tokenlab">
      <div className="panel-head">
        <h2>{t('tokenlab.title')}</h2>
        <p className="muted">{t('tokenlab.subtitle')}</p>
      </div>

      <div className="tokenlab-controls">
        <div className="control-group" role="group" aria-label={t('tokenlab.palette')}>
          <span className="control-label">{t('tokenlab.palette')}</span>
          {PALETTE_IDS.map((p) => (
            <button
              key={p}
              type="button"
              className={`chip ${palette === p ? 'active' : ''}`}
              aria-pressed={palette === p}
              data-testid={`palette-${p}`}
              onClick={() => setPalette(p)}
            >
              <span
                className="swatch"
                style={{
                  background: PALETTES[p].body,
                  borderColor: PALETTES[p].shade,
                }}
                aria-hidden="true"
              />
              {t(`tokenlab.palette.${p}`)}
            </button>
          ))}
        </div>
        <div className="control-group">
          <span className="control-label">{t('tokenlab.motion')}</span>
          <button
            type="button"
            className={`chip ${motion ? 'active' : ''}`}
            aria-pressed={motion}
            data-testid="tokenlab-motion"
            onClick={() => setMotion((m) => !m)}
          >
            {motion ? t('tokenlab.motion.on') : t('tokenlab.motion.off')}
          </button>
        </div>
      </div>

      <p className="muted small">{t('tokenlab.reduced')}</p>

      <div className={`token-grid ${motion ? 'tokens-motion-on' : 'tokens-motion-off'}`}>
        {UNIT_IDS.map((id) => (
          <article className="token-card" key={id}>
            <h3>{t(`tokenlab.unit.${id}`)}</h3>
            <div className="token-sizes">
              <div className="token-cell">
                <span className="token-caption">{t('tokenlab.size.native')}</span>
                <div data-testid={`token-${id}-24`} className="token-small">
                  <TokenSvg id={id} palette={palette} size={24} motion={motion} label={t(`tokenlab.unit.${id}`)} />
                </div>
              </div>
              <div className="token-cell token-cell-large">
                <span className="token-caption">{t('tokenlab.size.large')}</span>
                <div data-testid={`token-${id}-large`}>
                  <TokenSvg id={id} palette={palette} size={240} motion={motion} label={t(`tokenlab.unit.${id}`)} />
                </div>
              </div>
            </div>
            <p className="muted small">{t('tokenlab.design')}</p>
          </article>
        ))}
      </div>

      <UnitShowcase />
    </section>
  );
}
