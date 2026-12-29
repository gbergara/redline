// PixiJS 8 map controller: full-viewport terrain shader + vector/hydrography layers + borders,
// city markers, DOM labels, pointer camera (drag / wheel / pinch / inertia), map modes with LUT
// crossfade, atmosphere and quality presets. Exposes a small imperative API for the shell and the
// visual test harness (window.__redlineMap).

import { forwardRef, useEffect, useImperativeHandle, useRef } from 'react';
import { Application, Container, Graphics, Texture, UPDATE_PRIORITY, type Ticker } from 'pixi.js';
import type { Projection } from '../sim/types';
import {
  loadDetail,
  loadUnitAtlas,
  loadWorld,
  makeNoiseCanvas,
  textureFromAsset,
  textureFromCanvas,
} from './assets';
import { clampCamera, clampZoom, screenToWorld, toView, worldToScreen, zoomAround } from './camera';
import { LabelLayer } from './labels';
import { buildLut, lutToCanvas } from './palette';
import { createTerrainLayer, syncTerrain, type TerrainLayer } from './shader';
import type {
  Atmosphere,
  CameraState,
  CameraView,
  MapDiagnostics,
  MapMode,
  MapPointerInfo,
  MapTierInfo,
  Quality,
  QualityTier,
  WorldCountry,
  WorldData,
} from './types';
import { MAP_HEIGHT, MAP_WIDTH, semanticFor } from './types';
import { createCampaignOverlay, type CampaignOverlay } from './campaignOverlay';
import type { CampaignSnapshot } from '../campaign/types';

export interface MapHandle {
  resetCamera(): void;
  zoomBy(factor: number): void;
  setCamera(cam: Partial<CameraState>, immediate?: boolean): void;
  panBy(dx: number, dy: number): void;
  getCamera(): CameraState;
  focusCountry(slot: number): void;
  getDiagnostics(): MapDiagnostics;
}

export interface PixiMapProps {
  projection: Projection;
  selected: number;
  mode: MapMode;
  atmosphere: Atmosphere;
  quality: Quality;
  showLabels: boolean;
  reducedMotion: boolean;
  initialCamera?: { x: number; y: number; zoom: number } | null;
  labelHostRef: { current: HTMLDivElement | null };
  campaign: CampaignSnapshot | null;
  preview: { path: number[]; kind: 'move' | 'attack'; valid: boolean } | null;
  onSelect: (slot: number) => void;
  onInspectCountry?: (country: WorldCountry) => void;
  onMapClick: (info: MapPointerInfo, mods: { shift: boolean; alt: boolean }) => void;
  onMapRightClick: (info: MapPointerInfo, mods: { shift: boolean }) => void;
  onMapHover: (info: MapPointerInfo | null) => void;
  onBoxSelect: (rect: { x0: number; y0: number; x1: number; y1: number }, additive: boolean) => void;
  onHoverCountry: (country: WorldCountry | null) => void;
  onReady: () => void;
  onFallback: (reason: string) => void;
  onWorld: (world: WorldData) => void;
  onCamera: (view: CameraView) => void;
  onTier?: (info: MapTierInfo) => void;
  countryName: (c: WorldCountry) => string;
  hitLabel: (c: WorldCountry) => string;
}

function specForTier(tier: QualityTier, deviceDpr: number): { dpr: number; uniform: number } {
  switch (tier) {
    case 'softwareLite': return { dpr: 0.34, uniform: 0 };
    case 'integrated': return { dpr: 0.75, uniform: 1 };
    case 'ultra': return { dpr: 2, uniform: 3 };
    default: return { dpr: Math.min(deviceDpr || 1, 2), uniform: 2 };
  }
}

function qualitySpec(q: Quality, detectedTier: QualityTier, deviceDpr: number): { dpr: number; uniform: number } {
  switch (q) {
    case 'low': return { dpr: Math.max(1, deviceDpr || 1), uniform: 0 };
    case 'medium': return specForTier('integrated', deviceDpr);
    case 'high': return specForTier('desktop', deviceDpr);
    case 'ultra': return specForTier('ultra', deviceDpr);
    default: return specForTier(detectedTier, deviceDpr);
  }
}

function tierFor(q: Quality, detectedTier: QualityTier): QualityTier {
  switch (q) {
    case 'low': return 'softwareLite';
    case 'medium': return 'integrated';
    case 'high': return 'desktop';
    case 'ultra': return 'ultra';
    default: return detectedTier;
  }
}

function detectGpu(forceGfx: boolean): { name: string; vendor: string; tier: QualityTier } {
  let name = 'unknown';
  let vendor = '';
  try {
    const probe = document.createElement('canvas');
    const gl = probe.getContext('webgl2') || probe.getContext('webgl');
    if (gl) {
      const dbg = gl.getExtension('WEBGL_debug_renderer_info');
      name = String(dbg ? gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER));
      vendor = String(dbg ? gl.getParameter(dbg.UNMASKED_VENDOR_WEBGL) : gl.getParameter(gl.VENDOR));
      (gl.getExtension('WEBGL_lose_context') as { loseContext?: () => void } | null)?.loseContext?.();
    }
  } catch { /* probe is best-effort */ }
  const software = /swiftshader|llvmpipe|softpipe|software|basic render/i.test(name);
  const lowEndIntegrated = /(intel.*\b(hd|uhd|iris)\b|hd graphics|uhd graphics|iris|mali|adreno|powervr|videocore)/i.test(name);
  const memory = Number((navigator as Navigator & { deviceMemory?: number }).deviceMemory ?? 8);
  const cores = Number(navigator.hardwareConcurrency ?? 8);
  const tier: QualityTier = forceGfx
    ? 'desktop'
    : software
      ? 'softwareLite'
      : lowEndIntegrated || memory <= 4 || cores <= 2
        ? 'integrated'
        : 'desktop';
  return { name, vendor, tier };
}

function evenOddContains(rings: number[][], x: number, y: number): boolean {
  let inside = false;
  for (const ring of rings) {
    const n = ring.length / 2;
    for (let i = 0, j = n - 1; i < n; j = i, i += 1) {
      const xi = ring[i * 2] / 10, yi = ring[i * 2 + 1] / 10;
      const xj = ring[j * 2] / 10, yj = ring[j * 2 + 1] / 10;
      if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside;
    }
  }
  return inside;
}

