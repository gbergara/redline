// DOM label overlay for the map: country names, hierarchical city labels, sea names, major
// geographic features and accessible hit targets for the twelve playable nations. All elements are
// positioned imperatively from the camera so panning/zooming never re-renders React.

import type { CameraView, City, DetailData, SemanticLevel, WorldCountry, WorldData } from './types';
import { MAP_HEIGHT, MAP_WIDTH, semanticFor } from './types';
import { worldToScreen } from './camera';

export interface LabelLayerOptions {
  host: HTMLDivElement;
  world: WorldData;
  detail: DetailData;
  onSelect: (slot: number) => void;
  onInspectCountry?: (c: WorldCountry) => void;
  countryName: (c: WorldCountry) => string;
  hitLabel: (c: WorldCountry) => string;
}

type LabelKind = 'country' | 'city' | 'sea' | 'terrain' | 'capital';

interface LabelItem {
  key: string;
  kind: LabelKind;
  text: string;
  x: number;
  y: number;
  /** base priority (higher places first) */
  priority: number;
  minZoom: number;
  maxZoom: number;
  fadeIn: number;
  fadeOut: number;
  fontSize: number;
  weight: number;
  italic: boolean;
  tracking: number;
  uppercase: boolean;
  color?: string;
  id?: number;
  slot?: number;
  el: HTMLDivElement | null;
  w: number;
  h: number;
  lastX: number;
  lastY: number;
  lastOpacity: number;
  shown: boolean;
}

interface TerrainFeature {
  n: string;
  lon: number;
  lat: number;
  k: 'range' | 'desert' | 'forest' | 'plateau';
}

// Curated major physical-geography labels (general geographic knowledge; coordinates in lon/lat).
const TERRAIN_FEATURES: TerrainFeature[] = [
  { n: 'Rocky Mountains', lon: -111, lat: 44, k: 'range' },
  { n: 'Andes', lon: -69, lat: -20, k: 'range' },
  { n: 'Amazon Basin', lon: -60, lat: -4, k: 'forest' },
  { n: 'Sahara', lon: 12, lat: 23, k: 'desert' },
  { n: 'Atlas', lon: -2, lat: 32, k: 'range' },
  { n: 'Alps', lon: 10.5, lat: 46.6, k: 'range' },
  { n: 'Carpathians', lon: 23, lat: 48.6, k: 'range' },
  { n: 'Scandinavian Mts', lon: 14, lat: 65, k: 'range' },
  { n: 'Urals', lon: 60, lat: 60, k: 'range' },
  { n: 'Caucasus', lon: 44, lat: 43, k: 'range' },
  { n: 'Zagros', lon: 47, lat: 33, k: 'range' },
  { n: 'Hindu Kush', lon: 70, lat: 35.5, k: 'range' },
  { n: 'Himalayas', lon: 84, lat: 30.5, k: 'range' },
  { n: 'Tibetan Plateau', lon: 88, lat: 33.5, k: 'plateau' },
  { n: 'Tian Shan', lon: 80, lat: 42, k: 'range' },
  { n: 'Altai', lon: 89, lat: 49, k: 'range' },
  { n: 'Gobi', lon: 103, lat: 43, k: 'desert' },
  { n: 'Taklamakan', lon: 83, lat: 39, k: 'desert' },
  { n: 'Arabian Desert', lon: 47, lat: 23, k: 'desert' },
  { n: 'Kalahari', lon: 22, lat: -24, k: 'desert' },
  { n: 'Congo Basin', lon: 22, lat: 0, k: 'forest' },
  { n: 'Ethiopian Highlands', lon: 39, lat: 9, k: 'plateau' },
  { n: 'Deccan Plateau', lon: 78, lat: 18, k: 'plateau' },
  { n: 'Great Plains', lon: -100, lat: 41, k: 'plateau' },
  { n: 'Great Victoria Desert', lon: 129, lat: -29, k: 'desert' },
  { n: 'Atacama', lon: -69, lat: -24, k: 'desert' },
];

