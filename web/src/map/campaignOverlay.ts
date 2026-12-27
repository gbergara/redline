// Campaign map overlay: unit miniatures/counters, army clusters, selection rings, movement routes,
// operation plans, construction pins, battle marker effects and unit hit testing. All drawing is
// screen-space from world coordinates so counters stay crisp at every zoom.

import { Container, Graphics, Rectangle, Sprite, Text, Texture } from 'pixi.js';
import type { UnitAtlas } from './assets';
import { worldToScreen } from './camera';
import type { CameraView, WorldData } from './types';
import type { CampaignSnapshot, ConstructionKind, OrderKind, Unit, UnitStatus } from '../campaign/types';
import { RUS_POL_FRONT_ANCHOR, pointAlong, routeLength } from '../campaign/geo';
import type { Projection } from '../sim/types';

export interface CampaignOverlayOptions {
  time: number;
  reducedMotion: boolean;
  quality: number;
  activeTag: string;
  activeSlot: number;
  preview: { path: number[]; kind: OrderKind; valid: boolean } | null;
  planCursor: [number, number] | null;
  selectedBattleFront: number | null;
  tick: number;
}

export interface OverlayHit {
  type: 'unit' | 'army';
  id: string;
}

const COL = {
  active: 0xe9b75d,
  other: 0x4fb3a6,
  hostile: 0xe25c66,
  ink: 0x081016,
  bone: 0xf1e7d0,
  move: 0xe6b35c,
  attack: 0xe25c66,
  defend: 0x4fb3a6,
  plan: 0xe6b35c,
  draft: 0xf2d089,
  construction: 0x8fb37a,
};

const KIND_ORDER = ['mbt', 'ifv', 'spg', 'mlrs', 'sam', 'truck', 'fighter', 'heli', 'frigate', 'carrier', 'submarine'];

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
    g.addColorStop(0.4, outer);
    g.addColorStop(1, 'rgba(0,0,0,0)');
    ctx.fillStyle = g;
    ctx.fillRect(0, 0, size, size);
  }
  return Texture.from(canvas);
}

interface UnitRenderPos { x: number; y: number }

export class CampaignOverlay {
  container: Container;
  private atlas: UnitAtlas | null;
  private frames = new Map<string, Texture[]>();
  private unitsG: Graphics;
  private routesG: Graphics;
  private plansG: Graphics;
  private pinsG: Graphics;
  private battleG: Graphics;
  private selectionG: Graphics;
  private spriteLayer: Container;
  private effectLayer: Container;
  private labelLayer: Container;
  private sprites = new Map<string, Sprite>();
  private labels: Text[] = [];
  private renderPos = new Map<string, UnitRenderPos>();
  private screenPos = new Map<string, { x: number; y: number; radius: number; armyId: string }>();
  private clusterHits: Array<{ x: number; y: number; armyId: string }> = [];
  private flashTex: Texture;
  private smokeTex: Texture;
  private particles: Array<{ sprite: Sprite; life: number; maxLife: number; vx: number; vy: number; scale0: number; scale1: number; active: boolean }> = [];
  private lastTime = 0;
  private lastMuzzle = 0;
  private lastView: CameraView | null = null;

  constructor(opts: { world: WorldData; atlas: UnitAtlas | null }) {
    this.atlas = opts.atlas;
    this.container = new Container();
    this.container.eventMode = 'none';
    this.routesG = new Graphics();
    this.plansG = new Graphics();
    this.pinsG = new Graphics();
    this.battleG = new Graphics();
    this.selectionG = new Graphics();
    this.unitsG = new Graphics();
    this.spriteLayer = new Container();
    this.labelLayer = new Container();
    this.effectLayer = new Container();
    this.container.addChild(this.plansG, this.routesG, this.pinsG, this.selectionG, this.battleG, this.unitsG, this.spriteLayer, this.labelLayer, this.effectLayer);
    this.flashTex = makeGlowTexture(64, 'rgba(255,240,190,1)', 'rgba(255,150,60,0.55)');
    this.smokeTex = makeGlowTexture(64, 'rgba(190,185,175,0.85)', 'rgba(120,120,120,0.35)');
    this.buildFrames();
    for (let i = 0; i < 26; i += 1) {
      const sprite = new Sprite(this.smokeTex);
      sprite.anchor.set(0.5);
      sprite.visible = false;
      this.effectLayer.addChild(sprite);
      this.particles.push({ sprite, life: 0, maxLife: 1, vx: 0, vy: 0, scale0: 0.2, scale1: 0.6, active: false });
    }
  }

  private buildFrames(): void {
    if (!this.atlas) return;
    const { meta, texture } = this.atlas;
    for (const [type, def] of Object.entries(meta.types)) {
      const list: Texture[] = [];
      for (let d = 0; d < def.dirs; d += 1) {
        const idx = def.offset + d;
        const col = idx % meta.cols;
        const row = Math.floor(idx / meta.cols);
        list.push(new Texture({ source: texture.source, frame: new Rectangle(col * meta.cell, row * meta.cell, meta.cell, meta.cell) }));
      }
      this.frames.set(type, list);
    }
  }

