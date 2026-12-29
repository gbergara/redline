import { Component, Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { useI18n } from '../i18n';
import type { Projection } from '../sim/types';
import { loadWorld } from './assets';
import { formatLatLon } from './camera';
import { buildLut, MODE_HEX } from './palette';
import { useCampaign } from '../campaign/CampaignContext';
import { useUi } from '../ui/uiState';
import { activeSlotFor, hostileFront, unitSpeed } from '../campaign/logic';
import { battleAssessment } from '../campaign/battle';
import { RUS_POL_FRONT_ANCHOR, makeRoute, routeLength } from '../campaign/geo';
import { Icon } from '../ui/icons';
import { sound } from '../audio/sound';
import { HelpButton } from '../ui/HelpButton';
import type {
  Atmosphere,
  CameraView,
  MapDiagnostics,
  MapEngine,
  MapMode,
  MapPointerInfo,
  MapTierInfo,
  Quality,
  SemanticLevel,
  WorldCountry,
  WorldData,
} from './types';
import { MAP_HEIGHT, MAP_WIDTH } from './types';
import type { MapHandle } from './PixiMap';
import type { InteractionMode } from '../campaign/types';

const LazyPixiMap = lazy(() => import('./PixiMap'));

class PixiBoundary extends Component<{ onError: (reason: string) => void; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  componentDidCatch(err: unknown) { this.props.onError(err instanceof Error ? err.message : 'render-error'); }
  render() { return this.state.failed ? null : this.props.children; }
}

const MAP_MODES: Array<{ id: MapMode; key: string; testId: string }> = [
  { id: 'political', key: 'map.mode.political', testId: 'map-fill-political' },
  { id: 'terrain', key: 'map.mode.terrain', testId: 'map-fill-terrain' },
  { id: 'bloc', key: 'map.mode.bloc', testId: 'map-fill-bloc' },
  { id: 'debtRatio', key: 'map.mode.debtRatio', testId: 'map-fill-debtRatio' },
  { id: 'stability', key: 'map.mode.stability', testId: 'map-fill-stability' },
];
const ATMOSPHERES: Array<{ id: Atmosphere; key: string; testId: string; icon: 'sun' | 'dusk' | 'moon' }> = [
  { id: 'day', key: 'map.light.day', testId: 'map-light-day', icon: 'sun' },
  { id: 'dusk', key: 'map.light.dusk', testId: 'map-light-dusk', icon: 'dusk' },
  { id: 'night', key: 'map.light.night', testId: 'map-light-night', icon: 'moon' },
];
const QUALITIES: Quality[] = ['auto', 'low', 'medium', 'high', 'ultra'];

const TOOLS: Array<{ mode: InteractionMode; key: string; icon: 'command' | 'layers' | 'arrowRight' | 'war' | 'shield' | 'mapPin' | 'factory' }> = [
  { mode: 'default', key: 'map.tool.default', icon: 'command' },
  { mode: 'select', key: 'map.tool.box', icon: 'layers' },
  { mode: 'move', key: 'map.tool.move', icon: 'arrowRight' },
  { mode: 'attack', key: 'map.tool.attack', icon: 'war' },
  { mode: 'frontline', key: 'map.tool.frontline', icon: 'shield' },
  { mode: 'plan', key: 'map.tool.plan', icon: 'mapPin' },
  { mode: 'construct', key: 'map.tool.construct', icon: 'factory' },
];
const CONSTRUCT_KINDS = ['infrastructure', 'factory', 'supply_hub', 'airbase', 'naval_base', 'fortification', 'power_plant'] as const;

function usePrefersReducedMotion(): boolean {
  const [reduced, setReduced] = useState(() =>
    typeof window !== 'undefined' && typeof window.matchMedia === 'function' ? window.matchMedia('(prefers-reduced-motion: reduce)').matches : false,
  );
  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return undefined;
    const mq = window.matchMedia('(prefers-reduced-motion: reduce)');
    const on = () => setReduced(mq.matches);
    mq.addEventListener?.('change', on);
    return () => mq.removeEventListener?.('change', on);
  }, []);
  return reduced;
}

function readStoredQuality(): Quality {
  try {
    const raw = window.localStorage.getItem('redline.map.quality');
    if (raw === 'auto' || raw === 'low' || raw === 'medium' || raw === 'high' || raw === 'ultra') return raw;
  } catch { /* storage unavailable */ }
  return 'auto';
}

function SvgFallback(props: {
  world: WorldData | null; projection: Projection; selected: number; mode: MapMode;
  onSelect: (slot: number) => void; t: (k: string, v?: Record<string, string | number>) => string;
}) {
  const { world, projection, selected, mode, onSelect, t } = props;
  if (!world) return <div className="map-fallback-loading">{t('map.loading')}</div>;
  const lut = buildLut(mode, projection, world);
  const playable = new Map(world.countries.filter((c) => c.s >= 0).map((c) => [c.s, c]));
  return (
    <svg className="map-fallback-svg" viewBox={`0 0 ${MAP_WIDTH} ${MAP_HEIGHT}`} role="img" aria-label={t('map.aria')}>
      <rect x="0" y="0" width={MAP_WIDTH} height={MAP_HEIGHT} fill="#081720" />
      {world.countries.map((c) => {
        const o = c.i * 4;
        const fill = mode === 'terrain' ? '#6d7d76' : `rgb(${lut[o]}, ${lut[o + 1]}, ${lut[o + 2]})`;
        let d = '';
        for (const ring of c.poly) {
          for (let i = 0; i < ring.length; i += 2) d += `${i === 0 ? 'M' : 'L'}${(ring[i] / 10).toFixed(1)} ${(ring[i + 1] / 10).toFixed(1)} `;
          d += 'Z ';
        }
        return <path key={c.i} d={d} fill={fill} fillOpacity={c.s >= 0 ? 0.9 : 0.6} stroke="#060b10" strokeWidth="1.4" fillRule="evenodd" />;
      })}
      {world.playable.map((tag, slot) => {
        const c = playable.get(slot);
        if (!c) return null;
        return (
          <circle key={tag} className={`map-fallback-hit ${selected === slot ? 'selected' : ''}`} data-testid={`map-region-${tag}`}
            cx={c.l[0] / 10} cy={c.l[1] / 10} r="34" role="button" tabIndex={0}
            aria-label={t('map.hit.select', { name: t(`country.${tag}`) })}
            onClick={() => onSelect(slot)}
            onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); onSelect(slot); } }} />
        );
      })}
      {world.countries.filter((c) => c.s >= 0).map((c) => (
        <text key={c.t} x={c.l[0] / 10} y={c.l[1] / 10} textAnchor="middle" className="map-fallback-tag">{c.t}</text>
      ))}
    </svg>
  );
}

