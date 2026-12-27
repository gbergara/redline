// Operational overlay layer: front line, supply routes, military miniature sprites (Blender
// atlas), NATO-style counters and restrained battlefield effects. Everything is drawn in
// screen space from world coordinates so counters and miniatures stay crisp at every zoom, while
// the semantic zoom system crossfades global markers -> counters -> miniatures.

import { Container, Graphics, Rectangle, Sprite, Texture } from 'pixi.js';
import type { Projection } from '../sim/types';
import { forwardProject } from './labels';
import { worldToScreen } from './camera';
import type { CameraView, City, DetailData, WorldCountry, WorldData } from './types';
import type { UnitAtlas } from './assets';

export interface UnitUpdateOptions {
  projection: Projection;
  selected: number;
  zoom: number;
  time: number;
  reducedMotion: boolean;
  atmosphere: string;
  markerAlpha: number;
  tick: number;
  quality: number;
}

const SIDE_COLORS = [0xd9a24c, 0x4fb3a6] as const; // side A amber, side B teal

type Vec2 = [number, number];

function norm(v: Vec2): Vec2 {
  const l = Math.hypot(v[0], v[1]) || 1;
  return [v[0] / l, v[1] / l];
}

function smoothstep(a: number, b: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
}

function makeGlowTexture(size: number, inner: string, outer: string): Texture {
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext('2d');
  if (ctx) {
    const g = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
    g.addColorStop(0, inner);
    g.addColorStop(0.45, outer);
    g.addColorStop(1, 'rgba(0,0,0,0)');
    ctx.fillStyle = g;
    ctx.fillRect(0, 0, size, size);
  }
  return Texture.from(canvas);
}

interface UnitSprite {
  id: string;
  type: string;
  side: number;
  dirs: number;
  frames: Texture[];
  sprite: Sprite;
  shadow: Graphics | null;
  anchor: Vec2; // world design coords base position
  bx: number; // local lateral offset in design px along tangent
  by: number; // local normal offset
  phase: number;
  headingBase: number; // radians, 0 = up
  wave: number;
  kind: 'ground' | 'air' | 'naval';
  orbit: number;
  orbitSpeed: number;
  strength: number;
}

interface Particle {
  sprite: Sprite;
  life: number;
  maxLife: number;
  vx: number;
  vy: number;
  scale0: number;
  scale1: number;
  active: boolean;
}

interface FrontAnchor {
  a: number;
  b: number;
  anchor: Vec2;
  tangent: Vec2;
  normal: Vec2;
  labelA: Vec2;
  labelB: Vec2;
}

function ringPoints(c: WorldCountry): Vec2[] {
  // Subsample dense rings so nearest-point pairing stays cheap.
  const out: Vec2[] = [];
  for (const ring of c.poly) {
    const n = ring.length / 2;
    const step = Math.max(1, Math.floor(n / 260));
    for (let i = 0; i < n; i += step) out.push([ring[i * 2] / 10, ring[i * 2 + 1] / 10]);
  }
  return out;
}

function computeFrontAnchor(world: WorldData, slotA: number, slotB: number): FrontAnchor | null {
  const a = world.countries.find((c) => c.s === slotA);
  const b = world.countries.find((c) => c.s === slotB);
  if (!a || !b) return null;
  const la: Vec2 = [a.l[0] / 10, a.l[1] / 10];
  const lb: Vec2 = [b.l[0] / 10, b.l[1] / 10];
  const pa = ringPoints(a);
  const pb = ringPoints(b);
  let bestD = Infinity;
  let bestA: Vec2 = la;
  let bestB: Vec2 = lb;
  // Coarse filter: only pairs near the bbox of the borders.
  for (const p of pa) {
    if (p[0] < b.b[0] / 10 - 3 || p[0] > b.b[2] / 10 + 3 || p[1] < b.b[1] / 10 - 3 || p[1] > b.b[3] / 10 + 3) continue;
    for (const q of pb) {
      const dx = p[0] - q[0], dy = p[1] - q[1];
      const d = dx * dx + dy * dy;
      if (d < bestD) { bestD = d; bestA = p; bestB = q; }
    }
  }
  let anchor: Vec2;
  let tangent: Vec2;
  if (Math.sqrt(bestD) < 8) {
    anchor = [(bestA[0] + bestB[0]) / 2, (bestA[1] + bestB[1]) / 2];
    tangent = norm([-(lb[1] - la[1]), lb[0] - la[0]]);
  } else {
    // No shared border in this scenario: centre the operational graphic between the capitals.
    anchor = [(la[0] * 0.42 + lb[0] * 0.58), (la[1] * 0.42 + lb[1] * 0.58)];
    tangent = norm([-(lb[1] - la[1]), lb[0] - la[0]]);
  }
  let normal = norm([-tangent[1], tangent[0]]);
  // Normal points toward side A.
  if ((la[0] - anchor[0]) * normal[0] + (la[1] - anchor[1]) * normal[1] < 0) {
    normal = [-normal[0], -normal[1]];
  }
  return { a: slotA, b: slotB, anchor, tangent, normal, labelA: la, labelB: lb };
}