function forwardProject(world: WorldData, lon: number, lat: number): [number, number] {
  const A1 = 1.340264, A2 = -0.081106, A3 = 0.000893, A4 = 0.003796;
  const RAD = Math.PI / 180;
  const lambda = lon * RAD;
  const phi = lat * RAD;
  const theta = Math.asin((Math.sqrt(3) / 2) * Math.sin(phi));
  const t2 = theta * theta;
  const t6 = t2 * t2 * t2;
  const denom = A1 + 3 * A2 * t2 + 7 * A3 * t2 * t2 + 9 * A4 * t6;
  const px = (2 * Math.sqrt(3) * lambda * Math.cos(theta)) / (3 * denom);
  const py = theta * (A1 + A2 * t2 + A3 * t2 * t2 + A4 * t6);
  const { scale, offsetX, offsetY } = world.proj;
  return [px * scale + offsetX, MAP_HEIGHT - (py * scale + offsetY)];
}

/** Horizontal gap (design px) between a capital's star marker and the start of its name. */
const CAPITAL_STAR_OFFSET = 10;

function fadeWindow(zoom: number, minZoom: number, fadeIn: number, fadeOut: number, maxZoom: number): number {
  if (zoom < minZoom || zoom > maxZoom) return 0;
  let a = 1;
  if (fadeIn > 0) a = Math.min(a, Math.max(0, (zoom - minZoom) / fadeIn));
  if (fadeOut > 0) a = Math.min(a, Math.max(0, (maxZoom - zoom) / fadeOut));
  return a;
}

export class LabelLayer {
  private host: HTMLDivElement;
  private items: LabelItem[] = [];
  private hitButtons: HTMLButtonElement[] = [];
  private selectedSlot = -1;
  private measure: CanvasRenderingContext2D | null = null;
  private prevActive: LabelItem[] = [];
  private metricsReady = false;
  private show = true;