  private label(index: number): Text {
    while (this.labels.length <= index) {
      const t = new Text({
        text: '',
        style: {
          fontFamily: 'Barlow Condensed, Arial Narrow, sans-serif', fontWeight: '700', fontSize: 13,
          fill: '#f6ecd6', stroke: { color: '#070c11', width: 3 }, letterSpacing: 1,
        },
      });
      t.anchor.set(0.5);
      t.roundPixels = true;
      this.labelLayer.addChild(t);
      this.labels.push(t);
    }
    return this.labels[index];
  }

  update(view: CameraView, vp: { width: number; height: number }, campaign: CampaignSnapshot, opts: CampaignOverlayOptions): void {
    this.lastView = view;
    const state = campaign.state;
    const projection = campaign.projection;
    if (!projection) return;
    const dt = Math.max(0.001, Math.min(0.1, opts.time - this.lastTime));
    this.lastTime = opts.time;
    const zoom = view.zoom;
    const time = opts.time;

    // ---- Smooth unit positions ----------------------------------------------------------
    for (const u of Object.values(state.units)) {
      const cur = this.renderPos.get(u.id);
      if (!cur) this.renderPos.set(u.id, { x: u.x, y: u.y });
      else {
        if (opts.reducedMotion) { cur.x = u.x; cur.y = u.y; }
        else {
          const k = 1 - Math.exp(-dt / 0.12);
          cur.x += (u.x - cur.x) * k;
          cur.y += (u.y - cur.y) * k;
        }
      }
    }

    const g = this.unitsG;
    g.clear();
    this.routesG.clear();
    this.plansG.clear();
    this.pinsG.clear();
    this.battleG.clear();
    this.selectionG.clear();
    this.screenPos.clear();
    this.clusterHits = [];
    let labelIdx = 0;

    const activeSlot = opts.activeSlot;
    const projectedFronts = projection.fronts;
    const activeCountryTag = opts.activeTag;
    const hostileSlots = new Set<number>();
    for (const f of projectedFronts) {
      if (f.a === activeSlot) hostileSlots.add(f.b);
      if (f.b === activeSlot) hostileSlots.add(f.a);
    }
    const sideColor = (tag: string, slot: number): number => {
      if (tag === activeCountryTag) return COL.active;
      if (hostileSlots.has(slot)) return COL.hostile;
      return COL.other;
    };

    // ---- Army clusters at strategic zoom (all playable capitals) ------------------------
    const individual = zoom >= 4.1;
    const clusterVis = 1 - smoothstep(3.6, 4.3, zoom);
    const spriteVis = smoothstep(5.0, 6.6, zoom);
    const counterVis = smoothstep(1.2, 1.9, zoom) * (1 - smoothstep(7.5, 9.5, zoom));

    for (const army of Object.values(state.armies)) {
      const units = army.unitIds.map((id) => state.units[id]).filter(Boolean);
      if (units.length === 0) continue;
      const cx = units.reduce((s, u) => s + u.x, 0) / units.length;
      const cy = units.reduce((s, u) => s + u.y, 0) / units.length;
      const isActive = army.tag === activeCountryTag;
      const showsCluster = !individual || !isActive && army.tag !== 'RUS' && army.tag !== 'POL';
      if (showsCluster && !individual && clusterVis > 0.02) {
        // At global/regional zoom: one army badge per army at its centroid.
        const [sx, sy] = worldToScreen(view, vp, cx, cy);
        if (sx < -30 || sy < -30 || sx > vp.width + 30 || sy > vp.height + 30) continue;
        const col = sideColor(army.tag, army.slot);
        const selected = campaign.selectedArmyId === army.id || (isActive && campaign.selectedUnitIds.length > 0 && campaign.selectedUnitIds.every((id) => army.unitIds.includes(id)));
        const w = 30, h = 19;
        g.roundRect(Math.round(sx) - w / 2, Math.round(sy) - h / 2, w, h, 2);
        g.fill({ color: 0x0a1117, alpha: 0.9 * clusterVis });
        g.roundRect(Math.round(sx) - w / 2, Math.round(sy) - h / 2, w, h, 2);
        g.stroke({ width: selected ? 1.8 : 1.2, color: selected ? COL.bone : col, alpha: 0.95 * clusterVis });
        // side stripe
        g.rect(Math.round(sx) - w / 2 + 1, Math.round(sy) - h / 2 + 1, 3, h - 2);
        g.fill({ color: col, alpha: 0.85 * clusterVis });
        // armour oval glyph
        g.ellipse(Math.round(sx) - 4, Math.round(sy), 5.4, 3.1);
        g.stroke({ width: 1, color: col, alpha: 0.95 * clusterVis });
        const txt = this.label(labelIdx++);
        txt.text = String(units.length);
        txt.style.fontSize = 12;
        txt.style.fill = '#f6ecd6';
        txt.position.set(Math.round(sx) + 7, Math.round(sy) + 0.5);
        txt.alpha = clusterVis;
        txt.visible = true;
        if (selected && isActive) {
          g.roundRect(Math.round(sx) - w / 2 - 3, Math.round(sy) - h / 2 - 3, w + 6, h + 6, 3);
          g.stroke({ width: 1.2, color: COL.active, alpha: 0.7 * clusterVis });
        }
        if (army.tag !== activeCountryTag && showsCluster) this.clusterHits.push({ x: sx, y: sy, armyId: army.id });
      }
    }

    // ---- Hide unused label pool --------------------------------------------------------
    for (let i = labelIdx; i < this.labels.length; i += 1) this.labels[i].visible = false;

    // ---- Detailed units (operational / close) ------------------------------------------
    const detailedTags = new Set<string>([activeCountryTag]);
    for (const f of projectedFronts) {
      const a = projection.countries.find((c) => c.slot === f.a)?.tag;
      const b = projection.countries.find((c) => c.slot === f.b)?.tag;
      if (a) detailedTags.add(a);
      if (b) detailedTags.add(b);
    }
    const visibleUnits: Unit[] = Object.values(state.units).filter((u) => detailedTags.has(u.tag));
    let shownSprites = 0;

    if (individual && counterVis > 0.01) {
      // Draw routes first (under units).
      for (const u of visibleUnits) {
        const tagActive = u.tag === activeCountryTag;
        if (!tagActive) continue;
        const drawOrder = (order: Unit['order'], dim: boolean) => {
          if (!order) return;
          const pts: Array<[number, number]> = [];
          for (let i = 0; i < order.path.length; i += 2) {
            pts.push(worldToScreen(view, vp, order.path[i], order.path[i + 1]));
          }
          if (pts.length < 2) return;
          const col = order.kind === 'attack' ? COL.attack : order.kind === 'move' ? COL.move : COL.defend;
          const alpha = dim ? 0.38 : 0.85;
          this.routesG.moveTo(pts[0][0], pts[0][1]);
          for (let i = 1; i < pts.length; i += 1) this.routesG.lineTo(pts[i][0], pts[i][1]);
          this.routesG.stroke({ width: dim ? 2 : 2.8, color: 0x05080b, alpha: 0.5 * alpha, cap: 'round', join: 'round' });
          // animated dash flow along route
          const total = routeLength(order.path);
          const dash = 9, gap = 7;
          const offset = (time * 26 + (u.id.length * 13)) % (dash + gap);
          let dist = -offset;
          while (dist < total) {
            const a = Math.max(0, dist / total);
            const b = Math.min(1, (dist + dash) / total);
            if (b > a) {
              const p0 = pointAlong(order.path, a);
              const p1 = pointAlong(order.path, b);
              const s0 = worldToScreen(view, vp, p0.x, p0.y);
              const s1 = worldToScreen(view, vp, p1.x, p1.y);
              this.routesG.moveTo(s0[0], s0[1]);
              this.routesG.lineTo(s1[0], s1[1]);
            }
            dist += dash + gap;
          }
          this.routesG.stroke({ width: dim ? 1.2 : 1.8, color: col, alpha, cap: 'round' });
          // destination marker
          const end = pts[pts.length - 1];
          const r = 4.5;
          if (order.kind === 'attack') {
            this.routesG.moveTo(end[0] - r, end[1] - r); this.routesG.lineTo(end[0] + r, end[1] + r);
            this.routesG.moveTo(end[0] - r, end[1] + r); this.routesG.lineTo(end[0] + r, end[1] - r);
          } else {
            this.routesG.moveTo(end[0], end[1] - r - 1); this.routesG.lineTo(end[0] + r + 1, end[1]); this.routesG.lineTo(end[0], end[1] + r + 1); this.routesG.lineTo(end[0] - r - 1, end[1]); this.routesG.closePath();
          }
          this.routesG.stroke({ width: 1.5, color: col, alpha: 0.95 });
          // progress highlight segment
          if (order.progress > 0.01) {
            const done = pointAlong(order.path, order.progress);
            const ds = worldToScreen(view, vp, done.x, done.y);
            this.routesG.moveTo(pts[0][0], pts[0][1]);
            for (let i = 1; i < pts.length; i += 1) {
              const t = i / (pts.length - 1);
              if (t <= order.progress) this.routesG.lineTo(pts[i][0], pts[i][1]);
            }
            this.routesG.lineTo(ds[0], ds[1]);
            this.routesG.stroke({ width: 2.6, color: 0xfff2d4, alpha: 0.5, cap: 'round' });
          }
        };
        drawOrder(u.order, false);
        u.orderQueue.slice(0, 2).forEach((o) => drawOrder(o, true));
      }
    }

    // Selected / preview routes even at lower zoom for active units (only if individual too).
    if (individual && opts.preview && opts.preview.path.length >= 4) {
      const col = opts.preview.kind === 'attack' ? COL.attack : COL.move;
      const pts: Array<[number, number]> = [];
      for (let i = 0; i < opts.preview.path.length; i += 2) pts.push(worldToScreen(view, vp, opts.preview.path[i], opts.preview.path[i + 1]));
      this.routesG.moveTo(pts[0][0], pts[0][1]);
      for (let i = 1; i < pts.length; i += 1) this.routesG.lineTo(pts[i][0], pts[i][1]);
      this.routesG.stroke({ width: 3.4, color: 0x04070a, alpha: 0.45, cap: 'round' });
      this.routesG.moveTo(pts[0][0], pts[0][1]);
      for (let i = 1; i < pts.length; i += 1) this.routesG.lineTo(pts[i][0], pts[i][1]);
      this.routesG.stroke({ width: 2, color: col, alpha: opts.preview.valid ? 0.9 : 0.55, cap: 'round' });
      const end = pts[pts.length - 1];
      const r = 7;
      this.routesG.moveTo(end[0], end[1] - r); this.routesG.lineTo(end[0] + r, end[1]); this.routesG.lineTo(end[0], end[1] + r); this.routesG.lineTo(end[0] - r, end[1]); this.routesG.closePath();
      this.routesG.stroke({ width: 1.6, color: opts.preview.valid ? col : COL.hostile, alpha: 0.95 });
    }

    // Units + counters
    if (individual) {
      for (const u of visibleUnits) {
        const cur = this.renderPos.get(u.id) ?? { x: u.x, y: u.y };
        const [sx, sy] = worldToScreen(view, vp, cur.x, cur.y);
        if (sx < -70 || sy < -70 || sx > vp.width + 70 || sy > vp.height + 70) continue;
        const col = sideColor(u.tag, u.slot);
        const selected = campaign.selectedUnitIds.includes(u.id);
        const hovered = campaign.hoverUnitId === u.id;
        this.screenPos.set(u.id, { x: sx, y: sy, radius: 18, armyId: u.armyId });

        const isAir = u.kind === 'fighter' || u.kind === 'heli';
        const isNaval = u.kind === 'frigate' || u.kind === 'carrier' || u.kind === 'submarine';
        const kindOrder = KIND_ORDER.indexOf(u.kind);
        const worldOffsetX = isAir ? 3.5 : isNaval ? 1.5 : 0;
        const worldOffsetY = isAir ? -5 : 0;
        const [vx, vy] = worldToScreen(view, vp, cur.x + worldOffsetX, cur.y + worldOffsetY);

        // Counter (regional/operational)
        if (counterVis > 0.02) {
          const w = 21, h = 14;
          const cx = Math.round(vx), cy = Math.round(vy);
          g.rect(cx - w / 2, cy - h / 2, w, h);
          g.fill({ color: 0x0a1117, alpha: 0.88 * counterVis });
          g.rect(cx - w / 2, cy - h / 2, w, h);
          g.stroke({ width: selected ? 1.7 : 1.1, color: selected ? COL.bone : col, alpha: 0.92 * counterVis });
          g.rect(cx - w / 2 + 1, cy - h / 2 + 1, w - 2, 1.4);
          g.fill({ color: col, alpha: 0.62 * counterVis });
          const uy = cy + 1;
          if (u.kind === 'mbt') { g.ellipse(cx, uy, 6.2, 3.4); g.stroke({ width: 1.05, color: col, alpha: 0.95 * counterVis }); }
          else if (u.kind === 'ifv') { g.ellipse(cx, uy, 6.2, 3.4); g.stroke({ width: 1.05, color: col, alpha: 0.95 * counterVis }); g.moveTo(cx - 5, uy - 3); g.lineTo(cx + 5, uy + 3); g.moveTo(cx - 5, uy + 3); g.lineTo(cx + 5, uy - 3); g.stroke({ width: 0.8, color: col, alpha: 0.82 * counterVis }); }
          else if (u.kind === 'spg' || u.kind === 'mlrs') { g.circle(cx, uy, 2); g.fill({ color: col, alpha: 0.95 * counterVis }); if (u.kind === 'mlrs') { g.circle(cx - 4, uy, 1.1); g.circle(cx + 4, uy, 1.1); g.fill({ color: col, alpha: 0.9 * counterVis }); } }
          else if (u.kind === 'sam') { g.moveTo(cx - 4.6, uy + 3.6); g.lineTo(cx, uy - 3.6); g.lineTo(cx + 4.6, uy + 3.6); g.stroke({ width: 1.05, color: col, alpha: 0.95 * counterVis }); }
          else if (u.kind === 'truck') { g.rect(cx - 4.6, uy - 2.6, 9.2, 5.2); g.stroke({ width: 0.95, color: col, alpha: 0.9 * counterVis }); }
          else if (isAir) { g.moveTo(cx - 5, uy + 4); g.lineTo(cx, uy - 5); g.lineTo(cx + 5, uy + 4); g.closePath(); g.stroke({ width: 1.05, color: col, alpha: 0.95 * counterVis }); g.moveTo(cx, uy - 5); g.lineTo(cx, uy + 2); g.stroke({ width: 0.9, color: col, alpha: 0.85 * counterVis }); }
          else { g.moveTo(cx - 5, uy - 3); g.lineTo(cx + 5, uy - 3); g.lineTo(cx, uy + 4); g.closePath(); g.stroke({ width: 1.05, color: col, alpha: 0.95 * counterVis }); }
        }

        // Status marker
        if (counterVis > 0.02 || spriteVis > 0.1) {
          const markerY = Math.round(vy) - 12;
          const lowSupply = u.supply < 32 || (campaign.state.modifiers && false);
          if (lowSupply) {
            g.circle(Math.round(vx) + 10, Math.round(vy) - 9, 3);
            g.fill({ color: 0xd9a24c, alpha: 0.95 });
          }
          if (u.status === 'attacking') {
            g.moveTo(Math.round(vx) + 9, markerY); g.lineTo(Math.round(vx) + 14, markerY + 4); g.lineTo(Math.round(vx) + 9, markerY + 8);
            g.stroke({ width: 1.6, color: COL.attack, alpha: 0.95 });
          } else if (u.status === 'defending') {
            g.rect(Math.round(vx) + 9, markerY + 1, 6, 6); g.stroke({ width: 1.3, color: COL.defend, alpha: 0.9 });
          }
        }

        // Selection ring / hover ring (under sprite)
        if (selected || hovered) {
          const ringR = 17 + (spriteVis > 0.4 ? spriteVis * 9 : 0);
          this.selectionG.ellipse(sx, sy + 6, ringR, ringR * 0.52);
          this.selectionG.stroke({ width: selected ? 2.2 : 1.4, color: selected ? COL.active : COL.bone, alpha: selected ? 0.95 : 0.5 });
          if (selected) {
            this.selectionG.ellipse(sx, sy + 6, ringR + 4, ringR * 0.52 + 3);
            this.selectionG.stroke({ width: 1, color: COL.active, alpha: 0.32 });
          }
        }

        // Miniature sprite (operational close)
        if (spriteVis > 0.02) {
          const frames = this.frames.get(u.kind) ?? [];
          if (frames.length > 0) {
            let sprite = this.sprites.get(u.id);
            if (!sprite) {
              sprite = new Sprite(frames[0]);
              sprite.anchor.set(0.5);
              this.spriteLayer.addChild(sprite);
              this.sprites.set(u.id, sprite);
            }
            // Direction from order path tangent, or unit's side facing.
            let heading = u.kind === 'fighter' || u.kind === 'heli' ? 0.6 : u.tag === 'RUS' ? Math.PI * 0.5 : Math.PI * 0.5;
            if (u.order && u.order.path.length >= 4) {
              const p = pointAlong(u.order.path, Math.min(1, u.order.progress + 0.02));
              const p2 = pointAlong(u.order.path, Math.min(1, u.order.progress + 0.08));
              heading = Math.atan2(p2.y - p.y, p2.x - p.x);
            } else if (isAir) {
              heading = -0.4 + Math.sin(time * 0.5 + kindOrder) * 0.25;
            } else if (u.tag === 'RUS') {
              heading = 0.55;
            } else if (u.tag === 'POL') {
              heading = -2.2;
            } else {
              heading = 0.55 + (kindOrder % 3) * 0.35;
            }
            const deg = ((heading * 180) / Math.PI + 360) % 360;
            const dirIdx = Math.round((deg / 360) * frames.length) % frames.length;
            if (sprite.texture !== frames[dirIdx]) sprite.texture = frames[dirIdx];
            const cellPx = isNaval ? 46 + spriteVis * 30 : isAir ? 36 + spriteVis * 24 : 38 + spriteVis * 30;
            sprite.position.set(Math.round(vx * 2) / 2, Math.round(vy * 2) / 2);
            const sc = cellPx / (this.atlas?.meta.cell ?? 160);
            sprite.scale.set(sc);
            sprite.alpha = spriteVis * (selected ? 1 : 0.95);
            sprite.visible = true;
            shownSprites += 1;
            // contact shadow
            this.unitsG.ellipse(vx + cellPx * 0.03, vy + cellPx * 0.15, cellPx * 0.27, cellPx * 0.095);
            this.unitsG.fill({ color: 0x020507, alpha: 0.36 * spriteVis });
            if (!isAir) {
              this.unitsG.ellipse(vx, vy + cellPx * 0.1, cellPx * 0.25, cellPx * 0.085);
              this.unitsG.stroke({ width: 1.2, color: col, alpha: 0.4 * spriteVis });
            }
          }
        } else {
          const sp = this.sprites.get(u.id);
          if (sp) sp.visible = false;
        }
      }
      // hide sprites for units not visible
      for (const [id, sp] of this.sprites) {
        if (!visibleUnits.some((u) => u.id === id)) sp.visible = false;
      }
    } else {
      for (const sp of this.sprites.values()) sp.visible = false;
    }

    // ---- Operations / plans -------------------------------------------------------------
    for (const op of Object.values(state.operations)) {
      if (op.status === 'cancelled') continue;
      const pts: Array<[number, number]> = [];
      for (let i = 0; i < op.points.length; i += 2) pts.push(worldToScreen(view, vp, op.points[i], op.points[i + 1]));
      if (pts.length < 2) continue;
      const isActiveOp = op.status === 'active';
      const col = op.kind === 'defensive' ? COL.defend : COL.attack;
      const alpha = isActiveOp ? 0.95 : 0.7;
      if (isActiveOp) {
        // shaded corridor
        const left: Array<[number, number]> = [];
        const right: Array<[number, number]> = [];
        for (let i = 0; i < pts.length; i += 1) {
          const prev = pts[Math.max(0, i - 1)];
          const next = pts[Math.min(pts.length - 1, i + 1)];
          const dx = next[0] - prev[0], dy = next[1] - prev[1];
          const l = Math.hypot(dx, dy) || 1;
          const nx = -dy / l, ny = dx / l;
          const width = 10 + zoom * 1.4;
          left.push([pts[i][0] + nx * width, pts[i][1] + ny * width]);
          right.push([pts[i][0] - nx * width, pts[i][1] - ny * width]);
        }
        this.plansG.poly([...left, ...right.slice().reverse()].flat(), true);
        this.plansG.fill({ color: col, alpha: 0.07 * alpha });
      }
      // main line
      this.plansG.moveTo(pts[0][0], pts[0][1]);
      for (let i = 1; i < pts.length; i += 1) this.plansG.lineTo(pts[i][0], pts[i][1]);
      this.plansG.stroke({ width: isActiveOp ? 5 : 3.5, color: 0x04070a, alpha: 0.42 });
      this.plansG.moveTo(pts[0][0], pts[0][1]);
      for (let i = 1; i < pts.length; i += 1) this.plansG.lineTo(pts[i][0], pts[i][1]);
      if (isActiveOp) {
        this.plansG.stroke({ width: 2.3, color: col, alpha, cap: 'round', join: 'round' });
      } else {
        // draft/dashed
        for (let i = 0; i < pts.length - 1; i += 1) {
          if (i % 2 === 0) {
            this.plansG.moveTo(pts[i][0], pts[i][1]);
            this.plansG.lineTo(pts[i + 1][0], pts[i + 1][1]);
          }
        }
        this.plansG.stroke({ width: 1.8, color: COL.draft, alpha: alpha * 0.8, cap: 'round' });
      }
      // objective marker at last point
      const end = pts[pts.length - 1];
      const r = isActiveOp ? 6.5 : 5;
      this.plansG.moveTo(end[0], end[1] - r); this.plansG.lineTo(end[0] + r, end[1]); this.plansG.lineTo(end[0], end[1] + r); this.plansG.lineTo(end[0] - r, end[1]); this.plansG.closePath();
      this.plansG.fill({ color: 0x0a1117, alpha: 0.85 });
      this.plansG.stroke({ width: 1.5, color: col, alpha });
      if (isActiveOp) {
        // progress wedge along line
        const total = routeLength(op.points);
        const done = pointAlong(op.points, op.progress);
        const [dx, dy] = worldToScreen(view, vp, done.x, done.y);
        this.plansG.moveTo(pts[0][0], pts[0][1]);
        for (let i = 1; i < pts.length; i += 1) {
          const frac = i / (pts.length - 1);
          if (frac <= op.progress) this.plansG.lineTo(pts[i][0], pts[i][1]);
        }
        this.plansG.lineTo(dx, dy);
        this.plansG.stroke({ width: 3.0, color: 0xfff1cf, alpha: 0.55 * alpha });
        void total;
      }
      // handles for draft plans
      if (op.status === 'draft') {
        for (const p of pts) { this.plansG.circle(p[0], p[1], 2.4); this.plansG.fill({ color: COL.draft, alpha: 0.9 }); }
      }
    }

    // ---- Draft frontline / plan being drawn ---------------------------------------------
    if (campaign.planDraft.length >= 2) {
      const pts: Array<[number, number]> = [];
      for (let i = 0; i < campaign.planDraft.length; i += 2) pts.push(worldToScreen(view, vp, campaign.planDraft[i], campaign.planDraft[i + 1]));
      const cursor = opts.planCursor ? worldToScreen(view, vp, opts.planCursor[0], opts.planCursor[1]) : null;
      const all = cursor ? [...pts, cursor] : pts;
      this.plansG.moveTo(all[0][0], all[0][1]);
      for (let i = 1; i < all.length; i += 1) this.plansG.lineTo(all[i][0], all[i][1]);
      this.plansG.stroke({ width: 2.2, color: COL.draft, alpha: 0.9, cap: 'round', join: 'round' });
      for (const p of pts) { this.plansG.circle(p[0], p[1], 3.2); this.plansG.fill({ color: COL.draft, alpha: 0.95 }); }
    }

    // ---- Construction pins --------------------------------------------------------------
    for (const p of Object.values(state.constructions)) {
      if (p.status === 'cancelled') continue;
      const [sx, sy] = worldToScreen(view, vp, p.x, p.y);
      if (sx < -30 || sy < -30 || sx > vp.width + 30 || sy > vp.height + 30) continue;
      if (zoom < 1.6) continue;
      const col = p.status === 'complete' ? COL.active : COL.construction;
      this.drawPin(sx, sy, p.kind, col, p.progress, p.status === 'complete');
    }

    // ---- Battle marker (front line / active engagement) ---------------------------------
    const front = projectedFronts[0];
    if (front) {
      const anchor = RUS_POL_FRONT_ANCHOR;
      const [sx, sy] = worldToScreen(view, vp, anchor[0], anchor[1]);
      if (sx > -40 && sy > -40 && sx < vp.width + 40 && sy < vp.height + 40) {
        const hot = front.posture !== 0 || front.status !== 0 || campaign.state.operations && Object.values(campaign.state.operations).some((o) => o.status === 'active' && o.tag === activeCountryTag);
        const pulse = 0.5 + 0.5 * Math.sin(time * (hot ? 4.2 : 2.1));
        const r = (hot ? 17 : 14) + pulse * 3;
        this.battleG.circle(sx, sy, r + 6);
        this.battleG.stroke({ width: 1.2, color: COL.hostile, alpha: 0.28 + pulse * 0.25 });
        this.battleG.circle(sx, sy, r);
        this.battleG.fill({ color: 0x16080b, alpha: 0.72 });
        this.battleG.circle(sx, sy, r);
        this.battleG.stroke({ width: 1.8, color: COL.hostile, alpha: 0.9 });
        // crossed swords glyph
        const sw = r * 0.52;
        this.battleG.moveTo(sx - sw, sy - sw * 0.7); this.battleG.lineTo(sx + sw, sy + sw * 0.7);
        this.battleG.moveTo(sx + sw, sy - sw * 0.7); this.battleG.lineTo(sx - sw, sy + sw * 0.7);
        this.battleG.stroke({ width: 1.8, color: 0xffd7d9, alpha: 0.95, cap: 'round' });
        // strength arcs (two half rings)
        const sa = Math.max(0.08, Math.min(1, front.strengthA / 10000));
        const sb = Math.max(0.08, Math.min(1, front.strengthB / 10000));
        this.battleG.arc(sx, sy, r + 3.5, Math.PI, Math.PI + Math.PI * sa);
        this.battleG.stroke({ width: 2.4, color: COL.active, alpha: 0.9, cap: 'round' });
        this.battleG.arc(sx, sy, r + 3.5, 0, Math.PI * sb);
        this.battleG.stroke({ width: 2.4, color: COL.other, alpha: 0.9, cap: 'round' });
      }
      // Existing front line / supply hints handled by old layer; draw a subtle front axis here.
      const [ax, ay] = worldToScreen(view, vp, anchor[0], anchor[1]);
      const lineVis = smoothstep(1.4, 2.4, zoom);
      if (lineVis > 0.01) {
        const half = Math.min(72, 18 + zoom * 4.5);
        this.battleG.moveTo(ax - 14, ay - half * 0.55);
        this.battleG.lineTo(ax + 10, ay + half * 0.55);
        this.battleG.stroke({ width: 4.6, color: 0x05080b, alpha: 0.42 * lineVis, cap: 'round' });
        this.battleG.moveTo(ax - 14, ay - half * 0.55);
        this.battleG.lineTo(ax + 10, ay + half * 0.55);
        this.battleG.stroke({ width: 1.8, color: COL.attack, alpha: 0.85 * lineVis, cap: 'round' });
      }
    }

    // ---- Battlefield effects (only while a front is hot) -------------------------------
    const fxEnabled = !opts.reducedMotion && zoom >= 4.6 && opts.quality >= 0.5 && !!front;
    if (fxEnabled && time - this.lastMuzzle > (front.posture !== 0 ? 0.45 : 1.0)) {
      this.lastMuzzle = time;
      this.emitFlash(view, vp, time);
    }
    for (const p of this.particles) {
      if (!p.active) continue;
      p.life += dt;
      const k = p.life / p.maxLife;
      if (k >= 1) { p.active = false; p.sprite.visible = false; continue; }
      p.sprite.x += p.vx * dt; p.sprite.y += p.vy * dt;
      p.sprite.alpha = (1 - k) * (1 - k) * 0.7;
      const s = p.scale0 + (p.scale1 - p.scale0) * k;
      p.sprite.scale.set(s);
    }
    void shownSprites;
  }