export interface UnitLayerInit {
  world: WorldData;
  detail: DetailData;
  atlas: UnitAtlas | null;
}

export class UnitLayer {
  container: Container;
  private world: WorldData;
  private atlas: UnitAtlas | null;
  private atlasFrames = new Map<string, Texture[]>();
  private graphics: Graphics;
  private shadowG: Graphics;
  private frontGraphics: Graphics;
  private markerGraphics: Graphics;
  private supplyGraphics: Graphics;
  private unitContainer: Container;
  private effectContainer: Container;
  private units: UnitSprite[] = [];
  private particles: Particle[] = [];
  private flashTex: Texture;
  private smokeTex: Texture;
  private view: CameraView | null = null;
  private vp: { width: number; height: number } = { width: 1, height: 1 };
  private opts: UnitUpdateOptions | null = null;
  private anchors: FrontAnchor[] = [];
  private builtFor = '';
  private effectClock = 0;
  private lastEmit = 0;

  constructor(init: UnitLayerInit) {
    this.world = init.world;
    this.atlas = init.atlas;
    this.container = new Container();
    this.container.eventMode = 'none';
    this.supplyGraphics = new Graphics();
    this.frontGraphics = new Graphics();
    this.markerGraphics = new Graphics();
    this.graphics = new Graphics();
    this.shadowG = new Graphics();
    this.unitContainer = new Container();
    this.effectContainer = new Container();
    this.container.addChild(this.supplyGraphics, this.frontGraphics, this.markerGraphics, this.shadowG, this.graphics, this.unitContainer, this.effectContainer);
    this.flashTex = makeGlowTexture(64, 'rgba(255,240,190,1)', 'rgba(255,150,60,0.55)');
    this.smokeTex = makeGlowTexture(64, 'rgba(190,185,175,0.85)', 'rgba(120,120,120,0.35)');
    this.buildAtlasFrames();
    this.buildParticles();
  }

  private buildAtlasFrames(): void {
    if (!this.atlas) return;
    const { meta, texture } = this.atlas;
    for (const [type, def] of Object.entries(meta.types)) {
      const frames: Texture[] = [];
      for (let d = 0; d < def.dirs; d += 1) {
        const idx = def.offset + d;
        const col = idx % meta.cols;
        const row = Math.floor(idx / meta.cols);
        frames.push(new Texture({
          source: texture.source,
          frame: new Rectangle(col * meta.cell, row * meta.cell, meta.cell, meta.cell),
        }));
      }
      this.atlasFrames.set(type, frames);
    }
  }

  private buildParticles(): void {
    for (let i = 0; i < 40; i += 1) {
      const sprite = new Sprite(this.smokeTex);
      sprite.anchor.set(0.5);
      sprite.visible = false;
      sprite.blendMode = 'normal';
      this.effectContainer.addChild(sprite);
      this.particles.push({ sprite, life: 0, maxLife: 1, vx: 0, vy: 0, scale0: 0.2, scale1: 0.6, active: false });
    }
  }