  constructor(opts: LabelLayerOptions) {
    this.host = opts.host;
    const { world, detail } = opts;
    const playableBySlot = new Map<number, WorldCountry>();
    for (const c of world.countries) if (c.s >= 0) playableBySlot.set(c.s, c);

    // ---- Country labels -------------------------------------------------------------------
    for (const c of world.countries) {
      const isPlayable = c.s >= 0;
      const major = c.p >= 60_000_000 || c.a >= 12_000;
      const mid = c.p >= 22_000_000 || c.a >= 4_000;
      if (!isPlayable && !major && !mid) continue;
      const fontSize = isPlayable ? (major || c.s === 2 || c.s === 0 || c.s === 1 ? 15.5 : 13.5) : major ? 12.5 : 10.5;
      const priority = isPlayable ? 800 + (major ? 60 : 0) + c.s : 430 + Math.min(180, Math.log10(Math.max(c.p, 1000)) * 28 + Math.min(140, c.a * 3));
      this.items.push({
        key: `c${c.i}`, kind: 'country', id: c.i, slot: c.s, text: (isPlayable ? opts.countryName(c) : c.n).replace(/\s+/g, ' ').toUpperCase(),
        x: c.l[0] / 10, y: c.l[1] / 10, priority,
        minZoom: 1, fadeIn: 0, fadeOut: isPlayable ? 1.4 : 0.6, maxZoom: isPlayable ? 13.5 : 5.2,
        fontSize, weight: 600, italic: false, tracking: isPlayable ? 0.14 : 0.12, uppercase: true,
        el: null, w: 0, h: 0, lastX: NaN, lastY: NaN, lastOpacity: -1, shown: false,
      });
    }

    // ---- City labels ----------------------------------------------------------------------
    const cities: City[] = detail.cities;
    for (let idx = 0; idx < cities.length; idx += 1) {
      const c = cities[idx];
      const isCap = c.cap === 1;
      const pop = c.p;
      // Population sets when a place first appears. Micro-capitals (Andorra, Monaco, Vaduz…)
      // wait for close zoom so they never crowd out real cities at continental/operational zoom.
      let minZoom: number;
      if (isCap) {
        if (pop >= 6_000_000) minZoom = 1.65;
        else if (pop >= 2_000_000) minZoom = 2.3;
        else if (pop >= 1_000_000) minZoom = 3.1;
        else if (pop >= 500_000) minZoom = 4.1;
        else if (pop >= 250_000) minZoom = 5.4;
        else if (pop >= 100_000) minZoom = 7.4;
        else minZoom = 9.6;
      } else if (pop >= 12_000_000) minZoom = 1.65;
      else if (pop >= 6_000_000) minZoom = 2.15;
      else if (pop >= 3_000_000) minZoom = 2.8;
      else if (pop >= 1_500_000) minZoom = 3.6;
      else if (pop >= 800_000) minZoom = 4.6;
      else if (pop >= 400_000) minZoom = 5.8;
      else if (pop >= 180_000) minZoom = 7.2;
      else if (pop >= 80_000) minZoom = 8.8;
      else minZoom = 10.4;
      // City and capital names never fade out at maximum zoom: the old maxZoom of 22 made them
      // fade to zero between 21.2 and 22, so fully zooming in hid every city name.
      const maxZoom = 64;
      // Rank is population-led with a modest capital bump, so big cities are never starved by a
      // wall of small capitals, and rank order stays stable while zooming (more slots fill in).
      const popScore = Math.min(280, Math.log10(Math.max(pop, 10_000)) * 42);
      const capScore = !isCap ? 0 : pop >= 250_000 ? 24 : -30;
      const fontSize = isCap
        ? (pop >= 6_000_000 ? 15 : pop >= 1_500_000 ? 14 : 13.5)
        : (pop >= 10_000_000 ? 14.5 : pop >= 3_000_000 ? 13.5 : 13);
      this.items.push({
        key: `p${idx}`, kind: isCap ? 'capital' : 'city', text: c.n.replace(/\s+/g, ' '), x: c.x / 10, y: c.y / 10,
        priority: popScore + capScore,
        minZoom, fadeIn: 0.5, fadeOut: 0, maxZoom,
        fontSize, weight: 600, italic: false, tracking: isCap ? 0.02 : 0.005, uppercase: false,
        el: null, w: 0, h: 0, lastX: NaN, lastY: NaN, lastOpacity: -1, shown: false,
      });
    }

    // ---- Sea / ocean labels ---------------------------------------------------------------
    for (let idx = 0; idx < detail.seas.length; idx += 1) {
      const s = detail.seas[idx];
      if (s.a < 400) continue;
      this.items.push({
        key: `s${idx}`, kind: 'sea', text: s.n.toUpperCase(), x: s.x / 10, y: s.y / 10,
        priority: 150 + Math.min(200, Math.log10(Math.max(s.a, 10)) * 34),
        minZoom: 1, fadeIn: 0, fadeOut: 1.2, maxZoom: 4.4,
        fontSize: s.a > 60000 ? 16 : s.a > 12000 ? 13 : 11, weight: 500, italic: true, tracking: 0.34, uppercase: true,
        el: null, w: 0, h: 0, lastX: NaN, lastY: NaN, lastOpacity: -1, shown: false,
      });
    }

    // ---- Major physical-geography labels --------------------------------------------------
    for (const f of TERRAIN_FEATURES) {
      const [x, y] = forwardProject(world, f.lon, f.lat);
      this.items.push({
        key: `t${f.n}`, kind: 'terrain', text: f.n.toUpperCase(), x, y,
        priority: 90, minZoom: 1.25, fadeIn: 0.8, fadeOut: 1.2, maxZoom: 6.4,
        fontSize: f.k === 'range' || f.k === 'plateau' ? 11 : 10.5, weight: 500, italic: true,
        tracking: 0.26, uppercase: true,
        el: null, w: 0, h: 0, lastX: NaN, lastY: NaN, lastOpacity: -1, shown: false,
      });
    }

    // ---- Accessible hit targets for the playable nations -----------------------------------
    for (let slot = 0; slot < world.playable.length; slot += 1) {
      const c = playableBySlot.get(slot);
      if (!c) continue;
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'map-hit-target';
      btn.dataset.testid = `map-region-${c.t}`;
      btn.setAttribute('aria-label', opts.hitLabel(c));
      btn.addEventListener('click', (ev) => {
        ev.stopPropagation();
        opts.onSelect(slot);
        // Mirror a canvas click on a foreign nation: select it and open its diplomacy inspector.
        if (slot !== this.selectedSlot) opts.onInspectCountry?.(c);
      });
      // Pointer events are allowed to bubble to the map stage: a click still selects the country,
      // while dragging or wheeling over the label pans / zooms the map like the canvas underneath.
      this.host.appendChild(btn);
      this.hitButtons.push(btn);
    }

    const canvas = document.createElement('canvas');
    canvas.width = 8;
    canvas.height = 8;
    this.measure = canvas.getContext('2d');
    if (typeof document !== 'undefined' && document.fonts?.ready) {
      void document.fonts.ready.then(() => {
        this.metricsReady = false;
      });
    }
  }

  private familyFor(item: LabelItem): string {
    // City and capital names use upright Barlow for legibility; countries/terrain keep the
    // condensed display face; seas are italic.
    return item.italic || item.kind === 'city' || item.kind === 'capital'
      ? "'Barlow', system-ui, sans-serif"
      : "'Barlow Condensed', 'Arial Narrow', sans-serif";
  }