function makeHitGrid(world: WorldData): { grid: Uint8Array; w: number; h: number } {
  const w = 512, h = 256;
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  const grid = new Uint8Array(w * h);
  if (!ctx) return { grid, w, h };
  const sx = w / MAP_WIDTH, sy = h / MAP_HEIGHT;
  const sorted = [...world.countries].sort((a, b) => b.a - a.a);
  for (const c of sorted) {
    ctx.beginPath();
    for (const ring of c.poly) {
      for (let i = 0; i < ring.length; i += 2) {
        const x = (ring[i] / 10) * sx, y = (ring[i + 1] / 10) * sy;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.closePath();
    }
    ctx.fillStyle = `rgb(${c.i},0,0)`;
    ctx.fill('evenodd');
  }
  const data = ctx.getImageData(0, 0, w, h).data;
  for (let i = 0; i < w * h; i += 1) grid[i] = data[i * 4];
  return { grid, w, h };
}

/** Ten-point star polygon (outer + inner radius alternation) as a flat [x, y, ...] list. */
function starPoints(cx: number, cy: number, outer: number, inner: number): number[] {
  const pts: number[] = [];
  for (let i = 0; i < 10; i += 1) {
    const ang = -Math.PI / 2 + (i * Math.PI) / 5;
    const r = i % 2 === 0 ? outer : inner;
    pts.push(cx + Math.cos(ang) * r, cy + Math.sin(ang) * r);
  }
  return pts;
}

function easeOut(t: number): number {
  const c = Math.max(0, Math.min(1, t));
  return 1 - (1 - c) * (1 - c);
}

function smoothstep(a: number, b: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
}

const PixiMap = forwardRef<MapHandle, PixiMapProps>(function PixiMap(props, ref) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const propsRef = useRef(props);
  propsRef.current = props;
  const wakeRef = useRef<((urgent?: boolean) => void) | null>(null);
  const ctrlRef = useRef<{
    reset: () => void;
    zoomBy: (f: number) => void;
    setCamera: (cam: Partial<CameraState>, immediate?: boolean) => void;
    panBy: (dx: number, dy: number) => void;
    getCamera: () => CameraState;
    focus: (slot: number) => void;
    diagnostics: () => MapDiagnostics;
  } | null>(null);

  useImperativeHandle(ref, () => ({
    resetCamera: () => ctrlRef.current?.reset(),
    zoomBy: (factor: number) => ctrlRef.current?.zoomBy(factor),
    setCamera: (cam, immediate) => ctrlRef.current?.setCamera(cam, immediate),
    panBy: (dx, dy) => ctrlRef.current?.panBy(dx, dy),
    getCamera: () => ctrlRef.current?.getCamera() ?? { x: MAP_WIDTH / 2, y: MAP_HEIGHT / 2, zoom: 1 },
    focusCountry: (slot: number) => ctrlRef.current?.focus(slot),
    getDiagnostics: () => ctrlRef.current?.diagnostics() ?? {
      fps: 0, frameMs: 0, frameMsP95: 0, zoom: 1, semantic: 'global', quality: 'auto',
      tier: 'desktop', uniform: 2, autoDetected: true, gpu: 'unknown',
      backend: 'none', labels: 0, units: 0, drawCalls: 0, textures: 0, resolution: 1, labelUpdateMs: 0,
    },
  }), []);

  // Interaction signature: selection, modes, plan draft, order states, toggles. Changes wake an
  // idle software-mode map immediately; plain tick/projection updates only request a throttled
  // repaint so the map never starves the UI or simulation worker.
  const campSnap = props.campaign;
  const orderSig = campSnap
    ? Object.values(campSnap.state.units).map((u) => `${u.status}${u.order?.kind ?? ''}${u.orderQueue.length}`).join(',')
    : '';
  const visualSig = [
    props.selected, props.mode, props.showLabels ? 1 : 0, props.atmosphere, props.quality, props.reducedMotion ? 1 : 0,
    props.preview ? `${props.preview.kind}:${props.preview.valid ? 1 : 0}:${props.preview.path.length}` : '',
    campSnap?.mode ?? '', campSnap?.constructionKind ?? '', campSnap?.planKind ?? '', campSnap?.planDraft.length ?? 0,
    campSnap?.selectedUnitIds.join(',') ?? '', campSnap?.selectedArmyId ?? '', campSnap?.hoverUnitId ?? '',
    campSnap?.state.activeTag ?? '', orderSig,
  ].join('|');
  const visualSigRef = useRef(visualSig);
  useEffect(() => {
    if (visualSigRef.current !== visualSig) {
      visualSigRef.current = visualSig;
      wakeRef.current?.(true);
    } else {
      wakeRef.current?.(false);
    }
  });

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return undefined;
    let alive = true;
    let app: Application | null = null;
    let idleStopped = false;
    let nextFrameTimer: number | null = null;
    let userHoldUntil = 0;
    let lastFrameAt = 0;
    let touch: (urgent?: boolean) => void = () => undefined;
    let terrain: TerrainLayer | null = null;
    let labelLayer: LabelLayer | null = null;
    let overlay: CampaignOverlay | null = null;
    let resizeObs: ResizeObserver | null = null;
    let hook: (Record<string, unknown> & { ready: boolean }) | null = null;
    const disposers: Array<() => void> = [];
    let localQuality: Quality | null = null;
    const forceGfx = (() => {
      try { return new URLSearchParams(window.location.search).has('gfx'); } catch { return false; }
    })();
    const gpuProbe = detectGpu(forceGfx);
    const detectedTier = gpuProbe.tier;
    const gpuName = gpuProbe.name;
    const effectiveQuality = (): Quality => localQuality ?? propsRef.current.quality;
    const resolvedTier = (q: Quality = effectiveQuality()): QualityTier => tierFor(q, detectedTier);
    const spec = (q: Quality = effectiveQuality()) => qualitySpec(q, detectedTier, window.devicePixelRatio || 1);
    let lastTierKey = '';
    const notifyTier = () => {
      const q = effectiveQuality();
      const tier = resolvedTier(q);
      const sp = spec(q);
      const key = `${q}:${tier}:${sp.dpr}:${sp.uniform}:${gpuName}`;
      if (key === lastTierKey) return;
      lastTierKey = key;
      propsRef.current.onTier?.({
        quality: q, tier, uniform: sp.uniform, resolution: sp.dpr,
        autoDetected: q === 'auto', gpu: gpuName,
      });
    };

    const fail = (reason: string) => {
      if (alive) propsRef.current.onFallback(reason);
    };
    const liteMode = () => effectiveQuality() === 'auto' && detectedTier === 'softwareLite';

    // Software-rasteriser (SwiftShader / llvmpipe) render scheduling: draw on demand instead of
    // animating continuously, so the simulation worker and the UI stay responsive.
    touch = (urgent = true) => {
      const now = performance.now();
      if (urgent) userHoldUntil = now + 320;
      if (!liteMode()) {
        if (idleStopped && app?.ticker) {
          idleStopped = false;
          app.ticker.start();
        }
        return;
      }
      if (urgent) {
        if (nextFrameTimer !== null) { window.clearTimeout(nextFrameTimer); nextFrameTimer = null; }
        if (app && idleStopped) {
          idleStopped = false;
          app.ticker.start();
        }
      } else if (idleStopped && nextFrameTimer === null && app) {
        // Non-interactive update (tick, projection, campaign progress): coalesce repaints.
        const delay = Math.max(0, 620 - (now - lastFrameAt));
        nextFrameTimer = window.setTimeout(() => {
          nextFrameTimer = null;
          if (app && idleStopped) {
            idleStopped = false;
            app.ticker.start();
          }
        }, delay);
      }
    };
    wakeRef.current = touch;
    const failureReason = (err: unknown) => (err instanceof Error && err.message ? err.message : typeof err === 'string' ? err : 'WebGL unavailable');

    const setup = async () => {
      try {
        const q = spec(effectiveQuality());
        app = new Application();
        await app.init({
          width: Math.max(320, host.clientWidth),
          height: Math.max(200, host.clientHeight),
          background: 0x060d14,
          antialias: true,
          autoDensity: true,
          resolution: q.dpr,
          preference: 'webgl',
          powerPreference: 'high-performance',
        });
      } catch (err) {
        fail(failureReason(err));
        try { app?.destroy({ removeView: true }, { children: true }); } catch { /* noop */ }
        return;
      }
      if (!alive) {
        try { app.destroy({ removeView: true }, { children: true }); } catch { /* noop */ }
        return;
      }
      const canvasEl = app.canvas as HTMLCanvasElement;
      canvasEl.style.display = 'block';
      canvasEl.style.width = '100%';
      canvasEl.style.height = '100%';
      canvasEl.setAttribute('aria-hidden', 'true');
      canvasEl.setAttribute('focusable', 'false');
      host.appendChild(canvasEl);
      // Listen on the whole map stage (not just the canvas) so wheel zoom, drag-pan, double-click
      // and right-click keep working over country label hit-targets and its DOM chrome. Chrome
      // controls stop propagation; the transparent label hit targets remain clickable when the
      // pointer does not move.
      const eventSurface = (canvasEl.closest('.map-stage') as HTMLElement | null) ?? host;
      const chromeSelector = '.map-tools, .map-construct-strip, .map-draw-bar, .map-minimap-wrap, .map-view-controls, .map-actions, .map-readout, .map-legend, .map-compass, .battle-marker, button:not(.map-hit-target), input, select, textarea, a';
      const isChromeTarget = (target: EventTarget | null): boolean => target instanceof Element && !!target.closest(chromeSelector);
      const isLabelHit = (target: EventTarget | null): boolean => target instanceof Element && !!target.closest('.map-hit-target');
      let suppressHitClickUntil = 0;
      const onClickCapture = (ev: MouseEvent) => {
        if (performance.now() < suppressHitClickUntil) {
          ev.preventDefault();
          ev.stopPropagation();
        }
      };

      try {
        // ---- Static data + textures ------------------------------------------------------
        const [world, detail, height, albedo, polity, coast, lights, lat, atlas] = await Promise.all([
          loadWorld(),
          loadDetail(),
          textureFromAsset('assets/map/height.webp', { mipmaps: true }),
          textureFromAsset('assets/map/albedo.webp', { mipmaps: true }),
          textureFromAsset('assets/map/polity.png', { nearest: true }),
          textureFromAsset('assets/map/coast.png'),
          textureFromAsset('assets/map/lights.webp'),
          textureFromAsset('assets/map/lat.png'),
          loadUnitAtlas(),
        ]);
        if (!alive) {
          [height, albedo, polity, coast, lights, lat].forEach((t) => t.destroy(true));
          atlas?.texture.destroy(true);
          return;
        }
        propsRef.current.onWorld(world);

        const vp = { width: Math.max(320, host.clientWidth), height: Math.max(200, host.clientHeight) };
        const noiseTex = textureFromCanvas(makeNoiseCanvas(256), true);
        const initialLut = buildLut(propsRef.current.mode, propsRef.current.projection, world);
        const lutTextures: [Texture, Texture] = [
          textureFromCanvas(lutToCanvas(initialLut)),
          textureFromCanvas(lutToCanvas(initialLut)),
        ];
        lutTextures[0].source.scaleMode = 'nearest';
        lutTextures[1].source.scaleMode = 'nearest';
        let lutActive = 0;
        let lutFading = false;
        let lutMix = 0;
        let currentMode: MapMode = propsRef.current.mode;

        terrain = createTerrainLayer({
          height, albedo, polity, coast, lights, noise: noiseTex, lat,
          lutA: lutTextures[0], lutB: lutTextures[1],
        });
        terrain.setLut('B', lutTextures[1]);
        terrain.uniforms.uViewport[0] = vp.width;
        terrain.uniforms.uViewport[1] = vp.height;
        app.stage.addChild(terrain.mesh);

        // ---- Static vector layers (world design coordinates) ------------------------------
        const worldLayer = new Container();
        worldLayer.eventMode = 'none';
        app.stage.addChild(worldLayer);

        const lakesG = new Graphics();
        for (const lake of detail.lakes) {
          for (const ring of lake.p) {
            lakesG.poly(ring.map((v) => v / 10), true);
            lakesG.fill({ color: 0x16455a, alpha: 0.90 });
          }
        }
        worldLayer.addChild(lakesG);

        const riverWidths: Record<number, number> = { 1: 0.46, 2: 0.37, 3: 0.29, 4: 0.22, 5: 0.16 };
        const riverGroups = new Map<number, Graphics>();
        for (const river of detail.rivers) {
          let g = riverGroups.get(river.r);
          if (!g) { g = new Graphics(); riverGroups.set(river.r, g); worldLayer.addChild(g); }
          for (const line of river.l) {
            for (let i = 0; i < line.length; i += 2) {
              const x = line[i] / 10, y = line[i + 1] / 10;
              if (i === 0) g.moveTo(x, y);
              else g.lineTo(x, y);
            }
          }
        }
        for (const [rank, g] of riverGroups) {
          g.stroke({ width: riverWidths[rank] ?? 0.16, color: 0x2c6a7e, alpha: 0.72, cap: 'round', join: 'round' });
        }

        const adminG = new Graphics();
        for (const area of detail.admin1) {
          for (const ring of area.r) {
            for (let i = 0; i < ring.length; i += 2) {
              const x = ring[i] / 10, y = ring[i + 1] / 10;
              if (i === 0) adminG.moveTo(x, y);
              else adminG.lineTo(x, y);
            }
            adminG.closePath();
          }
        }
        adminG.stroke({ width: 0.26, color: 0x0c151b, alpha: 0.45, join: 'round' });
        worldLayer.addChild(adminG);

        const urbanG = new Graphics();
        for (const area of detail.urban) {
          urbanG.poly(area.p.map((v) => v / 10), true);
          urbanG.fill({ color: 0xa89b83, alpha: 0.24 });
        }
        worldLayer.addChild(urbanG);

        const roadsG = new Graphics();
        const railsG = new Graphics();
        for (const route of detail.roads) {
          const g = route.r === 1 ? railsG : roadsG;
          for (let i = 0; i < route.p.length; i += 2) {
            const x = route.p[i] / 10, y = route.p[i + 1] / 10;
            if (i === 0) g.moveTo(x, y);
            else g.lineTo(x, y);
          }
        }
        roadsG.stroke({ width: 0.36, color: 0xd7c5a2, alpha: 0.30, cap: 'round', join: 'round' });
        railsG.stroke({ width: 0.40, color: 0x111a20, alpha: 0.55, cap: 'round', join: 'round' });
        worldLayer.addChild(railsG, roadsG);

        // ---- Borders + highlights ---------------------------------------------------------
        const borderLayer = new Container();
        borderLayer.eventMode = 'none';
        app.stage.addChild(borderLayer);
        const baseBorderG = new Graphics();
        const highlightG = new Graphics();
        borderLayer.addChild(baseBorderG, highlightG);
        let builtScale = 0;
        const rebuildBorders = (scale: number) => {
          builtScale = scale;
          baseBorderG.clear();
          for (const c of world.countries) {
            for (const ring of c.poly) {
              for (let i = 0; i < ring.length; i += 2) {
                const x = ring[i] / 10, y = ring[i + 1] / 10;
                if (i === 0) baseBorderG.moveTo(x, y);
                else baseBorderG.lineTo(x, y);
              }
              baseBorderG.closePath();
            }
          }
          baseBorderG.stroke({ width: 2.4 / scale, color: 0x03080c, alpha: 0.26, join: 'round', cap: 'round' });
          for (const c of world.countries) {
            for (const ring of c.poly) {
              for (let i = 0; i < ring.length; i += 2) {
                const x = ring[i] / 10, y = ring[i + 1] / 10;
                if (i === 0) baseBorderG.moveTo(x, y);
                else baseBorderG.lineTo(x, y);
              }
              baseBorderG.closePath();
            }
          }
          baseBorderG.stroke({ width: 0.92 / scale, color: 0x060b10, alpha: 0.88, join: 'round', cap: 'round' });
        };
        let hiKey = '';
        const rebuildHighlight = (scale: number, selectedSlot: number, hover: number) => {
          const key = `${scale.toFixed(4)}:${selectedSlot}:${hover}`;
          if (key === hiKey) return;
          hiKey = key;
          highlightG.clear();
          const selectedCountry = world.countries.find((c) => c.s === selectedSlot);
          const hoverCountry = hover ? world.countries.find((c) => c.i === hover) : undefined;
          if (hoverCountry && hoverCountry !== selectedCountry) {
            for (const ring of hoverCountry.poly) {
              for (let i = 0; i < ring.length; i += 2) {
                const x = ring[i] / 10, y = ring[i + 1] / 10;
                if (i === 0) highlightG.moveTo(x, y);
                else highlightG.lineTo(x, y);
              }
              highlightG.closePath();
            }
            highlightG.stroke({ width: 1.6 / scale, color: 0xdfe9ef, alpha: 0.46, join: 'round' });
          }
          if (selectedCountry) {
            for (const ring of selectedCountry.poly) {
              for (let i = 0; i < ring.length; i += 2) {
                const x = ring[i] / 10, y = ring[i + 1] / 10;
                if (i === 0) highlightG.moveTo(x, y);
                else highlightG.lineTo(x, y);
              }
              highlightG.closePath();
            }
            highlightG.stroke({ width: 5.0 / scale, color: 0xf2c879, alpha: 0.22, join: 'round' });
            highlightG.stroke({ width: 1.9 / scale, color: 0xf8e7c2, alpha: 0.95, join: 'round' });
          }
        };

        // ---- Screen-space overlays --------------------------------------------------------
        const markerG = new Graphics();
        markerG.eventMode = 'none';
        app.stage.addChild(markerG);
        const drawCityMarkers = (view: CameraView, v: { width: number; height: number }) => {
          markerG.clear();
          const zoom = view.zoom;
          let drawn = 0;
          for (const c of detail.cities) {
            const isCap = c.cap === 1;
            const pop = c.p;
            const minZoom = isCap
              ? (pop >= 6_000_000 ? 1.65 : pop >= 2_000_000 ? 2.3 : pop >= 1_000_000 ? 3.1 : pop >= 500_000 ? 4.1 : pop >= 250_000 ? 5.4 : pop >= 100_000 ? 7.4 : 9.6)
              : (pop >= 12_000_000 ? 1.65 : pop >= 6_000_000 ? 2.15 : pop >= 3_000_000 ? 2.8 : pop >= 1_500_000 ? 3.6 : pop >= 800_000 ? 4.6 : pop >= 400_000 ? 5.8 : pop >= 180_000 ? 7.2 : pop >= 80_000 ? 8.8 : 10.4);
            if (zoom < minZoom) continue;
            const [sx, sy] = worldToScreen(view, v, c.x / 10, c.y / 10);
            if (sx < -10 || sy < -10 || sx > v.width + 10 || sy > v.height + 10) continue;
            const a = Math.min(1, (zoom - minZoom) / 0.5);
            if (isCap) {
              // Capitals are stars: dark halo star, gold star, bright core. The DOM capital label
              // is anchored to the right of this marker (see labels.ts CAPITAL_STAR_OFFSET).
              const r = zoom >= 16 ? 7.4 : zoom >= 9 ? 6.6 : zoom >= 5 ? 5.8 : zoom >= 3.5 ? 5.0 : 4.0;
              markerG.poly(starPoints(sx, sy, r + 1.7, (r + 1.7) * 0.45));
              markerG.fill({ color: 0x05090d, alpha: 0.94 * a });
              markerG.poly(starPoints(sx, sy, r, r * 0.45));
              markerG.fill({ color: 0xffd784, alpha: 0.99 * a });
              markerG.circle(sx, sy, Math.max(0.9, r * 0.18));
              markerG.fill({ color: 0xfff7e4, alpha: 0.95 * a });
            } else {
              const r = zoom >= 6 ? (pop >= 5_000_000 ? 2.8 : pop >= 1_000_000 ? 2.3 : 1.9) : (pop >= 8_000_000 ? 2.3 : pop >= 2_000_000 ? 1.8 : 1.4);
              markerG.circle(sx, sy, r + 1.3);
              markerG.fill({ color: 0x05090d, alpha: 0.85 * a });
              markerG.circle(sx, sy, r);
              markerG.fill({ color: 0xf0eadb, alpha: 0.92 * a });
            }
            drawn += 1;
            if (drawn > 520) break;
          }
          return drawn;
        };

        overlay = createCampaignOverlay({ world, atlas });
        app.stage.addChild(overlay.container);
        const boxEl = document.createElement('div');
        boxEl.className = 'map-box-select';
        host.appendChild(boxEl);
        disposers.push(() => boxEl.remove());

        const labelHost = propsRef.current.labelHostRef.current;
        if (labelHost) {
          labelLayer = new LabelLayer({
            host: labelHost,
            world,
            detail,
            onSelect: (slot) => propsRef.current.onSelect(slot),
            onInspectCountry: (c) => propsRef.current.onInspectCountry?.(c),
            countryName: (c) => propsRef.current.countryName(c),
            hitLabel: (c) => propsRef.current.hitLabel(c),
          });
        }

        // ---- Hit testing ------------------------------------------------------------------
        const hitGrid = makeHitGrid(world);
        const exactPlayable = world.countries.filter((c) => c.s >= 0);
        const countryById = new Map(world.countries.map((c) => [c.i, c]));
        const hitCountry = (x: number, y: number): WorldCountry | null => {
          let best: WorldCountry | null = null;
          for (const c of exactPlayable) {
            if (x < c.b[0] / 10 - 0.2 || x > c.b[2] / 10 + 0.2 || y < c.b[1] / 10 - 0.2 || y > c.b[3] / 10 + 0.2) continue;
            if (evenOddContains(c.poly, x, y) && (!best || c.a < best.a)) best = c;
          }
          if (best) return best;
          const gx = Math.max(0, Math.min(hitGrid.w - 1, Math.floor((x / MAP_WIDTH) * hitGrid.w)));
          const gy = Math.max(0, Math.min(hitGrid.h - 1, Math.floor((y / MAP_HEIGHT) * hitGrid.h)));
          const id = hitGrid.grid[gy * hitGrid.w + gx];
          return id ? countryById.get(id) ?? null : null;
        };

        // ---- Camera + input state ---------------------------------------------------------
        const initialCam = propsRef.current.initialCamera;
        let current: CameraState = initialCam
          ? clampCamera({ x: initialCam.x, y: initialCam.y, zoom: initialCam.zoom }, vp)
          : { x: MAP_WIDTH / 2, y: MAP_HEIGHT / 2, zoom: 1 };
        let target: CameraState = { ...current };
        let dragging = false;
        let dragStartedOnHit = false;
        let dragMoved = 0;
        let dragStartScreen = { x: 0, y: 0 };
        let dragStartTarget = { ...target };
        let dragStartTime = 0;
        let prevPointer = { x: 0, y: 0, t: 0 };
        const vel = { x: 0, y: 0 };
        const pointers = new Map<number, { x: number; y: number }>();
        let pinchStartDist = 0;
        let pinchStartZoom = 1;
        let pinchAnchor: [number, number] | null = null;
        let hoverId = 0;
        let selectedSlot = propsRef.current.selected;
        let showLabels = propsRef.current.showLabels;
        let reducedMotion = propsRef.current.reducedMotion;
        let forceOverlay = true;
        let failedFallback = false;
        let atmoNight = 0;
        let atmoDusk = 0;
        let time = 0;
        let visibleLabels = 0;
        let visibleUnits = 0;
        let lastOverlayKey = '';
        let labelUpdateMs = 0;
        let atmoOverride: Atmosphere | null = null;
        let lastAtmoProp: Atmosphere = propsRef.current.atmosphere;
        let lastCamCb = '';
        let fpsEma = 60;
        let frameMsEma = 16.7;
        let frameMsP95 = 16.7;
        let lastFrame = performance.now();
        const frameSamples: number[] = [];
        let diag: MapDiagnostics = {
          fps: 0, frameMs: 0, frameMsP95: 0, zoom: 1, semantic: 'global', quality: effectiveQuality(),
          tier: resolvedTier(), uniform: spec().uniform, autoDetected: effectiveQuality() === 'auto', gpu: gpuName,
          backend: 'webgl', labels: 0, units: 0, drawCalls: 0, textures: 9, resolution: spec().dpr, labelUpdateMs: 0,
        };
        let boxSelecting = false;
        let boxStart = { x: 0, y: 0 };
        let boxCurrent = { x: 0, y: 0 };
        let lastHoverMap: [number, number] | null = null;
        const boxElRef = host.querySelector('.map-box-select') as HTMLDivElement | null;
        const updateBoxEl = () => {
          if (!boxElRef) return;
          if (!boxSelecting) { boxElRef.style.display = 'none'; return; }
          const x = Math.min(boxStart.x, boxCurrent.x);
          const y = Math.min(boxStart.y, boxCurrent.y);
          const w = Math.abs(boxCurrent.x - boxStart.x);
          const h = Math.abs(boxCurrent.y - boxStart.y);
          boxElRef.style.display = 'block';
          boxElRef.style.left = `${x}px`;
          boxElRef.style.top = `${y}px`;
          boxElRef.style.width = `${w}px`;
          boxElRef.style.height = `${h}px`;
        };
        const viewRef = (): CameraView => toView(current, vp);
        const setTarget = (cam: CameraState) => { target = clampCamera(cam, vp); };
        const makePointerInfo = (sx: number, sy: number): MapPointerInfo => {
          const view = toView(current, vp);
          const [mx, my] = screenToWorld(view, vp, sx, sy);
          const country = hitCountry(mx, my);
          const unit = overlay ? overlay.hitTest(sx, sy, view) : null;
          const battle = overlay ? overlay.hitBattle(sx, sy, view, vp) : false;
          return { mapX: mx, mapY: my, screenX: sx, screenY: sy, country, unit, battle };
        };
        const setCamera = (cam: Partial<CameraState>, immediate = true) => {
          const next = clampCamera({ x: cam.x ?? target.x, y: cam.y ?? target.y, zoom: cam.zoom ?? target.zoom }, vp);
          target = next;
          if (immediate) current = { ...next };
          vel.x = 0; vel.y = 0;
          forceOverlay = true;
        };
        const emitCamera = (force = false) => {
          const view = viewRef();
          const key = `${view.x.toFixed(1)}:${view.y.toFixed(1)}:${view.zoom.toFixed(3)}:${vp.width}:${vp.height}`;
          if (force || key !== lastCamCb) {
            lastCamCb = key;
            propsRef.current.onCamera(view);
          }
        };

        const localPoint = (ev: PointerEvent | WheelEvent | MouseEvent) => {
          const rect = canvasEl.getBoundingClientRect();
          return { x: ev.clientX - rect.left, y: ev.clientY - rect.top };
        };
        const onPointerDown = (ev: PointerEvent) => {
          if (isChromeTarget(ev.target)) return;
          const middlePan = ev.pointerType === 'mouse' && ev.button === 1;
          if (ev.pointerType === 'mouse' && ev.button !== 0 && !middlePan) return;
          if (middlePan) ev.preventDefault();
          const p = localPoint(ev);
          pointers.set(ev.pointerId, p);
          dragStartedOnHit = isLabelHit(ev.target);
          // Do not capture the pointer on a label hit-target yet: a normal click must still reach
          // the button to select its country. Capture is taken on the first drag move instead.
          if (!dragStartedOnHit) {
            try { eventSurface.setPointerCapture(ev.pointerId); } catch { /* synthetic events */ }
          }
          if (ev.button === 0 && !middlePan && propsRef.current.campaign) {
            const mode = propsRef.current.campaign.mode;
            if (mode === 'select' || (ev.shiftKey && pointers.size === 1 && !dragStartedOnHit)) {
              const info = makePointerInfo(p.x, p.y);
              if (mode === 'select' || (!info.unit && !info.battle)) {
                boxSelecting = true;
                boxStart = { x: p.x, y: p.y };
                boxCurrent = { x: p.x, y: p.y };
                dragging = false;
                updateBoxEl();
                return;
              }
            }
          }
          if (pointers.size === 2) {
            const pts = [...pointers.values()];
            pinchStartDist = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
            pinchStartZoom = target.zoom;
            pinchAnchor = [(pts[0].x + pts[1].x) / 2, (pts[0].y + pts[1].y) / 2];
            dragging = false;
            return;
          }
          dragging = true;
          dragMoved = 0;
          dragStartScreen = p;
          dragStartTarget = { ...target };
          dragStartTime = performance.now();
          prevPointer = { x: p.x, y: p.y, t: dragStartTime };
          vel.x = 0; vel.y = 0;
          eventSurface.style.cursor = 'grabbing';
        };
        const onPointerMove = (ev: PointerEvent) => {
          const p = localPoint(ev);
          if (pointers.has(ev.pointerId)) pointers.set(ev.pointerId, p);
          if (boxSelecting) {
            boxCurrent = { x: p.x, y: p.y };
            updateBoxEl();
            return;
          }
          if (pointers.size === 2 && pinchAnchor) {
            const pts = [...pointers.values()];
            const dist = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
            const mid: [number, number] = [(pts[0].x + pts[1].x) / 2, (pts[0].y + pts[1].y) / 2];
            if (pinchStartDist > 4) {
              const next = clampZoom(pinchStartZoom * (dist / pinchStartDist));
              target = zoomAround(target, vp, mid[0], mid[1], next);
              current = { ...target };
            }
            return;
          }
          if (dragging) {
            const view = toView(target, vp);
            const dx = p.x - dragStartScreen.x;
            const dy = p.y - dragStartScreen.y;
            dragMoved = Math.max(dragMoved, Math.hypot(dx, dy));
            if (dragStartedOnHit && dragMoved >= 5) {
              try { eventSurface.setPointerCapture(ev.pointerId); } catch { /* synthetic events */ }
            }
            setTarget({ x: dragStartTarget.x - dx / view.scale, y: dragStartTarget.y - dy / view.scale, zoom: target.zoom });
            current = { ...target };
            const now = performance.now();
            const dt = Math.max(4, now - prevPointer.t);
            if (dt < 100) {
              const ivx = -(p.x - prevPointer.x) / view.scale / dt;
              const ivy = -(p.y - prevPointer.y) / view.scale / dt;
              vel.x = vel.x * 0.55 + ivx * 0.45;
              vel.y = vel.y * 0.55 + ivy * 0.45;
            }
            prevPointer = { x: p.x, y: p.y, t: now };
            return;
          }
          const view = toView(current, vp);
          const info = makePointerInfo(p.x, p.y);
          lastHoverMap = [info.mapX, info.mapY];
          propsRef.current.onMapHover(info);
          const hit = info.country;
          const id = hit ? hit.i : 0;
          if (id !== hoverId) {
            hoverId = id;
            propsRef.current.onHoverCountry(hit);
            if (terrain) terrain.uniforms.uHover = id;
            rebuildHighlight(view.scale, selectedSlot, hoverId);
            forceOverlay = true;
          }
          const clickable = !!info.unit || !!info.battle || (!!propsRef.current.campaign && propsRef.current.campaign.mode !== 'default');
          eventSurface.style.cursor = clickable ? 'pointer' : 'grab';
        };
        const onPointerUp = (ev: PointerEvent) => {
          pointers.delete(ev.pointerId);
          if (pointers.size < 2) pinchAnchor = null;
          if (boxSelecting) {
            boxSelecting = false;
            updateBoxEl();
            const p = localPoint(ev);
            const view = toView(current, vp);
            const [x0, y0] = screenToWorld(view, vp, boxStart.x, boxStart.y);
            const [x1, y1] = screenToWorld(view, vp, p.x, p.y);
            const w = Math.abs(boxCurrent.x - boxStart.x), h = Math.abs(boxCurrent.y - boxStart.y);
            vel.x = 0; vel.y = 0;
            if (w > 5 && h > 5) {
              propsRef.current.onBoxSelect({ x0: Math.min(x0, x1), y0: Math.min(y0, y1), x1: Math.max(x0, x1), y1: Math.max(y0, y1) }, ev.shiftKey);
            }
            return;
          }
          if (!dragging) return;
          dragging = false;
          eventSurface.style.cursor = '';
          if (dragMoved >= 5 && dragStartedOnHit) {
            // A pan started over a country label hit-target must not also select that country.
            suppressHitClickUntil = performance.now() + 300;
            forceOverlay = true;
            vel.x = 0; vel.y = 0;
            return;
          }
          if (dragMoved < 5) {
            if (dragStartedOnHit) { vel.x = 0; vel.y = 0; return; }
            const p = localPoint(ev);
            const info = makePointerInfo(p.x, p.y);
            propsRef.current.onMapClick(info, { shift: ev.shiftKey, alt: ev.altKey });
            vel.x = 0; vel.y = 0;
            return;
          }
          if (performance.now() - prevPointer.t > 90) { vel.x = 0; vel.y = 0; }
          const speed = Math.hypot(vel.x, vel.y);
          if (speed > 0.8) { vel.x = 0; vel.y = 0; }
          forceOverlay = true;
        };
        const onPointerCancel = (ev: PointerEvent) => {
          pointers.delete(ev.pointerId);
          dragging = false;
          boxSelecting = false;
          updateBoxEl();
          pinchAnchor = null;
          dragStartedOnHit = false;
          eventSurface.style.cursor = '';
          vel.x = 0; vel.y = 0;
        };
        const onPointerLeave = () => {
          if (dragging) return;
          lastHoverMap = null;
          propsRef.current.onMapHover(null);
          if (hoverId !== 0) {
            hoverId = 0;
            propsRef.current.onHoverCountry(null);
            if (terrain) terrain.uniforms.uHover = 0;
            rebuildHighlight(toView(current, vp).scale, selectedSlot, 0);
            forceOverlay = true;
          }
        };
        const onContextMenu = (ev: MouseEvent) => {
          ev.preventDefault();
          if (isChromeTarget(ev.target) || !propsRef.current.campaign) return;
          const p = localPoint(ev);
          const info = makePointerInfo(p.x, p.y);
          propsRef.current.onMapRightClick(info, { shift: ev.shiftKey });
        };
        const onWheel = (ev: WheelEvent) => {
          if (isChromeTarget(ev.target)) return;
          ev.preventDefault();
          const p = localPoint(ev);
          let dy = ev.deltaY;
          if (ev.deltaMode === 1) dy *= 18;
          else if (ev.deltaMode === 2) dy *= 140;
          if (ev.ctrlKey) dy *= 0.35;
          const factor = Math.exp(-dy * 0.00165);
          target = zoomAround(target, vp, p.x, p.y, target.zoom * factor);
          vel.x = 0; vel.y = 0;
        };
        const onDblClick = (ev: MouseEvent) => {
          if (isChromeTarget(ev.target)) return;
          const p = localPoint(ev);
          const info = makePointerInfo(p.x, p.y);
          if (info.unit || info.battle) return;
          target = zoomAround(target, vp, p.x, p.y, target.zoom * (ev.shiftKey ? 0.55 : 1.9));
        };
        const onContextLost = (ev: Event) => {
          ev.preventDefault();
          if (alive && !failedFallback) { failedFallback = true; fail('webgl-context-lost'); }
        };
        eventSurface.addEventListener('pointerdown', onPointerDown);
        eventSurface.addEventListener('pointermove', onPointerMove);
        eventSurface.addEventListener('pointerup', onPointerUp);
        eventSurface.addEventListener('pointercancel', onPointerCancel);
        eventSurface.addEventListener('pointerleave', onPointerLeave);
        eventSurface.addEventListener('wheel', onWheel, { passive: false });
        eventSurface.addEventListener('dblclick', onDblClick);
        eventSurface.addEventListener('contextmenu', onContextMenu);
        eventSurface.addEventListener('click', onClickCapture, true);
        canvasEl.addEventListener('webglcontextlost', onContextLost);
        disposers.push(() => {
          eventSurface.removeEventListener('pointerdown', onPointerDown);
          eventSurface.removeEventListener('pointermove', onPointerMove);
          eventSurface.removeEventListener('pointerup', onPointerUp);
          eventSurface.removeEventListener('pointercancel', onPointerCancel);
          eventSurface.removeEventListener('pointerleave', onPointerLeave);
          eventSurface.removeEventListener('wheel', onWheel);
          eventSurface.removeEventListener('dblclick', onDblClick);
          eventSurface.removeEventListener('contextmenu', onContextMenu);
          eventSurface.removeEventListener('click', onClickCapture, true);
          canvasEl.removeEventListener('webglcontextlost', onContextLost);
          eventSurface.style.cursor = '';
        });

        // ---- Resize ------------------------------------------------------------------------
        const applyResize = () => {
          const w = Math.max(320, host.clientWidth);
          const h = Math.max(200, host.clientHeight);
          if (w === vp.width && h === vp.height) return;
          vp.width = w; vp.height = h;
          app?.renderer.resize(w, h, spec(effectiveQuality()).dpr);
          target = clampCamera(target, vp);
          current = clampCamera(current, vp);
          if (terrain) { terrain.uniforms.uViewport[0] = w; terrain.uniforms.uViewport[1] = h; }
          forceOverlay = true;
          touch(true);
        };
        app.renderer.resize(vp.width, vp.height, spec(effectiveQuality()).dpr);
        resizeObs = new ResizeObserver(applyResize);
        resizeObs.observe(host);

        // ---- Mode LUT crossfade ------------------------------------------------------------
        const setLutFromCanvas = (slot: number, sourceCanvas: HTMLCanvasElement) => {
          const old = lutTextures[slot];
          const tex = textureFromCanvas(sourceCanvas);
          tex.source.scaleMode = 'nearest';
          lutTextures[slot] = tex;
          terrain?.setLut(slot === 0 ? 'A' : 'B', tex);
          // The old 256x1 source is no longer referenced after the bind-group swap.
          try { old.destroy(true); } catch { /* noop */ }
        };
        const applyMode = (mode: MapMode, immediate = false) => {
          if (mode === currentMode && !immediate) return;
          currentMode = mode;
          const lut = buildLut(mode, propsRef.current.projection, world);
          const srcCanvas = lutToCanvas(lut);
          if (immediate || reducedMotion) {
            lutFading = false;
            lutMix = 0;
            setLutFromCanvas(0, srcCanvas);
            lutActive = 0;
            if (terrain) terrain.uniforms.uLutMix = 0;
            forceOverlay = true;
            return;
          }
          const dst = 1 - lutActive;
          setLutFromCanvas(dst, srcCanvas);
          lutMix = 0;
          lutFading = true;
          if (terrain) terrain.uniforms.uLutMix = 0;
          forceOverlay = true;
        };

        const campaignBusy = (): boolean => {
          const c = propsRef.current.campaign;
          if (!c) return false;
          if (propsRef.current.preview) return true;
          const units = Object.values(c.state.units);
          for (const u of units) {
            if (u.orderQueue.length > 0) return true;
            if (u.order && u.order.etaTicks > 0 && u.order.progress < 1) return true;
          }
          return false;
        };

        // ---- Frame loop --------------------------------------------------------------------
        const tick = (ticker: Ticker) => {
          const now = performance.now();
          const deltaMs = Math.min(80, Math.max(0, now - lastFrame));
          lastFrame = now;
          const dt = Math.min(0.06, ticker.deltaMS / 1000 || 0.016);
          time += dt;
          if (deltaMs > 0) {
            frameMsEma = frameMsEma * 0.9 + deltaMs * 0.1;
            frameSamples.push(deltaMs);
            if (frameSamples.length > 180) frameSamples.shift();
            if (frameSamples.length % 20 === 0) {
              const sorted = [...frameSamples].sort((a, b) => a - b);
              frameMsP95 = sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))] ?? frameMsEma;
            }
            if (deltaMs > 0.5) fpsEma = fpsEma * 0.92 + (1000 / deltaMs) * 0.08;
          }
          if (!terrain) return;

          // Inertia + camera smoothing
          const speed = Math.hypot(vel.x, vel.y);
          if (!dragging && speed > 0.004) {
            setTarget({ x: target.x + vel.x * deltaMs, y: target.y + vel.y * deltaMs, zoom: target.zoom });
            const decay = Math.exp(-deltaMs / 190);
            vel.x *= decay; vel.y *= decay;
            if (Math.hypot(vel.x, vel.y) < 0.01) { vel.x = 0; vel.y = 0; }
          }
          if (!dragging) {
            const k = reducedMotion ? 1 : 1 - Math.exp(-deltaMs / 76);
            current = {
              x: current.x + (target.x - current.x) * k,
              y: current.y + (target.y - current.y) * k,
              zoom: current.zoom + (target.zoom - current.zoom) * k,
            };
            if (Math.abs(target.x - current.x) < 0.01 && Math.abs(target.y - current.y) < 0.01 && Math.abs(target.zoom - current.zoom) < 0.0004) {
              current = { ...target };
            }
          }
          const view = toView(current, vp);

          // LUT crossfade
          if (lutFading) {
            lutMix = Math.min(1, lutMix + deltaMs / 360);
            terrain.uniforms.uLutMix = easeOut(lutMix);
            if (lutMix >= 1) {
              lutFading = false;
              const src = lutTextures[1 - lutActive];
              const res = src.source.resource as HTMLCanvasElement;
              const dstCanvas = document.createElement('canvas');
              dstCanvas.width = 256; dstCanvas.height = 1;
              dstCanvas.getContext('2d')?.drawImage(res, 0, 0);
              lutActive = 1 - lutActive;
              setLutFromCanvas(1 - lutActive, dstCanvas);
              terrain.uniforms.uLutMix = 0;
              forceOverlay = true;
            }
          }

          // Atmosphere fades
          const effAtmo = atmoOverride ?? propsRef.current.atmosphere;
          if (propsRef.current.atmosphere !== lastAtmoProp) { lastAtmoProp = propsRef.current.atmosphere; atmoOverride = null; }
          const [tn, td] = effAtmo === 'night' ? [1, 0] : effAtmo === 'dusk' ? [0, 0.9] : [0, 0];
          const ak = reducedMotion ? 1 : Math.min(1, deltaMs / 320);
          atmoNight += (tn - atmoNight) * ak;
          atmoDusk += (td - atmoDusk) * ak;

          // Shader uniforms
          const u = terrain.uniforms;
          u.uViewport[0] = vp.width; u.uViewport[1] = vp.height;
          u.uCam[0] = current.x; u.uCam[1] = current.y;
          u.uScale = view.scale;
          u.uZoomRel = current.zoom;
          u.uTime = reducedMotion ? 0 : time;
          u.uTint = currentMode === 'terrain' ? 0 : currentMode === 'political' ? 0.48 : 0.54;
          u.uNight = atmoNight;
          u.uDusk = atmoDusk;
          u.uClouds = atmoNight > 0.5 ? 0.25 : 0.62;
          u.uSelected = selectedSlot >= 0 ? (world.countries.find((c) => c.s === selectedSlot)?.i ?? 0) : 0;
          u.uHover = hoverId;
          u.uHaze = 0.055 * (1 - smoothstep(1.15, 2.8, current.zoom));
          u.uQuality = spec(effectiveQuality()).uniform;
          syncTerrain(terrain);

          // World container transform
          const tx = vp.width / 2 - current.x * view.scale;
          const ty = vp.height / 2 - current.y * view.scale;
          worldLayer.position.set(tx, ty);
          worldLayer.scale.set(view.scale);
          borderLayer.position.set(tx, ty);
          borderLayer.scale.set(view.scale);

          const zr = current.zoom;
          lakesG.alpha = 0.92;
          for (const g of riverGroups.values()) g.alpha = 1;
          adminG.alpha = smoothstep(1.8, 3.2, zr) * 0.9;
          urbanG.alpha = smoothstep(2.4, 4.2, zr);
          roadsG.alpha = smoothstep(3.0, 4.8, zr) * 0.95;
          railsG.alpha = smoothstep(3.4, 5.2, zr) * 0.9;

          if (builtScale === 0 || Math.abs(view.scale / builtScale - 1) > 0.06) {
            rebuildBorders(view.scale);
          }
          rebuildHighlight(builtScale || view.scale, selectedSlot, hoverId);

          // Overlay redraw when camera / selection / hover / labels changed
          const overlayKey = `${view.x.toFixed(2)}:${view.y.toFixed(2)}:${view.zoom.toFixed(4)}:${vp.width}:${vp.height}:${selectedSlot}:${hoverId}:${showLabels ? 1 : 0}`;
          const camChanged = overlayKey !== lastOverlayKey || forceOverlay;
          if (camChanged) {
            lastOverlayKey = overlayKey;
            forceOverlay = false;
            if (labelLayer) {
              const labelStart = performance.now();
              visibleLabels = labelLayer.update(view, vp, selectedSlot, hoverId, showLabels);
              labelLayer.updateHitTargets(view, vp, world);
              const elapsed = performance.now() - labelStart;
              labelUpdateMs = labelUpdateMs === 0 ? elapsed : labelUpdateMs * 0.9 + elapsed * 0.1;
            }
            drawCityMarkers(view, vp);
            emitCamera();
          }
          if (overlay) {
            const camp = propsRef.current.campaign;
            if (camp) {
              const activeSlot = camp.projection?.countries.find((c) => c.tag === camp.state.activeTag)?.slot ?? selectedSlot;
              overlay.update(view, vp, camp, {
                time: reducedMotion ? 0 : time,
                reducedMotion,
                quality: spec(effectiveQuality()).uniform,
                activeTag: camp.state.activeTag,
                activeSlot,
                preview: propsRef.current.preview,
                planCursor: lastHoverMap,
                selectedBattleFront: null,
                tick: camp.tick,
              });
              visibleUnits = current.zoom >= 4.1 ? Object.keys(camp.state.units).length : 0;
            } else {
              visibleUnits = 0;
            }
          }

          const rendererAny = app?.renderer as unknown as { info?: { render?: { drawCalls?: number } } };
          diag = {
            fps: Math.round(fpsEma * 10) / 10,
            frameMs: Math.round(frameMsEma * 100) / 100,
            frameMsP95: Math.round(frameMsP95 * 100) / 100,
            zoom: Math.round(current.zoom * 1000) / 1000,
            semantic: semanticFor(current.zoom),
            quality: effectiveQuality(),
            tier: resolvedTier(),
            uniform: spec(effectiveQuality()).uniform,
            autoDetected: effectiveQuality() === 'auto',
            gpu: gpuName,
            backend: 'webgl2',
            labels: visibleLabels,
            units: visibleUnits,
            drawCalls: rendererAny?.info?.render?.drawCalls ?? 0,
            textures: atlas ? 10 : 9,
            resolution: spec(effectiveQuality()).dpr,
            labelUpdateMs: Math.round(labelUpdateMs * 100) / 100,
          };

          if (liteMode()) {
            lastFrameAt = performance.now();
            const moving = Math.abs(current.x - target.x) + Math.abs(current.y - target.y) > 0.02 || Math.abs(current.zoom - target.zoom) > 0.002;
            const recentInput = lastFrameAt < userHoldUntil;
            if (!moving && !recentInput) {
              // One frame per wake: stop now (this frame still renders). While formations are in
              // motion the campaign loop re-arms a throttled frame.
              idleStopped = true;
              app?.ticker.stop();
              if (campaignBusy() && nextFrameTimer === null) {
                nextFrameTimer = window.setTimeout(() => {
                  nextFrameTimer = null;
                  if (app && idleStopped) {
                    idleStopped = false;
                    app.ticker.start();
                  }
                }, 650);
              }
            } else if (app?.ticker) {
              const want = moving ? 30 : 12;
              if (app.ticker.maxFPS !== want) app.ticker.maxFPS = want;
            }
          }
        };

        // ---- Prop sync (polled in the ticker; cheap identity comparisons) -----------------
        let lastProjection = propsRef.current.projection;
        let lastSelected = propsRef.current.selected;
        let lastMode = propsRef.current.mode;
        let lastQuality = propsRef.current.quality;
        let lastLabels = propsRef.current.showLabels;
        let lastReduced = propsRef.current.reducedMotion;
        const syncProps = () => {
          const p = propsRef.current;
          if (!labelLayer && p.labelHostRef.current) {
            labelLayer = new LabelLayer({
              host: p.labelHostRef.current,
              world,
              detail,
              onSelect: (slot) => propsRef.current.onSelect(slot),
              onInspectCountry: (c) => propsRef.current.onInspectCountry?.(c),
              countryName: (c) => propsRef.current.countryName(c),
              hitLabel: (c) => propsRef.current.hitLabel(c),
            });
            forceOverlay = true;
          }
          if (p.projection !== lastProjection) {
            lastProjection = p.projection;
            if (currentMode !== 'terrain' && !lutFading) {
              setLutFromCanvas(lutActive, lutToCanvas(buildLut(currentMode, p.projection, world)));
            }
            forceOverlay = true;
          }
          if (p.mode !== lastMode) {
            lastMode = p.mode;
            applyMode(p.mode, false);
          }
          if (p.selected !== lastSelected) {
            lastSelected = p.selected;
            selectedSlot = p.selected;
            forceOverlay = true;
          }
          if (p.quality !== lastQuality) {
            lastQuality = p.quality;
            localQuality = null;
            app?.renderer.resize(vp.width, vp.height, spec(effectiveQuality()).dpr);
            forceOverlay = true;
            notifyTier();
          }
          if (p.showLabels !== lastLabels) {
            lastLabels = p.showLabels;
            showLabels = p.showLabels;
            labelLayer?.setVisible(showLabels);
            forceOverlay = true;
          }
          if (p.reducedMotion !== lastReduced) {
            lastReduced = p.reducedMotion;
            reducedMotion = p.reducedMotion;
            forceOverlay = true;
          }
        };

        ctrlRef.current = {
          reset: () => { touch(); setCamera({ x: MAP_WIDTH / 2, y: MAP_HEIGHT / 2, zoom: 1 }, false); },
          zoomBy: (factor: number) => { touch(); target = zoomAround(target, vp, vp.width / 2, vp.height / 2, target.zoom * factor); },
          setCamera: (cam, immediate) => { touch(); setCamera(cam, immediate); },
          panBy: (dx, dy) => { touch(); const view = toView(target, vp); setTarget({ x: target.x + dx / view.scale, y: target.y + dy / view.scale, zoom: target.zoom }); },
          getCamera: () => ({ ...target }),
          focus: (slot: number) => {
            const c = world.countries.find((x) => x.s === slot);
            if (!c) return;
            setTarget({ x: c.l[0] / 10, y: c.l[1] / 10, zoom: Math.max(target.zoom, 4.2) });
          },
          diagnostics: () => diag,
        };

        app.ticker.add(tick, undefined, UPDATE_PRIORITY.HIGH);
        app.ticker.add(syncProps, undefined, UPDATE_PRIORITY.NORMAL);
        if (liteMode() && app.ticker) app.ticker.maxFPS = 30;

        const onUserInput = () => touch(true);
        const wakeEvents: Array<keyof HTMLElementEventMap> = ['pointerdown', 'pointermove', 'pointerup', 'wheel', 'keydown', 'touchstart'];
        for (const ev of wakeEvents) host.addEventListener(ev, onUserInput, { passive: true });
        window.addEventListener('keydown', onUserInput, { passive: true });
        disposers.push(() => {
          for (const ev of wakeEvents) host.removeEventListener(ev, onUserInput);
          window.removeEventListener('keydown', onUserInput);
        });

        // Initial draws
        notifyTier();
        rebuildBorders(viewRef().scale);
        forceOverlay = true;
        emitCamera(true);

        hook = {
          ready: true,
          setCamera: (cam: { x?: number; y?: number; zoom?: number }) => { touch(); setCamera(cam, true); },
          getCamera: () => ({ ...current }),
          setMode: (m: MapMode) => { touch(); applyMode(m, true); },
          setAtmosphere: (a: Atmosphere) => {
            touch();
            atmoOverride = a;
            const [n, d] = a === 'night' ? [1, 0] : a === 'dusk' ? [0, 0.9] : [0, 0];
            atmoNight = n; atmoDusk = d;
            forceOverlay = true;
          },
          setQuality: (q: Quality) => {
            localQuality = q;
            touch();
            if (app?.ticker) app.ticker.maxFPS = 0;
            app?.renderer.resize(vp.width, vp.height, spec(effectiveQuality()).dpr);
            forceOverlay = true;
            notifyTier();
          },
          getDiagnostics: () => diag,
          zoomBy: (f: number) => { target = zoomAround(target, vp, vp.width / 2, vp.height / 2, target.zoom * f); },
          focusCountry: (slot: number) => ctrlRef.current?.focus(slot),
        };
        (window as unknown as { __redlineMap?: typeof hook }).__redlineMap = hook;
        requestAnimationFrame(() => {
          if (alive) propsRef.current.onReady();
        });
      } catch (err) {
        fail(failureReason(err));
      }
    };

    void setup();

    return () => {
      alive = false;
      if (wakeRef.current === touch) wakeRef.current = null;
      if (nextFrameTimer !== null) { window.clearTimeout(nextFrameTimer); nextFrameTimer = null; }
      resizeObs?.disconnect();
      for (const d of disposers) d();
      try { overlay?.destroy(); } catch { /* noop */ }
      try { labelLayer?.destroy(); } catch { /* noop */ }
      try { (app?.ticker as unknown as { removeAll?: () => void } | undefined)?.removeAll?.(); } catch { /* noop */ }
      try { app?.destroy({ removeView: true }, { children: true }); } catch { /* noop */ }
      const w = window as unknown as { __redlineMap?: unknown };
      if (w.__redlineMap && w.__redlineMap === hook) delete w.__redlineMap;
      ctrlRef.current = null;
      terrain = null;
      labelLayer = null;
      overlay = null;
      app = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return <div ref={hostRef} className="pixi-map" data-testid="pixi-map" />;
});

export default PixiMap;