  private rebuild(projection: Projection): void {
    const key = projection.fronts.map((f) => `${f.slot}:${f.a}:${f.b}`).join(',');
    if (key === this.builtFor) return;
    this.builtFor = key;
    for (const u of this.units) {
      u.sprite.destroy();
      if (u.shadow) u.shadow.destroy();
    }
    this.units = [];
    this.anchors = [];
    for (const front of projection.fronts) {
      const anchor = computeFrontAnchor(this.world, front.a, front.b);
      if (!anchor) continue;
      this.anchors.push(anchor);
      const strengthA = Math.max(0.15, Math.min(1, front.strengthA / 10000));
      const strengthB = Math.max(0.15, Math.min(1, front.strengthB / 10000));
      const sideA = this.layoutSide(anchor, 0, strengthA, front.reservesA > 0);
      const sideB = this.layoutSide(anchor, 1, strengthB, front.reservesB > 0);
      this.addUnit('mbt', 0, anchor, sideA[0], -anchor.normal[0], -anchor.normal[1], 0.9, 'ground');
      this.addUnit('ifv', 0, anchor, sideA[1], -anchor.normal[0], -anchor.normal[1], 0.5, 'ground');
      this.addUnit('spg', 0, anchor, sideA[2], -anchor.normal[0], -anchor.normal[1], 0.25, 'ground');
      this.addUnit('sam', 0, anchor, sideA[3], -anchor.normal[0], -anchor.normal[1], 0.35, 'ground');
      this.addUnit('mbt', 1, anchor, sideB[0], anchor.normal[0], anchor.normal[1], 0.9, 'ground');
      this.addUnit('ifv', 1, anchor, sideB[1], anchor.normal[0], anchor.normal[1], 0.5, 'ground');
      this.addUnit('mlrs', 1, anchor, sideB[2], anchor.normal[0], anchor.normal[1], 0.25, 'ground');
      this.addUnit('truck', 1, anchor, sideB[3], anchor.normal[0], anchor.normal[1], 0.2, 'ground');
      // Air patrol orbiting the theatre (visual only, tied to the active front).
      this.addAirUnit('fighter', 0, anchor, 26, 14, 0.55, 0.24);
      this.addAirUnit('fighter', 1, anchor, 30, 17, -0.42, 0.19);
      this.addAirUnit('heli', 0, anchor, 15, 9, 0.8, 0.42);
    }
    // Baltic naval picket near the theatre (only when the RUS–POL front is active).
    const hasRusPol = projection.fronts.some((f) => (f.a === 2 && f.b === 10) || (f.a === 10 && f.b === 2));
    if (hasRusPol) {
      const [bx, by] = forwardProject(this.world, 19.2, 57.4);
      this.addNavalUnit('frigate', [bx, by], 0.16, 1.15, 0.55);
    }
  }

  private layoutSide(anchor: FrontAnchor, side: number, strength: number, hasReserve: boolean): Vec2[] {
    const sign = side === 0 ? 1 : -1;
    const lateral = [-16.5, -5.5, 5.5, 16.5];
    const depth = [8.5, 14.5, 17.5, 10.5];
    const out: Vec2[] = [];
    const spread = 0.74 + 0.42 * strength;
    for (let i = 0; i < 4; i += 1) {
      const keep = strength >= 0.55 || i < 2 || (i === 3 && hasReserve);
      const l = lateral[i] * spread * (keep ? 1 : 0.35);
      const d = depth[i] * (0.70 + 0.50 * strength) * sign;
      out.push([
        anchor.anchor[0] + anchor.tangent[0] * l + anchor.normal[0] * d,
        anchor.anchor[1] + anchor.tangent[1] * l + anchor.normal[1] * d,
      ]);
    }
    return out;
  }

  private addUnit(type: string, side: number, anchor: FrontAnchor, pos: Vec2, _dirX: number, _dirY: number, jitter: number, kind: 'ground' | 'air' | 'naval'): void {
    const frames = this.atlasFrames.get(type) ?? [];
    const dirs = frames.length || 1;
    const sprite = new Sprite(frames[0] ?? Texture.EMPTY);
    sprite.anchor.set(0.5);
    sprite.visible = false;
    this.unitContainer.addChild(sprite);
    const rel: Vec2 = [pos[0] - anchor.anchor[0], pos[1] - anchor.anchor[1]];
    const bx = rel[0] * anchor.tangent[0] + rel[1] * anchor.tangent[1];
    const by = rel[0] * anchor.normal[0] + rel[1] * anchor.normal[1];
    // Base heading: facing the enemy side (side A along -normal, side B along +normal).
    const base = Math.atan2(side === 0 ? -anchor.normal[0] : anchor.normal[0], -(side === 0 ? -anchor.normal[1] : anchor.normal[1]));
    this.units.push({
      id: `${type}:${side}:${this.units.length}`, type, side, dirs, frames, sprite, shadow: null,
      anchor: anchor.anchor, bx, by, phase: Math.round(jitter * 100), headingBase: base,
      wave: 0.8 + jitter * 1.4, kind, orbit: 0, orbitSpeed: 0, strength: 1,
    });
    void dirs;
  }

