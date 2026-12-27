import { useState } from 'react';
import { useI18n } from '../i18n';
import type { Projection } from '../sim/types';
import { TokenGroup } from '../tokens/TokenSvg';
import type { Palette } from '../tokens/tokens';

interface Region {
  slot: number;
  tag: string;
  points: [number, number][];
  center: [number, number];
}

// Stylised twelve-nation theatre layout (clean-room shapes, not a geographic projection).
const REGIONS: Region[] = [
  { slot: 0, tag: 'USA', center: [150, 165], points: [[40, 90], [245, 80], [260, 150], [235, 250], [90, 250], [50, 190]] },
  { slot: 1, tag: 'CHN', center: [765, 185], points: [[665, 90], [860, 100], [880, 220], [800, 280], [690, 260], [660, 180]] },
  { slot: 2, tag: 'RUS', center: [510, 115], points: [[400, 50], [640, 60], [650, 150], [560, 180], [420, 170], [380, 110]] },
  { slot: 3, tag: 'DEU', center: [455, 260], points: [[400, 220], [500, 215], [510, 300], [410, 305]] },
  { slot: 4, tag: 'JPN', center: [830, 345], points: [[790, 300], [890, 300], [890, 380], [800, 390], [770, 350]] },
  { slot: 5, tag: 'GBR', center: [310, 248], points: [[270, 205], [360, 200], [365, 285], [285, 295], [255, 260]] },
  { slot: 6, tag: 'FRA', center: [330, 355], points: [[270, 310], [390, 305], [400, 400], [290, 405], [260, 360]] },
  { slot: 7, tag: 'IND', center: [620, 355], points: [[560, 300], [680, 295], [690, 400], [600, 415], [550, 370]] },
  { slot: 8, tag: 'BRA', center: [255, 470], points: [[170, 410], [340, 405], [350, 520], [200, 530], [160, 470]] },
  { slot: 9, tag: 'TUR', center: [462, 355], points: [[410, 320], [520, 315], [525, 385], [425, 395], [400, 360]] },
  { slot: 10, tag: 'POL', center: [578, 268], points: [[525, 225], [620, 220], [630, 305], [535, 310]] },
  { slot: 11, tag: 'ZAF', center: [462, 478], points: [[400, 430], [530, 425], [535, 520], [415, 530], [390, 480]] },
];

type FillMode = 'bloc' | 'debtRatio' | 'stability';

const PALETTE_HEX: Record<Palette, string> = {
  amber: '#e6a84a',
  teal: '#49b0a3',
  crimson: '#e35863',
};
const NEUTRAL = '#b7c0c7';

function blocPalette(projection: Projection, slot: number): Palette | null {
  const inBloc = (tag: string) => projection.blocs.some((b) => b.tag === tag && b.members.includes(slot));
  if (inBloc('EU')) return 'amber';
  if (inBloc('NATO')) return 'teal';
  if (inBloc('BRICS')) return 'crimson';
  return null;
}

function fillFor(mode: FillMode, projection: Projection, slot: number): string {
  const c = projection.countries.find((x) => x.slot === slot);
  if (!c) return NEUTRAL;
  if (mode === 'bloc') {
    const pal = blocPalette(projection, slot);
    return pal ? PALETTE_HEX[pal] : NEUTRAL;
  }
  if (mode === 'debtRatio') {
    if (c.debtRatioBps >= projection.constants.restructuringGateBps) return PALETTE_HEX.crimson;
    if (c.debtRatioBps >= 5000) return PALETTE_HEX.amber;
    return PALETTE_HEX.teal;
  }
  if (c.stabilityBps >= 6500) return PALETTE_HEX.teal;
  if (c.stabilityBps >= 5500) return PALETTE_HEX.amber;
  return PALETTE_HEX.crimson;
}