  private drawPin(sx: number, sy: number, kind: ConstructionKind, color: number, progress: number, complete: boolean): void {
    const g = this.pinsG;
    const x = Math.round(sx) - 0.5, y = Math.round(sy) - 0.5;
    g.moveTo(x, y - 9); g.lineTo(x + 8, y - 4); g.lineTo(x + 8, y + 4); g.lineTo(x, y + 9); g.lineTo(x - 8, y + 4); g.lineTo(x - 8, y - 4); g.closePath();
    g.fill({ color: 0x0a1117, alpha: 0.9 });
    g.moveTo(x, y - 9); g.lineTo(x + 8, y - 4); g.lineTo(x + 8, y + 4); g.lineTo(x, y + 9); g.lineTo(x - 8, y + 4); g.lineTo(x - 8, y - 4); g.closePath();
    g.stroke({ width: 1.3, color, alpha: 0.95 });
    // kind glyph
    if (kind === 'factory') { g.rect(x - 4, y - 1, 8, 5); g.fill({ color, alpha: 0.85 }); g.rect(x + 1, y - 5, 2, 4); g.fill({ color, alpha: 0.85 }); }
    else if (kind === 'infrastructure') { g.moveTo(x - 5, y + 2); g.lineTo(x + 5, y - 3); g.stroke({ width: 1.6, color, alpha: 0.9 }); }
    else if (kind === 'supply_hub') { g.rect(x - 4, y - 3, 8, 6); g.stroke({ width: 1.1, color, alpha: 0.9 }); g.moveTo(x - 4, y); g.lineTo(x + 4, y); g.stroke({ width: 0.9, color, alpha: 0.8 }); }
    else if (kind === 'airbase') { g.moveTo(x - 5, y + 3); g.lineTo(x + 5, y - 3); g.moveTo(x, y - 5); g.lineTo(x, y + 5); g.stroke({ width: 1.2, color, alpha: 0.9 }); }
    else if (kind === 'naval_base') { g.moveTo(x, y - 5); g.lineTo(x, y + 2); g.moveTo(x - 4, y + 1); g.lineTo(x + 4, y + 1); g.stroke({ width: 1.3, color, alpha: 0.9 }); g.moveTo(x - 3, y + 4); g.lineTo(x + 3, y + 4); g.stroke({ width: 1.1, color, alpha: 0.8 }); }
    else if (kind === 'fortification') { g.moveTo(x, y - 5); g.lineTo(x + 4, y - 2); g.lineTo(x + 3, y + 3); g.lineTo(x, y + 5); g.lineTo(x - 3, y + 3); g.lineTo(x - 4, y - 2); g.closePath(); g.stroke({ width: 1.1, color, alpha: 0.9 }); }
    else if (kind === 'power_plant') { g.moveTo(x + 1, y - 5); g.lineTo(x - 3, y + 1); g.lineTo(x + 1, y + 1); g.lineTo(x - 1, y + 5); g.lineTo(x + 4, y - 1); g.lineTo(x, y - 1); g.closePath(); g.fill({ color, alpha: 0.85 }); }
    if (!complete && progress > 0) {
      const r = 12.5;
      const start = -Math.PI / 2;
      g.arc(x, y, r, start, start + Math.PI * 2 * progress);
      g.stroke({ width: 1.6, color, alpha: 0.65 });
    }
  }