  private addAirUnit(type: string, side: number, anchor: FrontAnchor, orbit: number, orbitH: number, phase: number, speed: number): void {
    const frames = this.atlasFrames.get(type) ?? [];
    const dirs = frames.length || 1;
    const sprite = new Sprite(frames[0] ?? Texture.EMPTY);
    sprite.anchor.set(0.5);
    sprite.visible = false;
    this.unitContainer.addChild(sprite);
    this.units.push({
      id: `${type}:${side}:${this.units.length}`, type, side, dirs, frames, sprite, shadow: null,
      anchor: anchor.anchor, bx: orbit, by: orbitH * (side === 0 ? 1 : -1), phase: Math.round(phase * 100), headingBase: 0,
      wave: speed, kind: 'air', orbit: phase * Math.PI, orbitSpeed: speed, strength: 1,
    });
  }

  private addNavalUnit(type: string, pos: Vec2, phase: number, speed: number, heading: number): void {
    const frames = this.atlasFrames.get(type) ?? [];
    const dirs = frames.length || 1;
    const sprite = new Sprite(frames[0] ?? Texture.EMPTY);
    sprite.anchor.set(0.5);
    sprite.visible = false;
    this.unitContainer.addChild(sprite);
    this.units.push({
      id: `${type}:naval:${this.units.length}`, type, side: 0, dirs, frames, sprite, shadow: null,
      anchor: pos, bx: 12, by: 6, phase: Math.round(phase * 100), headingBase: heading,
      wave: 0.35, kind: 'naval', orbit: phase * Math.PI * 2, orbitSpeed: speed * 0.35, strength: 1,
    });
  }

  /** Camera changed: reposition overlays + counters and redraw static operational graphics. */
  update(view: CameraView, vp: { width: number; height: number }, opts: UnitUpdateOptions): number {
    this.view = view;
    this.vp = vp;
    this.opts = opts;
    this.rebuild(opts.projection);
    this.drawOverlay();
    return this.animate(0, opts.time, opts.projection, opts.selected);
  }