  private fontFor(item: LabelItem): string {
    const style = item.italic ? 'italic ' : '';
    return `${style}${item.weight} ${item.fontSize}px ${this.familyFor(item)}`;
  }

  private measureItems(): void {
    const ctx = this.measure;
    for (const item of this.items) {
      item.w = 0;
      item.h = 0;
    }
    if (!ctx) return;
    for (const item of this.items) {
      ctx.font = this.fontFor(item);
      const base = ctx.measureText(item.text).width;
      item.w = Math.ceil(base + item.tracking * item.fontSize * item.text.length);
      item.h = Math.ceil(item.fontSize * 1.25);
    }
    this.metricsReady = true;
  }

  private ensureElement(item: LabelItem): HTMLDivElement {
    if (item.el) return item.el;
    const el = document.createElement('div');
    el.className = `map-label kind-${item.kind}`;
    el.textContent = item.text;
    el.setAttribute('aria-hidden', 'true');
    el.style.fontSize = `${item.fontSize}px`;
    el.style.fontWeight = String(item.weight);
    el.style.fontStyle = item.italic ? 'italic' : 'normal';
    el.style.letterSpacing = `${item.tracking}em`;
    el.style.textTransform = item.uppercase ? 'uppercase' : 'none';
    el.style.fontFamily = this.familyFor(item);
    el.style.display = 'none';
    el.style.opacity = '0';
    this.host.appendChild(el);
    item.el = el;
    return el;
  }