  private emitFlash(view: CameraView, vp: { width: number; height: number }, time: number): void {
    const [sx, sy] = worldToScreen(view, vp, RUS_POL_FRONT_ANCHOR[0], RUS_POL_FRONT_ANCHOR[1]);
    const fx = sx + (Math.sin(time * 9.7) * 34) + (Math.cos(time * 3.3) * 12);
    const fy = sy + (Math.cos(time * 7.1) * 28) - 6;
    const f = this.particles.find((p) => !p.active);
    if (f) {
      f.active = true; f.life = 0; f.maxLife = 0.2; f.vx = 0; f.vy = 0; f.scale0 = 0.6; f.scale1 = 0.22;
      f.sprite.texture = this.flashTex; f.sprite.blendMode = 'add';
      f.sprite.position.set(fx, fy); f.sprite.alpha = 0.95; f.sprite.visible = true; f.sprite.scale.set(f.scale0);
    }
    for (let k = 0; k < 2; k += 1) {
      const s = this.particles.find((p) => !p.active);
      if (!s) break;
      s.active = true; s.life = 0; s.maxLife = 1.0 + k * 0.3; s.vx = Math.sin(time * 5 + k) * 7; s.vy = -9 - k * 3;
      s.scale0 = 0.2 + k * 0.1; s.scale1 = 0.68 + k * 0.22;
      s.sprite.texture = this.smokeTex; s.sprite.blendMode = 'normal';
      s.sprite.position.set(fx + (k ? 5 : -4), fy - 2); s.sprite.alpha = 0.55; s.sprite.visible = true; s.sprite.scale.set(s.scale0);
    }
  }