  private drawOverlay(): void {
    const view = this.view;
    const opts = this.opts;
    if (!view || !opts) return;
    const vp = this.vp;
    const zoom = view.zoom;
    const selected = opts.selected;
    const fg = this.frontGraphics;
    const sg = this.supplyGraphics;
    const mg = this.markerGraphics;
    const cg = this.graphics;
    fg.clear(); sg.clear(); mg.clear(); cg.clear();

    const lineVis = smoothstep(1.15, 2.2, zoom);
    const supplyVis = smoothstep(2.0, 3.2, zoom);
    const counterVis = smoothstep(1.35, 2.1, zoom) * (1 - smoothstep(5.5, 7.2, zoom));
    const markerVis = 1 - smoothstep(1.4, 2.2, zoom);
    const front = opts.projection.fronts[0];

    for (let fi = 0; fi < this.anchors.length; fi += 1) {
      const a = this.anchors[fi];
      const f = opts.projection.fronts[fi] ?? front;
      if (!f) continue;
      const [sx, sy] = worldToScreen(view, vp, a.anchor[0], a.anchor[1]);
      const scale = view.scale;
      const halfLen = (zoom >= 5 ? 13.5 : 11.0) * scale;
      const tx = a.tangent[0], ty = a.tangent[1];
      const nx = a.normal[0], ny = a.normal[1];
      const broken = f.status !== 0;

      if (lineVis > 0.01) {
        // Curved frontline with ink underlay then colour stroke.
        const curve = (off: number): [number, number][] => {
          const pts: [number, number][] = [];
          const N = 16;
          for (let i = 0; i <= N; i += 1) {
            const u = i / N - 0.5;
            const bow = (1 - 4 * u * u) * off;
            pts.push([
              sx + tx * (u * halfLen * 2) + nx * bow,
              sy + ty * (u * halfLen * 2) + ny * bow,
            ]);
          }
          return pts;
        };
        const drawPath = (g: Graphics, pts: [number, number][]) => {
          g.moveTo(pts[0][0], pts[0][1]);
          for (let i = 1; i < pts.length; i += 1) g.lineTo(pts[i][0], pts[i][1]);
        };
        const pts = curve(2.0 * Math.min(2.4, zoom * 0.38));
        // underlay
        drawPath(fg, pts);
        fg.stroke({ width: Math.max(4, 5.2 * Math.min(1.3, zoom / 3)), color: 0x050a0e, alpha: 0.55 * lineVis, cap: 'round', join: 'round' });
        // colour stroke
        const lineCol = broken ? 0xf0c26b : (selected === f.a || selected === f.b ? 0xf7dfae : 0xe0666e);
        if (broken) {
          for (let i = 0; i < pts.length - 1; i += 2) {
            fg.moveTo(pts[i][0], pts[i][1]);
            fg.lineTo(pts[i + 1][0], pts[i + 1][1]);
          }
        } else {
          drawPath(fg, pts);
        }
        fg.stroke({ width: Math.max(1.6, 2.3 * Math.min(1.25, zoom / 4)), color: lineCol, alpha: 0.92 * lineVis, cap: 'round', join: 'round' });

        // Defensive ticks along the defender side (side B for an A->B push, otherwise both).
        const tickSide = 1;
        for (let i = 2; i < pts.length - 2; i += 2) {
          const px = pts[i][0], py = pts[i][1];
          const sideSign = tickSide === 1 ? -1 : 1;
          const len = (3.2 + zoom * 0.35) * (broken ? 0.5 : 1);
          fg.moveTo(px, py);
          fg.lineTo(px + nx * len * sideSign + tx * len * 0.38, py + ny * len * sideSign + ty * len * 0.38);
        }
        fg.stroke({ width: 1.3, color: lineCol, alpha: 0.7 * lineVis, cap: 'round' });

        // Operational arrow when the posture is an attack (posture index 1 = push, 2 = encircle).
        if (f.posture === 1 || f.posture === 2) {
          const dirSign = f.posture === 1 ? -1 : 1;
          const arrowLen = (16 + zoom * 2.2);
          const ox = sx + nx * dirSign * arrowLen * 0.15;
          const oy = sy + ny * dirSign * arrowLen * 0.15;
          const ax = ox + nx * dirSign * arrowLen;
          const ay = oy + ny * dirSign * arrowLen;
          fg.moveTo(ox, oy); fg.lineTo(ax, ay);
          fg.stroke({ width: 2.2, color: 0xf0c26b, alpha: 0.82 * lineVis, cap: 'round' });
          const hx = ax, hy = ay;
          const pxp = -ny, pyp = nx;
          fg.moveTo(hx - nx * dirSign * 7 + pxp * 4, hy - ny * dirSign * 7 + pyp * 4);
          fg.lineTo(hx, hy);
          fg.lineTo(hx - nx * dirSign * 7 - pxp * 4, hy - ny * dirSign * 7 - pyp * 4);
          fg.stroke({ width: 2.2, color: 0xf0c26b, alpha: 0.82 * lineVis, cap: 'round', join: 'round' });
        }
      }

      // Supply routes from each side's label/capital region to the front.
      if (supplyVis > 0.01) {
        for (const side of [0, 1]) {
          const fromWorld: Vec2 = side === 0 ? a.labelA : a.labelB;
          const [fx, fy] = worldToScreen(view, vp, fromWorld[0], fromWorld[1]);
          const off = (side === 0 ? 1 : -1) * (14 + zoom * 1.4);
          const cx = (fx + sx) / 2 + nx * off;
          const cy = (fy + sy) / 2 + ny * off;
          const pts: [number, number][] = [];
          for (let i = 0; i <= 24; i += 1) {
            const t = i / 24;
            const mx = (1 - t) * (1 - t) * fx + 2 * (1 - t) * t * cx + t * t * sx;
            const my = (1 - t) * (1 - t) * fy + 2 * (1 - t) * t * cy + t * t * sy;
            pts.push([mx, my]);
          }
          const col = SIDE_COLORS[side];
          sg.moveTo(pts[0][0], pts[0][1]);
          for (let i = 1; i < pts.length; i += 1) sg.lineTo(pts[i][0], pts[i][1]);
          sg.stroke({ width: 1.3, color: col, alpha: 0.30 * supplyVis, cap: 'round' });
          // moving supply pulses
          const speed = side === 0 ? 0.22 : 0.17;
          for (let k = 0; k < 3; k += 1) {
            const t = fract(opts.time * speed + k / 3 + (side === 0 ? 0 : 0.17));
            const idx = Math.min(pts.length - 1, Math.floor(t * pts.length));
            const p = pts[idx];
            sg.circle(p[0], p[1], 2.2);
            sg.fill({ color: col, alpha: 0.85 * supplyVis });
            sg.circle(p[0], p[1], 4.6);
            sg.stroke({ width: 1, color: col, alpha: 0.35 * supplyVis });
          }
        }
      }

      // Global marker: diamond with split strength bar.
      if (markerVis > 0.01) {
        const r = 6.5;
        mg.moveTo(sx, sy - r); mg.lineTo(sx + r, sy); mg.lineTo(sx, sy + r); mg.lineTo(sx - r, sy); mg.closePath();
        mg.fill({ color: 0x0a1016, alpha: 0.9 * markerVis });
        mg.stroke({ width: 1.6, color: 0xf0c26b, alpha: 0.95 * markerVis });
        mg.moveTo(sx - 3, sy); mg.lineTo(sx + 3, sy);
        mg.moveTo(sx, sy - 3); mg.lineTo(sx, sy + 3);
        mg.stroke({ width: 1.1, color: 0xf0c26b, alpha: 0.9 * markerVis });
        // strength bar
        const w = 26;
        const sa = Math.max(0.05, Math.min(1, f.strengthA / 10000));
        const sb = Math.max(0.05, Math.min(1, f.strengthB / 10000));
        mg.rect(sx - w / 2, sy + r + 5, w, 2.2);
        mg.fill({ color: 0x070c11, alpha: 0.8 * markerVis });
        mg.rect(sx - w / 2, sy + r + 5, w * sa, 2.2);
        mg.fill({ color: SIDE_COLORS[0], alpha: 0.95 * markerVis });
        mg.rect(sx - w / 2, sy + r + 8, w * sb, 2.2);
        mg.fill({ color: SIDE_COLORS[1], alpha: 0.95 * markerVis });
      }

      // NATO-style counters: clean screen-space formation behind each side of the front.
      if (counterVis > 0.01) {
        const formations: Array<{ side: number; types: string[] }> = [
          { side: 0, types: ['mbt', 'ifv', 'spg', 'sam'] },
          { side: 1, types: ['mbt', 'ifv', 'mlrs', 'truck'] },
        ];
        const latPx = [-33, -11, 11, 33];
        const w = 21, h = 14;
        for (const fm of formations) {
          const sign = fm.side === 0 ? 1 : -1;
          const depthPx = 20 + Math.min(10, zoom * 1.2);
          const col = SIDE_COLORS[fm.side];
          for (let i = 0; i < fm.types.length; i += 1) {
            const ux = Math.round(sx + tx * latPx[i] + nx * depthPx * sign);
            const uy = Math.round(sy + ty * latPx[i] + ny * depthPx * sign);
            cg.rect(ux - w / 2, uy - h / 2, w, h);
            cg.fill({ color: 0x0a1117, alpha: 0.88 * counterVis });
            cg.rect(ux - w / 2, uy - h / 2, w, h);
            cg.stroke({ width: 1.15, color: col, alpha: 0.92 * counterVis });
            // top colour bar (formation side)
            cg.rect(ux - w / 2 + 1, uy - h / 2 + 1, w - 2, 1.4);
            cg.fill({ color: col, alpha: 0.65 * counterVis });
            const cx = ux, cy = uy + 1;
            const type = fm.types[i];
            if (type === 'mbt') {
              cg.ellipse(cx, cy, 6.5, 3.6); cg.stroke({ width: 1.05, color: col, alpha: 0.95 * counterVis });
            } else if (type === 'ifv') {
              cg.ellipse(cx, cy, 6.5, 3.6); cg.stroke({ width: 1.05, color: col, alpha: 0.95 * counterVis });
              cg.moveTo(cx - 5.5, cy - 3.2); cg.lineTo(cx + 5.5, cy + 3.2); cg.moveTo(cx - 5.5, cy + 3.2); cg.lineTo(cx + 5.5, cy - 3.2);
              cg.stroke({ width: 0.85, color: col, alpha: 0.82 * counterVis });
            } else if (type === 'spg' || type === 'mlrs') {
              cg.circle(cx, cy, 2.0); cg.fill({ color: col, alpha: 0.95 * counterVis });
              if (type === 'mlrs') { cg.circle(cx - 4.2, cy, 1.15); cg.circle(cx + 4.2, cy, 1.15); cg.fill({ color: col, alpha: 0.9 * counterVis }); }
            } else if (type === 'sam') {
              cg.moveTo(cx - 4.8, cy + 3.8); cg.lineTo(cx, cy - 3.8); cg.lineTo(cx + 4.8, cy + 3.8); cg.stroke({ width: 1.05, color: col, alpha: 0.95 * counterVis });
              cg.moveTo(cx - 3.8, cy + 3.8); cg.lineTo(cx + 3.8, cy + 3.8); cg.stroke({ width: 0.95, color: col, alpha: 0.9 * counterVis });
            } else if (type === 'truck') {
              cg.rect(cx - 4.8, cy - 2.8, 9.6, 5.6); cg.stroke({ width: 1.0, color: col, alpha: 0.9 * counterVis });
              cg.moveTo(cx - 4.6, cy - 2.6); cg.lineTo(cx + 4.6, cy + 2.6); cg.stroke({ width: 0.75, color: col, alpha: 0.68 * counterVis });
            }
          }
        }
      }
    }
  }