export function MapView(props: {
  projection: Projection;
  selected: number;
  onSelect: (slot: number) => void;
}) {
  const { projection, selected, onSelect } = props;
  const { t, pct } = useI18n();
  const [mode, setMode] = useState<FillMode>('bloc');
  const [hover, setHover] = useState<number | null>(null);

  const selectedCountry = projection.countries.find((c) => c.slot === selected);
  const front = projection.fronts[0];
  const regionOf = (slot: number) => REGIONS.find((r) => r.slot === slot);

  return (
    <section className="panel map-panel" data-testid="map">
      <div className="panel-head">
        <h2>{t('map.title')}</h2>
        <div className="segmented" role="group" aria-label={t('map.fill')}>
          {(['bloc', 'debtRatio', 'stability'] as FillMode[]).map((m) => (
            <button
              key={m}
              type="button"
              className={`chip ${mode === m ? 'active' : ''}`}
              aria-pressed={mode === m}
              data-testid={`map-fill-${m}`}
              onClick={() => setMode(m)}
            >
              {t(`map.fill.${m}`)}
            </button>
          ))}
        </div>
      </div>

      <svg
        className="map-svg"
        viewBox="0 0 960 600"
        role="img"
        aria-label={t('map.aria')}
        data-testid="map-svg"
      >
        <rect x="0" y="0" width="960" height="600" rx="18" className="map-sea" />
        {REGIONS.map((r) => {
          const isSelected = r.slot === selected;
          const isHover = hover === r.slot;
          const fill = fillFor(mode, projection, r.slot);
          return (
            <g
              key={r.tag}
              className={`map-region ${isSelected ? 'selected' : ''} ${isHover ? 'hover' : ''}`}
              data-testid={`map-region-${r.tag}`}
              data-country={r.tag}
              role="button"
              tabIndex={0}
              aria-label={t('map.selected', { tag: r.tag, name: t(`country.${r.tag}`) })}
              onClick={() => onSelect(r.slot)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  onSelect(r.slot);
                }
              }}
              onMouseEnter={() => setHover(r.slot)}
              onMouseLeave={() => setHover((h) => (h === r.slot ? null : h))}
              onFocus={() => setHover(r.slot)}
              onBlur={() => setHover((h) => (h === r.slot ? null : h))}
            >
              <polygon points={r.points.map((p) => p.join(',')).join(' ')} fill={fill} />
              <text x={r.center[0]} y={r.center[1] + 4} textAnchor="middle" className="map-tag">
                {r.tag}
              </text>
            </g>
          );
        })}

        {/* Inline SVG unit counters from the single TOKENS table. */}
        {front && (
          <g className="map-front" data-testid="map-front-counters" pointerEvents="none">
            {(() => {
              const ra = regionOf(front.a);
              const rb = regionOf(front.b);
              if (!ra || !rb) return null;
              return (
                <>
                  <line
                    x1={ra.center[0]}
                    y1={ra.center[1]}
                    x2={rb.center[0]}
                    y2={rb.center[1]}
                    className={`front-line ${front.status !== 0 ? 'broken' : ''}`}
                  />
                  <TokenGroup
                    id="mbt"
                    palette="amber"
                    x={ra.center[0] + 36}
                    y={ra.center[1] + 26}
                    scale={0.42}
                  />
                  <TokenGroup
                    id="mbt"
                    palette="teal"
                    x={rb.center[0] - 34}
                    y={rb.center[1] + 28}
                    scale={0.42}
                  />
                </>
              );
            })()}
          </g>
        )}
      </svg>

      <div className="map-footer">
        <p className="map-selected" data-testid="map-selected">
          {selectedCountry
            ? t('map.selected', {
                tag: selectedCountry.tag,
                name: t(`country.${selectedCountry.tag}`),
              })
            : t('map.hint')}
        </p>
        {front && (
          <p className="muted small" data-testid="map-front-status">
            {t('map.front')} ·{' '}
            {t(front.status === 0 ? 'front.intact' : 'front.broken')} ·{' '}
            {t('front.strength')} {pct(front.strengthA, 0)} / {pct(front.strengthB, 0)}
          </p>
        )}
        {mode !== 'bloc' && (
          <p className="legend-line small">
            <span>{t('map.legend.low')}</span>
            <span className="legend-swatch" style={{ background: PALETTE_HEX.teal }} />
            <span className="legend-swatch" style={{ background: PALETTE_HEX.amber }} />
            <span className="legend-swatch" style={{ background: PALETTE_HEX.crimson }} />
            <span>{t('map.legend.high')}</span>
          </p>
        )}
        {mode === 'bloc' && (
          <p className="legend-line small">
            <span className="legend-swatch" style={{ background: PALETTE_HEX.teal }} />
            {t('bloc.NATO')}
            <span className="legend-swatch" style={{ background: PALETTE_HEX.amber }} />
            {t('bloc.EU')}
            <span className="legend-swatch" style={{ background: PALETTE_HEX.crimson }} />
            {t('bloc.BRICS')}
            <span className="legend-swatch" style={{ background: NEUTRAL }} />
            {t('bloc.none')}
          </p>
        )}
      </div>
    </section>
  );
}