  /** Hit-test units (detailed) or army clusters in screen pixels. */
  hitTest(sx: number, sy: number, view: CameraView): OverlayHit | null {
    let best: OverlayHit | null = null;
    let bestD = 20;
    for (const [id, pos] of this.screenPos) {
      const d = Math.hypot(pos.x - sx, pos.y - sy);
      if (d < bestD) { bestD = d; best = { type: 'unit', id }; }
    }
    if (best) return best;
    if (view.zoom < 4.1) {
      let cD = 26;
      let cBest: OverlayHit | null = null;
      for (const c of this.clusterHits) {
        const d = Math.hypot(c.x - sx, c.y - sy);
        if (d < cD) { cD = d; cBest = { type: 'army', id: c.armyId }; }
      }
      if (cBest) return cBest;
    }
    return null;
  }

  /** Battle marker hit test (front anchor circle, screen px). */
  hitBattle(sx: number, sy: number, view: CameraView, vp: { width: number; height: number }): boolean {
    if (!this.lastView) return false;
    const [fx, fy] = worldToScreen(view, vp, RUS_POL_FRONT_ANCHOR[0], RUS_POL_FRONT_ANCHOR[1]);
    return Math.hypot(sx - fx, sy - fy) <= 24;
  }

  destroy(): void {
    for (const sp of this.sprites.values()) sp.destroy();
    for (const f of this.frames.values()) for (const t of f) t.destroy(false);
    for (const p of this.particles) p.sprite.destroy();
    this.flashTex.destroy(true);
    this.smokeTex.destroy(true);
    this.container.destroy({ children: true });
  }
}

export function createCampaignOverlay(opts: { world: WorldData; atlas: UnitAtlas | null }): CampaignOverlay {
  return new CampaignOverlay(opts);
}

export type { Projection, UnitStatus };