interface PreviewState {
  path: number[];
  kind: 'move' | 'attack';
  valid: boolean;
  etaTicks: number;
  targetTag: string | null;
  sx: number;
  sy: number;
  reasonKey?: string;
}

export function MapView(props: {
  projection: Projection;
  selected: number;
  onSelect: (slot: number) => void;
  onInspectCountry?: (country: WorldCountry) => void;
  onBattleOpen?: () => void;
  initialCamera?: { x: number; y: number; zoom: number } | null;
  onCameraChange?: (cam: { x: number; y: number; zoom: number }) => void;
}) {
  const { projection, selected, onSelect } = props;
  const { t, num, locale } = useI18n();
  const { store: campaign, snap } = useCampaign();
  const ui = useUi();
  const [mapMode, setMapMode] = useState<MapMode>('political');
  const [atmosphere, setAtmosphere] = useState<Atmosphere>('day');
  const [quality, setQuality] = useState<Quality>(readStoredQuality);
  const [tierInfo, setTierInfo] = useState<MapTierInfo | null>(null);
  const renderCountRef = useRef(0);
  renderCountRef.current += 1;
  const [showLabels, setShowLabels] = useState(true);
  const [diagOpen, setDiagOpen] = useState(false);
  const [engine, setEngine] = useState<MapEngine>('loading');
  const [wantPixi, setWantPixi] = useState(false);
  const [world, setWorld] = useState<WorldData | null>(null);
  const [hoverCountry, setHoverCountry] = useState<WorldCountry | null>(null);
  const [semantic, setSemantic] = useState<SemanticLevel>('global');
  const [preview, setPreview] = useState<PreviewState | null>(null);
  const reducedMotion = usePrefersReducedMotion();

  const handleRef = useRef<MapHandle | null>(null);
  const panelRef = useRef<HTMLElement | null>(null);
  const headRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const [nativeFullscreen, setNativeFullscreen] = useState(false);
  const [fallbackFullscreen, setFallbackFullscreen] = useState(false);
  const labelHostRef = useRef<HTMLDivElement | null>(null);
  const tooltipRef = useRef<HTMLDivElement | null>(null);
  const battleMarkerRef = useRef<HTMLDivElement | null>(null);
  const zoomRef = useRef<HTMLSpanElement | null>(null);
  const coordsRef = useRef<HTMLSpanElement | null>(null);
  const scaleBarRef = useRef<HTMLSpanElement | null>(null);
  const scaleLabelRef = useRef<HTMLSpanElement | null>(null);
  const minimapViewRef = useRef<HTMLDivElement | null>(null);
  const minimapCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const diagRef = useRef<HTMLDivElement | null>(null);
  const semanticRef = useRef<SemanticLevel>('global');
  const hoverInfoRef = useRef<MapPointerInfo | null>(null);
  const previewRaf = useRef<number | null>(null);
  const snapRef = useRef(snap);
  snapRef.current = snap;
  const projectionRef = useRef(projection);
  projectionRef.current = projection;

  useEffect(() => {
    if (wantPixi) return undefined;
    const timer = window.setTimeout(() => setWantPixi(true), 0);
    return () => window.clearTimeout(timer);
  }, [wantPixi]);

  useEffect(() => {
    let cancelled = false;
    void loadWorld().then((w) => { if (!cancelled) setWorld(w); }).catch(() => undefined);
    return () => { cancelled = true; };
  }, []);

  useEffect(() => {
    if (!world) return;
    const canvas = minimapCanvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const cw = 220, ch = 110;
    canvas.width = cw * dpr; canvas.height = ch * dpr;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, cw, ch);
    ctx.fillStyle = '#07131b'; ctx.fillRect(0, 0, cw, ch);
    const lut = buildLut(mapMode, projection, world);
    const sx = cw / MAP_WIDTH, sy = ch / MAP_HEIGHT;
    for (const c of world.countries) {
      const o = c.i * 4;
      ctx.fillStyle = mapMode === 'terrain' ? 'rgba(132,150,140,0.55)' : `rgba(${lut[o]}, ${lut[o + 1]}, ${lut[o + 2]}, ${c.s >= 0 ? 0.95 : 0.55})`;
      ctx.beginPath();
      for (const ring of c.poly) {
        for (let i = 0; i < ring.length; i += 2) {
          const x = ring[i] / 10 * sx, y = ring[i + 1] / 10 * sy;
          if (i === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
        }
        ctx.closePath();
      }
      ctx.fill('evenodd');
    }
    ctx.strokeStyle = 'rgba(217,200,162,0.22)'; ctx.lineWidth = 1;
    ctx.strokeRect(0.5, 0.5, cw - 1, ch - 1);
  }, [world, mapMode, projection]);

  useEffect(() => {
    if (!diagOpen) return undefined;
    const update = () => {
      const el = diagRef.current;
      const h = handleRef.current;
      if (!el || !h) return;
      const d: MapDiagnostics = h.getDiagnostics();
      el.textContent = '';
      const rows: Array<[string, string]> = [
        [t('map.diag.fps'), `${d.fps.toFixed(1)}`],
        [t('map.diag.frame'), `${d.frameMs.toFixed(2)} ms`],
        [t('map.diag.p95'), `${d.frameMsP95.toFixed(2)} ms`],
        [t('map.diag.zoom'), `${Math.round(d.zoom * 100)}%`],
        [t('map.diag.level'), t(`map.semantic.${d.semantic}`)],
        [t('map.diag.quality'), t(`map.quality.${d.quality}`)],
        [t('map.diag.tier'), t(`map.tier.${d.tier}`)],
        [t('map.diag.uniform'), String(d.uniform)],
        [t('map.diag.backend'), d.backend],
        [t('map.diag.labels'), String(d.labels)],
        [t('map.diag.labelMs'), `${d.labelUpdateMs.toFixed(2)} ms`],
        [t('map.diag.units'), String(d.units)],
        [t('map.diag.resolution'), `${d.resolution.toFixed(2)}×`],
      ];
      for (const [k, v] of rows) {
        const row = document.createElement('div');
        row.className = 'diag-row';
        const kk = document.createElement('span'); kk.textContent = k;
        const vv = document.createElement('b'); vv.textContent = v;
        row.append(kk, vv); el.append(row);
      }
    };
    update();
    const id = window.setInterval(update, 300);
    return () => window.clearInterval(id);
  }, [diagOpen, t]);

  useEffect(() => {
    try { window.localStorage.setItem('redline.map.quality', quality); } catch { /* ignore */ }
  }, [quality]);

  const emitCameraRef = useRef<(v: CameraView) => void>(() => undefined);
  emitCameraRef.current = (v: CameraView) => {
    if (zoomRef.current) zoomRef.current.textContent = `${Math.round(v.zoom * 100)}%`;
    if (coordsRef.current && world) {
      const [lat, lon] = formatLatLon(world.proj, v.x, v.y);
      coordsRef.current.textContent = `${Math.abs(lat).toFixed(1)}°${lat >= 0 ? 'N' : 'S'} ${Math.abs(lon).toFixed(2)}°${lon >= 0 ? 'E' : 'W'}`;
    }
    if (minimapViewRef.current) {
      const left = Math.max(0, (v.minX / MAP_WIDTH) * 100);
      const top = Math.max(0, (v.minY / MAP_HEIGHT) * 100);
      const width = Math.min(100 - left, ((v.maxX - v.minX) / MAP_WIDTH) * 100);
      const height = Math.min(100 - top, ((v.maxY - v.minY) / MAP_HEIGHT) * 100);
      const el = minimapViewRef.current;
      el.style.left = `${left.toFixed(2)}%`; el.style.top = `${top.toFixed(2)}%`;
      el.style.width = `${Math.max(2, width).toFixed(2)}%`; el.style.height = `${Math.max(2, height).toFixed(2)}%`;
    }
    if (scaleBarRef.current && scaleLabelRef.current && world) {
      const kmPerDesignPx = (40075 / 5.413) / world.proj.scale;
      const kmPerScreenPx = kmPerDesignPx / v.scale;
      const rough = kmPerScreenPx * 84;
      const pow = Math.pow(10, Math.floor(Math.log10(Math.max(1, rough))));
      const mult = rough / pow < 1.7 ? 1 : rough / pow < 3.5 ? 2 : rough / pow < 7.5 ? 5 : 10;
      const nice = mult * pow;
      const px = Math.max(18, Math.min(150, nice / kmPerScreenPx));
      scaleBarRef.current.style.width = `${px.toFixed(1)}px`;
      scaleLabelRef.current.textContent = `${num(nice)} km`;
    }
    // Battle marker DOM button above the front anchor.
    const bm = battleMarkerRef.current;
    if (bm) {
      const stage = stageRef.current;
      if (stage) {
        const w = stage.clientWidth, h = stage.clientHeight;
        const sx = (RUS_POL_FRONT_ANCHOR[0] - v.x) * v.scale + w / 2;
        const sy = (RUS_POL_FRONT_ANCHOR[1] - v.y) * v.scale + h / 2;
        const inside = sx > -10 && sy > -10 && sx < w + 10 && sy < h + 10;
        bm.style.display = inside ? 'flex' : 'none';
        bm.style.transform = `translate3d(${sx.toFixed(1)}px, ${sy.toFixed(1)}px, 0) translate(-50%, -50%)`;
      }
    }
    if (semanticRef.current !== v.semantic) {
      semanticRef.current = v.semantic;
      setSemantic(v.semantic);
    }
    props.onCameraChange?.({ x: v.x, y: v.y, zoom: v.zoom });
  };

  const computePreview = useCallback((info: MapPointerInfo | null) => {
    const s = snapRef.current;
    const proj = projectionRef.current;
    if (!info || !proj || s.mode === 'plan' || s.mode === 'frontline' || s.mode === 'construct') {
      setPreview((prev) => (prev === null ? prev : null));
      return;
    }
    const units = s.selectedUnitIds.map((id) => s.state.units[id]).filter((u) => u && u.tag === s.state.activeTag);
    if (units.length === 0) {
      setPreview((prev) => (prev === null ? prev : null));
      return;
    }
    const activeSlot = activeSlotFor(s.state, proj);
    const targetSlot = info.country && info.country.s >= 0 ? info.country.s : null;
    const host = info.country ? hostileFront(proj, activeSlot, targetSlot) : null;
    let kind: 'move' | 'attack' = s.mode === 'attack' ? 'attack' : s.mode === 'move' ? 'move' : host ? 'attack' : 'move';
    if (s.mode === 'default' || s.mode === 'select') {
      kind = host ? 'attack' : 'move';
    }
    let valid = true;
    let reasonKey: string | undefined;
    if (!info.country) { valid = false; reasonKey = 'order.needTarget'; }
    else if (kind === 'attack' && !host) { valid = false; reasonKey = 'order.notAtWarShort'; }
    else if (kind === 'move' && !(targetSlot !== null && (targetSlot === activeSlot || areFriendlySlots(proj, activeSlot, targetSlot)))) {
      valid = false;
      reasonKey = 'order.noAccessShort';
    }
    const avgX = units.reduce((acc, u) => acc + u.x, 0) / units.length;
    const avgY = units.reduce((acc, u) => acc + u.y, 0) / units.length;
    const path = makeRoute(avgX, avgY, info.mapX, info.mapY, 0.10, 18);
    const dist = routeLength(path);
    const speed = units.reduce((acc, u) => acc + unitSpeed(s.state, u), 0) / units.length;
    const etaTicks = valid ? Math.max(1, Math.ceil(dist / Math.max(0.4, speed))) : 0;
    const next: PreviewState = {
      path, kind, valid, etaTicks, targetTag: info.country?.t ?? null,
      sx: info.screenX, sy: info.screenY, reasonKey,
    };
    setPreview(next);
  }, []);

  const onMapHover = useCallback((info: MapPointerInfo | null) => {
    hoverInfoRef.current = info;
    if (previewRaf.current !== null) return;
    previewRaf.current = window.requestAnimationFrame(() => {
      previewRaf.current = null;
      computePreview(hoverInfoRef.current);
    });
  }, [computePreview]);

  // Camera focus requests from rosters, inspectors and event cards.
  useEffect(() => {
    const req = ui.focusRequest;
    if (!req) return;
    const h = handleRef.current;
    if (!h) return;
    const cur = h.getCamera();
    h.setCamera({ x: req.x, y: req.y, zoom: req.zoom ?? cur.zoom }, req.immediate === true);
  }, [ui.focusRequest]);

  // Clear preview whenever interaction state or selection changes.
  useEffect(() => {
    setPreview(null);
    hoverInfoRef.current = null;
  }, [snap.mode, snap.selectedUnitIds.length, snap.constructionKind, selected, snap.state.activeTag]);

  useEffect(() => () => { if (previewRaf.current !== null) window.cancelAnimationFrame(previewRaf.current); }, []);

  // Keyboard shortcuts: Escape cancels, Enter completes a plan, Backspace removes a point.
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      const target = ev.target as HTMLElement | null;
      if (target && /^(INPUT|SELECT|TEXTAREA)$/.test(target.tagName)) return;
      const s = snapRef.current;
      if (ev.key === 'Escape') {
        if (s.mode === 'plan' || s.mode === 'frontline') campaign.cancelPlanDraft();
        else if (s.mode !== 'default') campaign.setMode('default');
        else if (s.selectedUnitIds.length) campaign.clearSelection();
        setPreview(null);
      } else if (ev.key === 'Enter' && (s.mode === 'plan' || s.mode === 'frontline')) {
        ev.preventDefault();
        campaign.finishPlan();
      } else if ((ev.key === 'Backspace' || ev.key === 'z') && (s.mode === 'plan' || s.mode === 'frontline') && s.planDraft.length >= 2) {
        ev.preventDefault();
        campaign.undoPlanPoint();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [campaign]);

  const onWorld = useCallback((w: WorldData) => setWorld(w), []);
  const onReady = useCallback(() => setEngine('pixi'), []);
  const onFallback = useCallback(() => setEngine('svg'), []);
  const countryName = useCallback((c: WorldCountry) => (c.s >= 0 ? t(`country.${c.t}`) : locale === 'es' && c.es ? c.es : c.n), [t, locale]);
  const hitLabel = useCallback((c: WorldCountry) => t('map.hit.select', { name: c.s >= 0 ? t(`country.${c.t}`) : locale === 'es' && c.es ? c.es : c.n }), [t, locale]);

  const moveTooltip = (ev: React.PointerEvent<HTMLDivElement>) => {
    const tip = tooltipRef.current;
    const stage = stageRef.current;
    if (!tip || !stage) return;
    const rect = stage.getBoundingClientRect();
    const x = Math.min(rect.width - 270, Math.max(8, ev.clientX - rect.left + 18));
    const y = Math.min(rect.height - 150, Math.max(8, ev.clientY - rect.top + 18));
    tip.style.transform = `translate3d(${x.toFixed(0)}px, ${y.toFixed(0)}px, 0)`;
  };

  const onMinimapPointer = (ev: React.PointerEvent<HTMLDivElement>) => {
    const el = ev.currentTarget;
    const rect = el.getBoundingClientRect();
    const x = ((ev.clientX - rect.left) / rect.width) * MAP_WIDTH;
    const y = ((ev.clientY - rect.top) / rect.height) * MAP_HEIGHT;
    handleRef.current?.setCamera({ x, y }, true);
  };

  const isFullscreen = nativeFullscreen || fallbackFullscreen;
  const toggleFullscreen = useCallback(() => {
    const panel = panelRef.current;
    if (!panel) return;
    if (document.fullscreenElement) {
      void document.exitFullscreen().catch(() => undefined);
      return;
    }
    if (fallbackFullscreen) { setFallbackFullscreen(false); return; }
    if (typeof panel.requestFullscreen === 'function') {
      void panel.requestFullscreen().then(() => setNativeFullscreen(true)).catch(() => setFallbackFullscreen(true));
    } else {
      setFallbackFullscreen(true);
    }
  }, [fallbackFullscreen]);
  useEffect(() => {
    const sync = () => setNativeFullscreen(document.fullscreenElement === panelRef.current);
    document.addEventListener('fullscreenchange', sync);
    return () => document.removeEventListener('fullscreenchange', sync);
  }, []);
  // Keep floating docks below the map header even when its mode/view controls wrap at small
  // widths or elevated interface scale.
  useEffect(() => {
    const head = headRef.current;
    const workspace = panelRef.current?.closest('.map-workspace') as HTMLElement | null;
    if (!head || !workspace) return undefined;
    const apply = () => workspace.style.setProperty('--map-head-h', `${Math.ceil(head.getBoundingClientRect().height)}px`);
    apply();
    const ro = new ResizeObserver(apply);
    ro.observe(head);
    return () => { ro.disconnect(); workspace.style.removeProperty('--map-head-h'); };
  }, []);
  useEffect(() => {
    if (!fallbackFullscreen) return undefined;
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') { ev.preventDefault(); setFallbackFullscreen(false); }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [fallbackFullscreen]);
  // Map-first keyboard navigation (HOI4-style): WASD/arrows pan, +/- zoom, Home resets, F toggles
  // the map panel fullscreen. Ignored while typing, over dialogs, or during the walkthrough.
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (ev.defaultPrevented || ev.metaKey || ev.ctrlKey || ev.altKey) return;
      const target = ev.target as HTMLElement | null;
      if (target && target.closest('input, select, textarea, [contenteditable="true"]')) return;
      if (ev.key === 'Escape' && document.fullscreenElement === panelRef.current) {
        ev.preventDefault();
        void document.exitFullscreen().catch(() => undefined);
        return;
      }
      if (document.querySelector('[role="dialog"][aria-modal="true"], [data-testid="walkthrough"], .event-modal, .guide-modal, [data-testid="landing"]')) return;
      const h = handleRef.current;
      if (!h) return;
      const step = ev.shiftKey ? 160 : 80;
      let handled = true;
      switch (ev.key) {
        case 'w': case 'W': case 'ArrowUp': h.panBy(0, -step); break;
        case 's': case 'S': case 'ArrowDown': h.panBy(0, step); break;
        case 'a': case 'A': case 'ArrowLeft': h.panBy(-step, 0); break;
        case 'd': case 'D': case 'ArrowRight': h.panBy(step, 0); break;
        case '+': case '=': h.zoomBy(1.25); break;
        case '-': case '_': h.zoomBy(1 / 1.25); break;
        case 'Home': case '0': h.resetCamera(); break;
        case 'f': case 'F': toggleFullscreen(); break;
        default: handled = false;
      }
      if (handled) ev.preventDefault();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [toggleFullscreen]);

  const onMapClick = useCallback((info: MapPointerInfo, mods: { shift: boolean; alt: boolean }) => {
    const s = snapRef.current;
    const mode = s.mode;
    if (mode === 'plan' || mode === 'frontline') {
      sound.play('click');
      campaign.addPlanPoint(info.mapX, info.mapY);
      return;
    }
    if (mode === 'construct') {
      if (s.constructionKind) { sound.play('paper'); campaign.startConstruction(s.constructionKind, info.mapX, info.mapY, info.country); }
      return;
    }
    if (mode === 'move' || mode === 'attack') {
      if (!info.country) { campaign.notify('order.needTarget', 'warn'); return; }
      const res = campaign.issueOrderAt(mode, info.mapX, info.mapY, info.country, { queue: mods.shift });
      if (res.ok) { sound.play('order'); campaign.setMode('default'); }
      else if (res.code === 'notAtWar' || res.code === 'notFriendly') props.onInspectCountry?.(info.country);
      return;
    }
    if (info.unit) {
      sound.play('select');
      if (info.unit.type === 'unit') {
        const u = s.state.units[info.unit.id];
        if (u && u.tag === s.state.activeTag) { campaign.selectUnit(info.unit.id, mods.shift); return; }
        if (info.country && info.country.s >= 0) { props.onSelect(info.country.s); props.onInspectCountry?.(info.country); return; }
      } else {
        const army = s.state.armies[info.unit.id];
        if (army && army.tag === s.state.activeTag) { campaign.selectArmy(info.unit.id); return; }
        if (info.country && info.country.s >= 0) { props.onSelect(info.country.s); props.onInspectCountry?.(info.country); return; }
      }
    }
    if (info.battle && props.onBattleOpen) {
      sound.play('alert');
      props.onBattleOpen();
    }
    if (info.country) {
      const foreign = info.country.s < 0 || info.country.s !== selected;
      if (info.country.s >= 0 && info.country.s !== selected) props.onSelect(info.country.s);
      if (foreign && props.onInspectCountry) props.onInspectCountry(info.country);
    }
  }, [campaign, selected, props]);

  const onMapRightClick = useCallback((info: MapPointerInfo, mods: { shift: boolean }) => {
    const s = snapRef.current;
    const proj = projectionRef.current;
    const mode = s.mode;
    if (mode !== 'default') {
      if (mode === 'plan' || mode === 'frontline') campaign.cancelPlanDraft();
      else campaign.setMode('default');
      setPreview(null);
      return;
    }
    if (s.selectedUnitIds.length === 0) {
      if (info.country && props.onInspectCountry) props.onInspectCountry(info.country);
      return;
    }
    if (!info.country) return;
    const activeSlot = activeSlotFor(s.state, proj);
    const targetSlot = info.country.s >= 0 ? info.country.s : null;
    const host = hostileFront(proj, activeSlot, targetSlot);
    const kind: 'attack' | 'move' = host ? 'attack' : 'move';
    const res = campaign.issueOrderAt(kind, info.mapX, info.mapY, info.country, { queue: mods.shift });
    if (res.ok) sound.play('order');
    if (!res.ok && (res.code === 'notAtWar' || res.code === 'notFriendly') && props.onInspectCountry) {
      props.onInspectCountry(info.country);
    }
    setPreview(null);
  }, [campaign, props]);

  const onBoxSelect = useCallback((rect: { x0: number; y0: number; x1: number; y1: number }, additive: boolean) => {
    const s = snapRef.current;
    const ids = Object.values(s.state.units)
      .filter((u) => u.tag === s.state.activeTag && u.x >= rect.x0 && u.x <= rect.x1 && u.y >= rect.y0 && u.y <= rect.y1)
      .map((u) => u.id);
    if (ids.length > 0 || additive) campaign.selectUnits(ids, additive);
  }, [campaign]);

  const selectedCountry = projection.countries.find((c) => c.slot === selected);
  const front = projection.fronts[0];
  const hoverProjection = hoverCountry && hoverCountry.s >= 0 ? projection.countries.find((c) => c.slot === hoverCountry.s) : undefined;
  const usePixi = engine === 'pixi';
  const stageLabel = t(`map.semantic.${semantic}`);
  const modeHint = snap.mode === 'default' ? t('map.footer.hint') : t(`map.hint.${snap.mode}`);

  const legend = useMemo(() => {
    if (mapMode === 'bloc') {
      return [
        { color: MODE_HEX.teal, label: t('bloc.NATO') },
        { color: MODE_HEX.amber, label: t('bloc.EU') },
        { color: MODE_HEX.crimson, label: t('bloc.BRICS') },
        { color: MODE_HEX.neutral, label: t('bloc.none') },
      ];
    }
    if (mapMode === 'debtRatio') {
      return [
        { color: MODE_HEX.teal, label: t('map.legend.low') },
        { color: MODE_HEX.amber, label: t('map.legend.mid') },
        { color: MODE_HEX.crimson, label: t('map.legend.high') },
      ];
    }
    if (mapMode === 'stability') {
      return [
        { color: MODE_HEX.teal, label: t('map.legend.high') },
        { color: MODE_HEX.amber, label: t('map.legend.mid') },
        { color: MODE_HEX.crimson, label: t('map.legend.low') },
      ];
    }
    if (mapMode === 'terrain') return [];
    return [
      { color: '#6e91ad', label: t('map.legend.political') },
      { color: '#c8a35d', label: t('map.legend.political2') },
      { color: '#7e9a6a', label: t('map.legend.political3') },
    ];
  }, [mapMode, t]);

  const battleFront = projection.fronts[0];
  const activeSlot = activeSlotFor(snap.state, projection);
  const battle = battleFront ? battleAssessment(projection, battleFront, activeSlot) : null;
  const postureNames = ['hold', 'push', 'encircle', 'withdraw', 'reinforce'];
  return (
    <section ref={panelRef} className={`panel map-panel ${isFullscreen ? 'is-fullscreen' : ''}`} data-testid="map">
      <div ref={headRef} className="panel-head map-head">
        <div className="map-head-title">
          <h2>{t('map.title')}</h2>
          <span className="map-subtitle muted small">{t('map.subtitle')}</span>
          <HelpButton chapter="map" />
        </div>
        <div className="map-mode-row">
          <div className="segmented map-modes" role="group" aria-label={t('map.fill')}>
            {MAP_MODES.map((m) => (
              <button key={m.id} type="button" className={`chip ${mapMode === m.id ? 'active' : ''}`} aria-pressed={mapMode === m.id} data-testid={m.testId} onClick={() => setMapMode(m.id)}>
                {t(m.key)}
              </button>
            ))}
          </div>
          <div className="segmented map-lights" role="group" aria-label={t('map.light')}>
            {ATMOSPHERES.map((a) => (
              <button key={a.id} type="button" className={`chip icon-chip ${atmosphere === a.id ? 'active' : ''}`} aria-pressed={atmosphere === a.id} data-testid={a.testId} title={t(a.key)} onClick={() => setAtmosphere(a.id)}>
                <Icon name={a.icon} size={12} />
                <span className="chip-text">{t(a.key)}</span>
              </button>
            ))}
          </div>
          <label className="map-quality">
            <span className="sr-only">{t('map.quality')}</span>
            <select aria-label={t('map.quality')} data-testid="map-quality" value={quality} onChange={(e) => setQuality(e.target.value as Quality)}>
              {QUALITIES.map((q) => (<option key={q} value={q}>{t(`map.quality.${q}`)}</option>))}
            </select>
          </label>
          <div className="map-view-controls" role="toolbar" aria-label={t('map.controls')}>
            <button type="button" className="map-btn" data-testid="map-zoom-out" aria-label={t('map.zoom.out')} title={t('map.zoom.out')} onClick={() => handleRef.current?.zoomBy(1 / 1.45)}><Icon name="zoomOut" size={16} /></button>
            <button type="button" className="map-btn" data-testid="map-zoom-in" aria-label={t('map.zoom.in')} title={t('map.zoom.in')} onClick={() => handleRef.current?.zoomBy(1.45)}><Icon name="zoomIn" size={16} /></button>
            <button type="button" className="map-btn" data-testid="map-reset" aria-label={t('map.zoom.reset')} title={t('map.zoom.reset')} onClick={() => handleRef.current?.resetCamera()}><Icon name="reset" size={15} /></button>
            <button type="button" className="map-btn" data-testid="map-focus-selected" aria-label={t('map.zoom.focus')} title={t('map.zoom.focus')} onClick={() => handleRef.current?.focusCountry(selected)}><Icon name="mapPin" size={15} /></button>
            <button type="button" className={`map-btn ${showLabels ? 'active' : ''}`} data-testid="map-labels-toggle" aria-label={t('map.labels')} aria-pressed={showLabels} title={t('map.labels')} onClick={() => setShowLabels((v) => !v)}><Icon name={showLabels ? 'eye' : 'eyeOff'} size={15} /></button>
            <button type="button" className={`map-btn ${diagOpen ? 'active' : ''}`} data-testid="map-diag-toggle" aria-label={t('map.diagnostics')} aria-pressed={diagOpen} title={t('map.diagnostics')} onClick={() => setDiagOpen((v) => !v)}><Icon name="gauge" size={15} /></button>
          </div>
        </div>
      </div>

      <div
        ref={stageRef}
        className={`map-stage ${usePixi ? 'is-pixi' : ''} ${engine === 'svg' ? 'is-fallback' : ''} ${snap.mode !== 'default' ? 'is-tooling' : ''}`}
        data-testid="map-stage"
        data-map-engine={engine}
        data-interaction-mode={snap.mode}
        data-map-interaction-mode={snap.mode}
        data-map-quality={quality}
        data-map-tier={tierInfo?.tier ?? 'detecting'}
        data-map-uniform={tierInfo ? String(tierInfo.uniform) : ''}
        data-map-resolution={tierInfo ? String(tierInfo.resolution) : ''}
        data-map-auto={tierInfo ? String(tierInfo.autoDetected) : ''}
        data-map-gpu={tierInfo?.gpu ?? ''}
        data-map-renders={String(renderCountRef.current)}
        onPointerMove={moveTooltip}
      >
        {wantPixi && engine !== 'svg' && (
          <PixiBoundary onError={onFallback}>
            <Suspense fallback={<div className="map-loading-veil">{t('map.loading')}</div>}>
              <LazyPixiMap
                ref={handleRef}
                projection={projection}
                selected={selected}
                mode={mapMode}
                atmosphere={atmosphere}
                quality={quality}
                showLabels={showLabels}
                reducedMotion={reducedMotion}
                initialCamera={props.initialCamera ?? null}
                labelHostRef={labelHostRef}
                campaign={snap}
                preview={preview ? { path: preview.path, kind: preview.kind, valid: preview.valid } : null}
                onSelect={onSelect}
                onInspectCountry={(c) => props.onInspectCountry?.(c)}
                onHoverCountry={setHoverCountry}
                onReady={onReady}
                onFallback={onFallback}
                onWorld={onWorld}
                onCamera={(v) => emitCameraRef.current(v)}
                onTier={setTierInfo}
                countryName={countryName}
                hitLabel={hitLabel}
                onMapClick={onMapClick}
                onMapRightClick={onMapRightClick}
                onMapHover={onMapHover}
                onBoxSelect={onBoxSelect}
              />
            </Suspense>
          </PixiBoundary>
        )}
        <div ref={labelHostRef} className="map-labels" />

        {engine === 'svg' && (
          <SvgFallback world={world} projection={projection} selected={selected} mode={mapMode} onSelect={onSelect} t={t} />
        )}
        {engine === 'loading' && !wantPixi && <div className="map-loading-veil">{t('map.loading')}</div>}

        {/* Interactive battle indicator positioned over the active front anchor */}
        {battle && battleFront && (
          <div
            ref={battleMarkerRef}
            className={`battle-indicator-wrap tone-${battle.rating}`}
            data-testid="battle-indicator-wrap"
            data-rating={battle.rating}
            data-trend={String(battle.trend)}
            data-advantage={String(battle.advantage)}
          >
            <button
              type="button"
              className="battle-marker"
              data-testid="battle-marker"
              aria-label={t('battle.markerSummary', { value: battle.advantage, rating: t(`battle.rating.${battle.rating}`) })}
              onClick={() => props.onBattleOpen?.()}
            >
              <span className="battle-marker-role">{t(battle.perspective === 'defender' ? 'battle.role.def' : battle.perspective === 'attacker' ? 'battle.role.atk' : 'battle.role.obs')}</span>
              <span className="battle-marker-value">{battle.advantage}</span>
              <span className={`battle-marker-trend trend-${battle.trend}`} aria-hidden="true">{battle.trend > 0 ? '▲' : battle.trend < 0 ? '▼' : '–'}</span>
            </button>
            <div className="battle-tip" role="tooltip" data-testid="battle-tip">
              <div className="battle-tip-head">
                <strong>{t('battle.title', { a: t(`country.${battle.tagA}`), b: t(`country.${battle.tagB}`) })}</strong>
                <span className={`battle-tip-rating tone-${battle.rating}`}>{t(`battle.rating.${battle.rating}`)}</span>
              </div>
              <div className="battle-tip-meter"><i style={{ width: `${battle.advantage}%` }} /></div>
              <div className="battle-tip-row"><span>{t('battle.advantage')}</span><b>{battle.advantage} / 100</b></div>
              <div className="battle-tip-row"><span>{t('battle.posture')}</span><b>{t(`posture.${postureNames[battleFront.posture] ?? 'hold'}`)}</b></div>
              <div className="battle-tip-row"><span>{t('battle.attacker')} · {t('battle.strength')}</span><b>{Math.round(battleFront.strengthA / 100)}%</b></div>
              <div className="battle-tip-row"><span>{t('battle.defender')} · {t('battle.strength')}</span><b>{Math.round(battleFront.strengthB / 100)}%</b></div>
              <div className="battle-tip-reason">
                <span>{t(`battle.factor.${battle.leadFactor.id}`)}</span>
                <b>{t(battle.leadFactor.favours === 'attacker' ? 'battle.attacker' : battle.leadFactor.favours === 'defender' ? 'battle.defender' : 'battle.even')}</b>
              </div>
              <div className="battle-tip-cta">{t('battle.clickInspect')}</div>
            </div>
          </div>
        )}

        {/* Interaction toolbar */}
        <div className="map-tools" role="toolbar" aria-label={t('map.tools')}>
          {TOOLS.map((tool) => (
            <button
              key={tool.mode}
              type="button"
              className={`map-tool ${snap.mode === tool.mode ? 'active' : ''}`}
              data-testid={`map-tool-${tool.mode}`}
              aria-pressed={snap.mode === tool.mode}
              aria-label={t(tool.key)}
              title={t(tool.key)}
              onClick={() => {
                if (tool.mode === 'construct') campaign.setMode('construct', snap.constructionKind ?? 'infrastructure');
                else campaign.setMode(tool.mode);
              }}
            >
              <Icon name={tool.icon} size={14} />
              <span>{t(tool.key)}</span>
            </button>
          ))}
        </div>

        {snap.mode === 'construct' && (
          <div className="map-construct-strip" role="group" aria-label={t('construction.title')}>
            {CONSTRUCT_KINDS.map((kind) => (
              <button
                key={kind}
                type="button"
                className={`chip ${snap.constructionKind === kind ? 'active' : ''}`}
                data-testid={`construct-kind-${kind}`}
                aria-pressed={snap.constructionKind === kind}
                onClick={() => campaign.setConstructionKind(kind)}
              >
                {t(`construction.${kind}`)}
              </button>
            ))}
            <span className="construct-hint">{t('map.hint.construct')}</span>
          </div>
        )}

        {snap.mode === 'frontline' || snap.mode === 'plan' ? (
          <div className="map-draw-bar" role="group" aria-label={t('map.drawTools')}>
            <span className="draw-info" data-testid="plan-draw-info">
              {snap.planEditId
                ? t('plan.editing', { name: t(snap.state.operations[snap.planEditId]?.nameKey ?? 'plan.title') })
                : t(snap.mode === 'plan' ? 'map.hint.plan' : 'map.hint.frontline')}
            </span>
            <button type="button" className="btn small" data-testid="plan-undo" disabled={snap.planDraft.length < 2} onClick={() => campaign.undoPlanPoint()}>{t('plan.undoPoint')}</button>
            <button type="button" className="btn small primary" data-testid="plan-finish" disabled={snap.planDraft.length < 4} onClick={() => campaign.finishPlan()}>{t(snap.planEditId ? 'plan.save' : 'plan.finish')}</button>
            <button type="button" className="btn small" data-testid="plan-cancel" onClick={() => campaign.cancelPlanDraft()}>{t('plan.cancel')}</button>
          </div>
        ) : null}

        {preview && (
          <div
            className={`map-preview-chip ${preview.valid ? (preview.kind === 'attack' ? 'attack' : 'move') : 'invalid'}`}
            style={{ left: `${Math.max(8, Math.min((stageRef.current?.clientWidth ?? 800) - 190, preview.sx + 16))}px`, top: `${Math.max(52, preview.sy - 34)}px` }}
            data-testid="map-order-preview"
          >
            {preview.valid
              ? t(preview.kind === 'attack' ? 'order.preview.attack' : 'order.preview.move', { days: preview.etaTicks, country: preview.targetTag ?? '' })
              : t(preview.reasonKey ?? 'order.needTarget')}
          </div>
        )}

        {/* Map chrome */}
        <div className="map-readout" aria-live="off">
          <span className="readout-level" data-testid="map-semantic-level" data-level={semantic}>{stageLabel}</span>
          <span className="readout-sep" aria-hidden="true" />
          <span className="readout-zoom" data-testid="map-zoom-label"><span ref={zoomRef}>100%</span></span>
          <span className="readout-sep" aria-hidden="true" />
          <span className="readout-coords" data-testid="map-coords"><span ref={coordsRef}>—</span></span>
        </div>

        <div className="map-compass" aria-hidden="true">
          <svg viewBox="0 0 40 40" width="40" height="40">
            <circle cx="20" cy="20" r="16" fill="rgba(8,13,18,0.55)" stroke="rgba(217,200,162,0.35)" strokeWidth="0.8" />
            <path d="M20 5 L24 20 L20 17.5 L16 20 Z" fill="#f0c26b" />
            <path d="M20 35 L24 20 L20 22.5 L16 20 Z" fill="rgba(226,216,196,0.45)" />
            <text x="20" y="14" textAnchor="middle" fontSize="5.5" fill="#f0c26b" fontFamily="Barlow Condensed, sans-serif" fontWeight="700">N</text>
          </svg>
        </div>

        {diagOpen && (
          <div className="map-diag" data-testid="map-diag">
            <div className="diag-title">{t('map.diagnostics')}</div>
            <div ref={diagRef} className="diag-grid" />
          </div>
        )}

        <div className="map-bottom-left">
          {legend.length > 0 && (
            <div className="map-legend" data-testid="map-legend">
              {legend.map((l) => (
                <span key={l.label} className="legend-item"><span className="legend-swatch" style={{ background: l.color }} />{l.label}</span>
              ))}
            </div>
          )}
          <div className="map-scale">
            <span ref={scaleBarRef} className="scale-bar" aria-hidden="true" />
            <span ref={scaleLabelRef} className="scale-label" data-testid="map-scale">—</span>
          </div>
        </div>

        <div className="map-minimap-wrap">
          <div className="map-minimap" data-testid="map-minimap" aria-label={t('map.minimap')} onPointerDown={(ev) => { ev.currentTarget.setPointerCapture(ev.pointerId); onMinimapPointer(ev); }} onPointerMove={(ev) => { if (ev.buttons === 1) onMinimapPointer(ev); }}>
            <canvas ref={minimapCanvasRef} className="minimap-canvas" aria-hidden="true" />
            <div ref={minimapViewRef} className="minimap-viewport" aria-hidden="true" />
          </div>
          <div className="map-attribution">{t('map.attribution')}</div>
        </div>

        <button
          type="button"
          className={`map-fs-toggle ${isFullscreen ? 'is-on' : ''}`}
          data-testid="map-fullscreen"
          data-state={isFullscreen ? 'fullscreen' : 'normal'}
          aria-label={t(isFullscreen ? 'map.exitFullscreen' : 'map.fullscreen')}
          aria-pressed={isFullscreen}
          title={t(isFullscreen ? 'map.exitFullscreen' : 'map.fullscreen')}
          onClick={toggleFullscreen}
        >
          <Icon name={isFullscreen ? 'fullscreenExit' : 'fullscreen'} size={18} />
        </button>

        {hoverCountry && (
          <div ref={tooltipRef} className="map-tooltip" role="tooltip" data-testid="map-tooltip">
            <div className="tip-head">
              <span className="tip-tag">{hoverCountry.t}</span>
              <span className="tip-name">{countryName(hoverCountry)}</span>
            </div>
            <div className="tip-sub">{[hoverCountry.subregion, hoverCountry.continent].filter(Boolean).join(' · ')}</div>
            <div className="tip-grid">
              <span>{t('map.tooltip.population')}</span><b>{hoverCountry.p > 0 ? num(hoverCountry.p) : '—'}</b>
              <span>{t('map.tooltip.gdp')}</span><b>{hoverCountry.g > 0 ? `$${num(hoverCountry.g)}M` : '—'}</b>
              {hoverProjection && (
                <>
                  <span>{t('map.tooltip.stability')}</span><b>{`${Math.round(hoverProjection.stabilityBps / 100)}%`}</b>
                  <span>{t('map.tooltip.debt')}</span><b>{`${Math.round(hoverProjection.debtRatioBps / 100)}%`}</b>
                </>
              )}
            </div>
            <div className="tip-foot">{hoverCountry.s >= 0 ? t('map.tooltip.playable') : t('map.tooltip.nonPlayable')}</div>
          </div>
        )}
      </div>

      <div className="map-footer">
        <p className="map-selected" data-testid="map-selected">
          {selectedCountry ? t('map.selected', { tag: selectedCountry.tag, name: t(`country.${selectedCountry.tag}`) }) : t('map.hint')}
        </p>
        {front && (
          <p className="muted small" data-testid="map-front-status">
            {t('map.front')} · {t(front.status === 0 ? 'front.intact' : 'front.broken')} · {t('front.strength')} {Math.round(front.strengthA / 100)}% / {Math.round(front.strengthB / 100)}%
          </p>
        )}
        <p className="map-footer-hint muted small" data-testid="map-mode-hint">{modeHint}</p>
      </div>
    </section>
  );
}

// Local copy of the friendship test to avoid importing projection helpers inside callbacks.
function areFriendlySlots(projection: Projection, activeSlot: number, targetSlot: number): boolean {
  if (activeSlot === targetSlot) return true;
  if (projection.nato.members.includes(activeSlot) && projection.nato.members.includes(targetSlot)) return true;
  for (const bloc of projection.blocs) {
    if (bloc.tag !== 'UN' && bloc.members.includes(activeSlot) && bloc.members.includes(targetSlot)) return true;
  }
  return false;
}