  /** Per-frame animation: miniature positions, directional frames, bobbing, effects. */
  animate(dt: number, time: number, projection: Projection, selected: number): number {
    const view = this.view;
    const opts = this.opts;
    if (!view || !opts) return 0;
    const vp = this.vp;
    const zoom = view.zoom;
    const spriteVis = smoothstep(3.7, 5.3, zoom);
    const close = smoothstep(6.5, 9.5, zoom);
    this.container.visible = true;
    void projection;
    void selected;

    let shown = 0;
    const sh = this.shadowG;
    sh.clear();
    for (const u of this.units) {
      const has = u.frames.length > 0;
      const isGround = u.kind === 'ground';
      const alpha = isGround ? spriteVis : spriteVis * (u.kind === 'air' ? 0.9 : 0.95);
      if (!has || alpha <= 0.01 || zoom < 1.3) {
        u.sprite.visible = false;
        continue;
      }
      // Deterministic drift / orbit in design px.
      let wx: number, wy: number, heading: number;
      const a = this.anchors.find((an) => an.a === opts.projection.fronts[0]?.a && an.b === opts.projection.fronts[0]?.b) ?? this.anchors[0];
      if (!a) continue;
      if (u.kind === 'ground') {
        const sway = Math.sin(time * u.wave * 0.35 + u.phase) * 0.55;
        const advance = Math.sin(time * u.wave * 0.21 + u.phase * 0.7) * 0.45;
        wx = u.anchor[0] + a.tangent[0] * (u.bx + sway) + a.normal[0] * (u.by + advance);
        wy = u.anchor[1] + a.tangent[1] * (u.bx + sway) + a.normal[1] * (u.by + advance);
        heading = u.headingBase + Math.sin(time * u.wave * 0.21 + u.phase) * 0.16;
      } else if (u.kind === 'air') {
        const ang = u.orbit + time * u.orbitSpeed;
        const rx = u.bx, ry = u.by;
        // elliptical orbit around the front anchor, flattened in perspective
        wx = u.anchor[0] + Math.cos(ang) * rx + Math.sin(ang) * a.tangent[0] * 4;
        wy = u.anchor[1] + Math.sin(ang) * ry + Math.cos(ang) * a.tangent[1] * 4;
        // Heading along velocity (screen-space derivative approximated analytically)
        const vx = -Math.sin(ang) * rx * (u.orbitSpeed > 0 ? 1 : -1);
        const vy = Math.cos(ang) * ry * (u.orbitSpeed > 0 ? 1 : -1);
        heading = Math.atan2(vx, -vy);
      } else {
        const ang = u.orbit + time * u.orbitSpeed;
        wx = u.anchor[0] + Math.cos(ang) * u.bx;
        wy = u.anchor[1] + Math.sin(ang) * u.by;
        const vx = -Math.sin(ang) * u.bx;
        const vy = Math.cos(ang) * u.by;
        heading = Math.atan2(vx, -vy) + u.headingBase * 0.2;
      }
      const [sx, sy] = worldToScreen(view, vp, wx, wy);
      // Offscreen cull with generous margin for sprite size.
      const cellPx = isGround ? (38 + close * 28) : u.kind === 'air' ? (34 + close * 22) : (44 + close * 32);
      if (sx < -cellPx || sy < -cellPx || sx > vp.width + cellPx || sy > vp.height + cellPx) {
        u.sprite.visible = false;
        continue;
      }
      // Pick the directional frame closest to the heading.
      let deg = ((heading * 180) / Math.PI) % 360;
      if (deg < 0) deg += 360;
      const dirIdx = Math.round((deg / 360) * u.dirs) % u.dirs;
      const frame = u.frames[dirIdx];
      if (frame && u.sprite.texture !== frame) u.sprite.texture = frame;
      const bob = u.kind === 'air' ? Math.sin(time * 1.4 + u.phase) * 1.6 : 0;
      u.sprite.position.set(Math.round(sx * 2) / 2, Math.round((sy + bob) * 2) / 2);
      const scale = (cellPx * (u.kind === 'ground' ? 1.0 : 1.12)) / (this.atlas?.meta.cell ?? 160);
      u.sprite.scale.set(scale);
      u.sprite.alpha = alpha * (u.kind === 'naval' ? 0.95 : 1);
      u.sprite.visible = true;
      // Grounding: soft contact shadow + faction ring for surface units; altitude shadow for air.
      const isAir = u.kind === 'air';
      const shR = cellPx * (isAir ? 0.20 : 0.27);
      const shY = sy + cellPx * (isAir ? 0.34 : 0.155);
      sh.ellipse(sx + cellPx * 0.035, shY, shR * (isAir ? 0.8 : 1.14), shR * 0.42);
      sh.fill({ color: 0x020507, alpha: (isAir ? 0.28 : 0.40) * alpha });
      if (!isAir) {
        sh.ellipse(sx, sy + cellPx * 0.10, shR * 0.92, shR * 0.34);
        sh.stroke({ width: 1.2, color: SIDE_COLORS[u.side], alpha: 0.42 * alpha });
      }
      shown += 1;
    }

    // ---------------------------------------------------------------------------------------
    // Effects: restrained artillery flashes + smoke along the front (close zoom only).
    // ---------------------------------------------------------------------------------------
    this.effectClock += dt;
    const fxEnabled = !opts.reducedMotion && zoom >= 4.4 && opts.quality >= 0.5 && this.units.length > 0;
    if (fxEnabled) {
      const every = opts.quality >= 2 ? 0.62 : 0.95;
      if (time - this.lastEmit > every) {
        this.lastEmit = time;
        this.emitMuzzle(time);
      }
    }
    for (const p of this.particles) {
      if (!p.active) continue;
      p.life += dt;
      const k = p.life / p.maxLife;
      if (k >= 1) {
        p.active = false;
        p.sprite.visible = false;
        continue;
      }
      p.sprite.x += p.vx * dt;
      p.sprite.y += p.vy * dt;
      p.sprite.alpha = (1 - k) * (1 - k) * 0.8;
      const s = p.scale0 + (p.scale1 - p.scale0) * k;
      p.sprite.scale.set(s);
    }
    return shown;
  }

