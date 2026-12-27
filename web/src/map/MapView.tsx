import { Component, Suspense, lazy, useEffect, useState, type ReactNode } from 'react';
import { useI18n } from '../i18n';
import type { Projection } from '../sim/types';
import { TokenGroup } from '../tokens/TokenSvg';
import {
  MAP_HEIGHT,
  MAP_WIDTH,
  NEUTRAL,
  PALETTE_HEX,
  REGIONS,
  fillFor,
  regionOf,
  type FillMode,
} from './mapData';

const LazyPixiMap = lazy(() => import('./PixiMap'));

type MapEngine = 'loading' | 'pixi' | 'svg';

class PixiBoundary extends Component<{ onError: () => void; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch() {
    this.props.onError();
  }

  render() {
    return this.state.failed ? null : this.props.children;
  }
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
  const [engine, setEngine] = useState<MapEngine>('loading');
  const [wantPixi, setWantPixi] = useState(false);

  // Lazy-load Pixi after first paint so the inline SVG map is never blocked.
  useEffect(() => {
    if (wantPixi) return;
    const timer = window.setTimeout(() => setWantPixi(true), 0);
    return () => window.clearTimeout(timer);
  }, [wantPixi]);

  const selectedCountry = projection.countries.find((c) => c.slot === selected);
  const front = projection.fronts[0];
  const usePixi = engine === 'pixi';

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

      <div
        className="map-stage"
        data-testid="map-stage"
        data-map-engine={engine}
        style={{ aspectRatio: `${MAP_WIDTH} / ${MAP_HEIGHT}` }}
      >
        {wantPixi && engine !== 'svg' && (
          <PixiBoundary onError={() => setEngine('svg')}>
            <Suspense fallback={null}>
              <LazyPixiMap
                projection={projection}
                selected={selected}
                mode={mode}
                ariaLabel={t('map.aria')}
                onSelect={onSelect}
                onHover={setHover}
                onReady={() => setEngine('pixi')}
                onFallback={() => setEngine('svg')}
              />
            </Suspense>
          </PixiBoundary>
        )}

        <svg
          className={`map-svg ${usePixi ? 'map-overlay' : ''}`}
          viewBox={`0 0 ${MAP_WIDTH} ${MAP_HEIGHT}`}
          role="img"
          aria-label={t('map.aria')}
          data-testid="map-svg"
        >
          {REGIONS.map((r) => {
            const isSelected = r.slot === selected;
            const isHover = hover === r.slot;
            const fill = usePixi ? 'transparent' : fillFor(mode, projection, r.slot);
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
                {!usePixi && (
                  <text x={r.center[0]} y={r.center[1] + 4} textAnchor="middle" className="map-tag">
                    {r.tag}
                  </text>
                )}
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
      </div>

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