  /** Update label transforms + collision for the current camera. Returns visible label count. */
  update(view: CameraView, vp: { width: number; height: number }, selectedSlot: number, hoverId: number, showLabels: boolean): number {
    if (!this.metricsReady) this.measureItems();
    this.show = showLabels;
    this.selectedSlot = selectedSlot;

    // Hit targets for playable nations (always present, also while labels are hidden).
    const playable = this.hitButtons.length;
    void playable;

    if (!showLabels) {
      for (const item of this.prevActive) {
        item.shown = false;
        if (item.el) {
          item.el.style.display = 'none';
          item.el.style.opacity = '0';
        }
        item.lastOpacity = 0;
      }
      this.prevActive = [];
      return 0;
    }

    const zoom = view.zoom;
    const level: SemanticLevel = semanticFor(zoom);
    const cands: Array<{ item: LabelItem; x: number; y: number; alpha: number; score: number }> = [];
    for (const item of this.items) {
      if (zoom < item.minZoom || zoom > item.maxZoom) continue;
      const alpha = fadeWindow(zoom, item.minZoom, item.fadeIn, item.fadeOut, item.maxZoom);
      if (alpha <= 0.01) continue;
      const [sx, sy] = worldToScreen(view, vp, item.x, item.y);
      if (sx < -80 || sy < -40 || sx > vp.width + 80 || sy > vp.height + 40) continue;
      let score = item.priority;
      if (item.kind === 'country') {
        if ((item.slot ?? -1) === selectedSlot) score += 2000;
        // National names stay on the map at operational zoom (context for the borders you are
        // looking at) and thin out only at very close range so cities dominate there.
        if (level === 'operational') score -= 60;
        else if (level === 'close') score -= 170;
      } else if (item.kind === 'capital' || item.kind === 'city') {
        // No category jump between capitals and cities: zooming in simply opens more label slots
        // in stable importance order, so cities keep appearing instead of vanishing.
        if (level === 'close') score += 30;
      } else if (item.kind === 'sea') {
        if (level !== 'global' && level !== 'regional') score -= 120;
      } else if (item.kind === 'terrain') {
        if (level === 'operational') score += 40;
      }
      cands.push({ item, x: sx, y: sy, alpha, score });
      void hoverId;
    }
    cands.sort((a, b) => b.score - a.score);

    const occupied: Array<[number, number, number, number]> = [];
    const active: LabelItem[] = [];
    const maxLabels = level === 'close' ? 104 : level === 'operational' ? 84 : level === 'regional' ? 60 : 46;
    for (const cand of cands) {
      if (active.length >= maxLabels) break;
      const { item, x, y, alpha } = cand;
      const padX = item.kind === 'country' ? 10 : item.kind === 'sea' ? 8 : item.kind === 'city' || item.kind === 'capital' ? 6 : 4;
      const padY = item.kind === 'country' ? 4 : item.kind === 'sea' ? 6 : item.kind === 'city' || item.kind === 'capital' ? 3 : 2;
      // Capitals are marked with a star at the city point; their name sits to the right of it.
      const rx = (item.kind === 'capital' ? x + CAPITAL_STAR_OFFSET - padX : x - item.w / 2 - padX);
      const ry = y - item.h / 2 - padY;
      const rw = item.w + padX * 2;
      const rh = item.h + padY * 2;
      let hit = false;
      for (let i = 0; i < occupied.length; i += 1) {
        const o = occupied[i];
        if (rx < o[0] + o[2] && rx + rw > o[0] && ry < o[1] + o[3] && ry + rh > o[1]) {
          hit = true;
          break;
        }
      }
      if (hit) continue;
      occupied.push([rx, ry, rw, rh]);
      const el = this.ensureElement(item);
      // Sub-pixel snapping keeps text crisp while panning.
      const px = Math.round(x * 2) / 2;
      const py = Math.round(y * 2) / 2;
      if (px !== item.lastX || py !== item.lastY) {
        el.style.transform = item.kind === 'capital'
          ? `translate3d(${(px + CAPITAL_STAR_OFFSET).toFixed(1)}px, ${py.toFixed(1)}px, 0) translate(0, -50%)`
          : `translate3d(${px.toFixed(1)}px, ${py.toFixed(1)}px, 0) translate(-50%, -50%)`;
        item.lastX = px;
        item.lastY = py;
      }
      let visibleAlpha = alpha;
      if (item.kind === 'country') {
        visibleAlpha *= (item.slot ?? -1) === selectedSlot ? 1.0 : (item.slot ?? -1) >= 0 ? 0.92 : 0.72;
        if ((item.slot ?? -1) === selectedSlot) el.classList.add('selected');
        else el.classList.remove('selected');
        if (item.id === hoverId) el.classList.add('hover');
        else el.classList.remove('hover');
      } else if (item.kind === 'city' || item.kind === 'capital') {
        const base = item.kind === 'capital' ? 0.94 : 0.9;
        visibleAlpha *= base * (level === 'global' || level === 'regional' ? 0.9 : 1);
      } else if (item.kind === 'sea') {
        visibleAlpha *= 0.62;
      } else {
        visibleAlpha *= 0.42;
      }
      if (Math.abs(visibleAlpha - item.lastOpacity) > 0.01) {
        el.style.opacity = visibleAlpha.toFixed(3);
        item.lastOpacity = visibleAlpha;
      }
      if (!item.shown) {
        el.style.display = 'block';
        item.shown = true;
      }
      active.push(item);
    }

    // Hide elements that dropped out this frame.
    for (const item of this.prevActive) {
      if (!active.includes(item)) {
        item.shown = false;
        if (item.el) {
          item.el.style.display = 'none';
          item.el.style.opacity = '0';
        }
        item.lastOpacity = 0;
      }
    }
    this.prevActive = active;
    return active.length;
  }

  /** Position the hit-target buttons for the current camera. */
  updateHitTargets(view: CameraView, vp: { width: number; height: number }, world: WorldData): void {
    // Buttons are created in playable-slot order; position them in that same order or every
    // nation's hit target lands on a different country's centroid.
    const bySlot = new Map<number, WorldCountry>();
    for (const c of world.countries) if (c.s >= 0) bySlot.set(c.s, c);
    for (let slot = 0; slot < world.playable.length; slot += 1) {
      const c = bySlot.get(slot);
      const btn = this.hitButtons[slot];
      if (!c || !btn) continue;
      const [sx, sy] = worldToScreen(view, vp, c.l[0] / 10, c.l[1] / 10);
      const off = sx < -40 || sy < -40 || sx > vp.width + 40 || sy > vp.height + 40;
      btn.style.transform = `translate3d(${sx.toFixed(1)}px, ${sy.toFixed(1)}px, 0) translate(-50%, -50%)`;
      btn.style.visibility = off || !this.show ? 'hidden' : 'visible';
    }
  }

  setVisible(visible: boolean): void {
    this.show = visible;
    this.host.classList.toggle('labels-hidden', !visible);
  }

  destroy(): void {
    for (const item of this.items) item.el?.remove();
    for (const btn of this.hitButtons) btn.remove();
    this.items = [];
    this.hitButtons = [];
  }
}

export { forwardProject };
export const LABEL_MAP_SIZE = { w: MAP_WIDTH, h: MAP_HEIGHT };
