// Interactive world map for scenario/country selection. Canvas-drawn Natural Earth shapes
// with brass-ringed playable-power markers; click a country or marker to select it.

import { useEffect, useMemo, useRef, useState } from 'react';
import type { WorldCountry, WorldData } from '../map/types';
import { Flag } from './Flag';
import { useI18n } from '../i18n';

const W = 2048;
const H = 1024;

function inCountry(c: WorldCountry, x: number, y: number): boolean {
  if (x < c.b[0] / 10 || x > c.b[2] / 10 || y < c.b[1] / 10 || y > c.b[3] / 10) return false;
  let inside = false;
  for (const ring of c.poly) {
    const n = ring.length / 2;
    for (let i = 0, j = n - 1; i < n; j = i, i += 1) {
      const xi = ring[i * 2] / 10, yi = ring[i * 2 + 1] / 10;
      const xj = ring[j * 2] / 10, yj = ring[j * 2 + 1] / 10;
      if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside;
    }
  }
  return inside;
}

export function WorldPicker(props: {
  world: WorldData | null;
  selectedTag: string;
  selectedSlot: number;
  query: string;
  onSelect: (tag: string, slot: number) => void;
}) {
  const { world, selectedTag, selectedSlot, query, onSelect } = props;
  const { t } = useI18n();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const [size, setSize] = useState({ w: 640, h: 320 });
  const [hover, setHover] = useState<string | null>(null);

  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return undefined;
    const measure = () => {
      const w = Math.max(240, el.clientWidth);
      setSize({ w, h: Math.round(w * (H / W)) });
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const playable = useMemo(
    () => (world ? world.countries.filter((c) => c.s >= 0).sort((a, b) => a.s - b.s) : []),
    [world],
  );
  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return new Set(playable.map((c) => c.t));
    return new Set(
      playable.filter((c) => c.t.toLowerCase().includes(q) || c.n.toLowerCase().includes(q) || c.es.toLowerCase().includes(q)).map((c) => c.t),
    );
  }, [playable, query]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !world) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    canvas.width = Math.round(size.w * dpr);
    canvas.height = Math.round(size.h * dpr);
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const sx = size.w / W;
    const sy = size.h / H;
    const tx = (x: number) => x * sx;
    const ty = (y: number) => y * sy;
    const bg = ctx.createLinearGradient(0, 0, 0, size.h);
    bg.addColorStop(0, '#081721');
    bg.addColorStop(0.55, '#0a1b26');
    bg.addColorStop(1, '#07131b');
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, size.w, size.h);
    // Latitude graticule for visual structure.
    ctx.strokeStyle = 'rgba(160, 190, 205, 0.06)';
    ctx.lineWidth = 0.6;
    for (let gx = 0; gx <= W; gx += 256) {
      ctx.beginPath(); ctx.moveTo(tx(gx), 0); ctx.lineTo(tx(gx), size.h); ctx.stroke();
    }
    for (let gy = 0; gy <= H; gy += 256) {
      ctx.beginPath(); ctx.moveTo(0, ty(gy)); ctx.lineTo(size.w, ty(gy)); ctx.stroke();
    }

    const drawCountry = (c: WorldCountry) => {
      ctx.beginPath();
      for (const ring of c.poly) {
        for (let i = 0; i < ring.length; i += 2) {
          const x = tx(ring[i] / 10), y = ty(ring[i + 1] / 10);
          if (i === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
        }
        ctx.closePath();
      }
      ctx.fill('evenodd');
      ctx.stroke();
    };

    // Non-playable cartographic context: dark desaturated land shapes.
    ctx.fillStyle = 'rgba(35, 56, 68, 0.72)';
    ctx.strokeStyle = 'rgba(120, 145, 155, 0.22)';
    ctx.lineWidth = 0.55;
    for (const c of world.countries) {
      if (c.s >= 0) continue;
      drawCountry(c);
    }
    // Playable powers on top, highlighted by selection/filter state.
    for (const c of playable) {
      const selected = c.t === selectedTag;
      const match = filtered.has(c.t);
      ctx.fillStyle = selected
        ? 'rgba(230, 180, 95, 0.86)'
        : !match
          ? 'rgba(46, 66, 78, 0.45)'
          : c.s === selectedSlot
            ? 'rgba(230, 180, 95, 0.62)'
            : 'rgba(102, 166, 160, 0.55)';
      ctx.strokeStyle = selected ? '#fff1cf' : match ? 'rgba(217, 200, 162, 0.55)' : 'rgba(120, 140, 150, 0.22)';
      ctx.lineWidth = selected ? 1.4 : 0.7;
      ctx.shadowColor = selected ? 'rgba(230, 180, 95, 0.55)' : 'transparent';
      ctx.shadowBlur = selected ? 9 : 0;
      drawCountry(c);
      ctx.shadowBlur = 0;
    }
    // Subtle vignette + frame line.
    const vg = ctx.createRadialGradient(size.w / 2, size.h / 2, size.h * 0.25, size.w / 2, size.h / 2, size.w * 0.72);
    vg.addColorStop(0, 'rgba(0,0,0,0)');
    vg.addColorStop(1, 'rgba(0,0,0,0.42)');
    ctx.fillStyle = vg;
    ctx.fillRect(0, 0, size.w, size.h);
  }, [world, size, selectedTag, selectedSlot, filtered, playable]);

  const toDesign = (ev: React.MouseEvent<HTMLCanvasElement>): [number, number] => {
    const rect = ev.currentTarget.getBoundingClientRect();
    const x = ((ev.clientX - rect.left) / rect.width) * W;
    const y = ((ev.clientY - rect.top) / rect.height) * H;
    return [x, y];
  };

  const hit = (ev: React.MouseEvent<HTMLCanvasElement>): WorldCountry | null => {
    if (!world) return null;
    const [x, y] = toDesign(ev);
    for (const c of playable) if (inCountry(c, x, y)) return c;
    return null;
  };

  const selectedShape = playable.find((c) => c.t === selectedTag) ?? null;
  // Deterministic collision relaxation in pixel space so European markers do not cover each other.
  const markerPoints = useMemo(() => {
    const out = new Map<string, { x: number; y: number }>();
    const placed: Array<{ x: number; y: number }> = [];
    const collide = (x: number, y: number) => placed.some((p) => Math.abs(p.x - x) < 32 && Math.abs(p.y - y) < 23);
    const dirs = [0, 1, -1, 2, -2, 3, -3, 4, -4].map((k) => (k * Math.PI) / 4);
    for (const c of playable) {
      const bx = Math.max(18, Math.min(size.w - 18, ((c.l[0] / 10) / W) * size.w));
      const by = Math.max(16, Math.min(size.h - 16, ((c.l[1] / 10) / H) * size.h));
      let x = bx, y = by;
      if (collide(x, y)) {
        let found = false;
        for (const r of [26, 44, 62, 82, 104]) {
          for (const a of dirs) {
            const cx = Math.max(18, Math.min(size.w - 18, bx + Math.cos(a) * r));
            const cy = Math.max(16, Math.min(size.h - 16, by + Math.sin(a) * r));
            if (!collide(cx, cy)) { x = cx; y = cy; found = true; break; }
          }
          if (found) break;
        }
      }
      placed.push({ x, y });
      out.set(c.t, { x, y });
    }
    return out;
  }, [playable, size]);

  return (
    <div
      ref={wrapRef}
      className="world-picker"
      data-testid="landing-world-picker"
      style={{ height: size.h }}
    >
      <canvas
        ref={canvasRef}
        className="world-picker-canvas"
        style={{ width: '100%', height: '100%' }}
        onMouseMove={(ev) => {
          const c = hit(ev);
          setHover(c ? c.t : null);
        }}
        onMouseLeave={() => setHover(null)}
        onClick={(ev) => {
          const c = hit(ev);
          if (c) onSelect(c.t, c.s);
        }}
        aria-label={t('landing.worldAria')}
        role="img"
      />
      {world && playable.map((c) => {
        const selected = c.t === selectedTag;
        const match = filtered.has(c.t);
        const pt = markerPoints.get(c.t) ?? { x: size.w / 2, y: size.h / 2 };
        return (
          <button
            key={c.t}
            type="button"
            className={`world-marker ${selected ? 'selected' : ''} ${match ? '' : 'dimmed'}`}
            style={{ left: `${pt.x}px`, top: `${pt.y}px` }}
            data-testid={`landing-marker-${c.t}`}
            aria-pressed={selected}
            title={c.n}
            onClick={(ev) => { ev.stopPropagation(); onSelect(c.t, c.s); }}
          >
            <Flag tag={c.t} size={16} />
            <span>{c.n}</span>
          </button>
        );
      })}
      {world && selectedShape && (
        <div className="world-picker-caption" data-testid="landing-world-caption">
          <span className="mono">{t('landing.worldCaptionLeft', { country: selectedShape.n })}</span>
          <span className="mono">{t('landing.worldCaptionRight')}</span>
        </div>
      )}
      {hover && world && (
        <div className="world-picker-hover mono">
          {world.countries.find((c) => c.t === hover)?.n ?? hover}
        </div>
      )}
    </div>
  );
}