  private emitMuzzle(time: number): void {
    const view = this.view;
    const opts = this.opts;
    if (!view || !opts) return;
    const a = this.anchors[0];
    if (!a) return;
    const ground = this.units.filter((u) => u.kind === 'ground' && u.frames.length);
    if (!ground.length) return;
    const idx = Math.abs(Math.floor(time * 13.7)) % ground.length;
    const u = ground[idx];
    const wx = u.anchor[0] + a.tangent[0] * u.bx + a.normal[0] * u.by;
    const wy = u.anchor[1] + a.tangent[1] * u.bx + a.normal[1] * u.by;
    const [sx, sy] = worldToScreen(view, this.vp, wx, wy);
    const dirSign = u.side === 0 ? -1 : 1;
    const fx = sx + a.normal[0] * dirSign * 20 + (Math.sin(time * 7.1) * 8);
    const fy = sy + a.normal[1] * dirSign * 20 + (Math.cos(time * 5.7) * 8);
    // flash particle
    const f = this.particles.find((p) => !p.active);
    if (f) {
      f.active = true; f.life = 0; f.maxLife = 0.18; f.vx = 0; f.vy = 0; f.scale0 = 0.55; f.scale1 = 0.22;
      f.sprite.texture = this.flashTex;
      f.sprite.blendMode = 'add';
      f.sprite.position.set(fx, fy);
      f.sprite.alpha = 0.95;
      f.sprite.visible = true;
      f.sprite.scale.set(f.scale0);
    }
    // smoke puff(s)
    for (let k = 0; k < 2; k += 1) {
      const s = this.particles.find((p) => !p.active);
      if (!s) break;
      s.active = true; s.life = 0; s.maxLife = 1.1 + k * 0.35;
      s.vx = (Math.sin(time * 3.3 + k) * 6 - 4); s.vy = -8 - k * 4;
      s.scale0 = 0.22 + k * 0.1; s.scale1 = 0.7 + k * 0.25;
      s.sprite.texture = this.smokeTex;
      s.sprite.blendMode = 'normal';
      s.sprite.position.set(fx + (k ? 5 : -3), fy - 2 - k * 3);
      s.sprite.alpha = 0.6;
      s.sprite.visible = true;
      s.sprite.scale.set(s.scale0);
    }
  }

  destroy(): void {
    for (const u of this.units) u.sprite.destroy();
    for (const p of this.particles) p.sprite.destroy();
    this.flashTex.destroy(true);
    this.smokeTex.destroy(true);
    for (const frames of this.atlasFrames.values()) for (const f of frames) f.destroy(false);
    this.container.destroy({ children: true });
  }
}

function fract(x: number): number {
  return x - Math.floor(x);
}

export function createUnitLayer(init: UnitLayerInit): UnitLayer {
  return new UnitLayer(init);
}

// Type-only re-exports used by other modules when wiring the showcase gallery.
export type { City, DetailData, UnitLayer as UnitLayerType };
