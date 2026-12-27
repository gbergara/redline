// Curated political palette and map-mode LUT builder. Country fill colours are desaturated,
// distinguishable and chosen so neighbouring polities separate without turning the world map into
// a toy-box choropleth; the shader tints terrain with them while preserving relief and luminance.

import type { Projection } from '../sim/types';
import type { MapMode, WorldCountry, WorldData } from './types';

/** Mode accents shared with the legend (kept in sync with styles.css swatches). */
export const MODE_HEX = {
  teal: '#45a99d',
  amber: '#d6a14d',
  crimson: '#d65a63',
  neutral: '#7f8d97',
  slate: '#55636d',
} as const;

export function hexToRgb(hex: string): [number, number, number] {
  const h = hex.replace('#', '');
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const hp = (((h % 360) + 360) % 360) / 60;
  const x = c * (1 - Math.abs((hp % 2) - 1));
  let r = 0, g = 0, b = 0;
  if (hp < 1) [r, g, b] = [c, x, 0];
  else if (hp < 2) [r, g, b] = [x, c, 0];
  else if (hp < 3) [r, g, b] = [0, c, x];
  else if (hp < 4) [r, g, b] = [0, x, c];
  else if (hp < 5) [r, g, b] = [x, 0, c];
  else [r, g, b] = [c, 0, x];
  const m = l - c / 2;
  return [Math.round((r + m) * 255), Math.round((g + m) * 255), Math.round((b + m) * 255)];
}

// 13 base hue families keyed by Natural Earth MAPCOLOR13; neighbours are coloured apart upstream.
const BASE_HUES: Array<[number, number, number]> = [
  [208, 0.40, 0.52], // steel blue
  [172, 0.40, 0.48], // sea green
  [92, 0.35, 0.47],  // olive sage
  [36, 0.48, 0.53],  // sand ochre
  [10, 0.44, 0.51],  // rust terracotta
  [268, 0.30, 0.53], // slate violet
  [332, 0.34, 0.53], // dusty rose
  [50, 0.42, 0.55],  // pale brass
  [136, 0.32, 0.45], // moss
  [192, 0.42, 0.47], // petrol
  [236, 0.32, 0.50], // indigo slate
  [304, 0.27, 0.51], // muted plum
  [22, 0.40, 0.52],  // copper
];

export function politicalColor(c: Pick<WorldCountry, 'i' | 'm'>): [number, number, number] {
  const m13 = Math.max(1, Math.min(13, c.m[2] || 1)) - 1;
  const m7 = Math.max(1, Math.min(7, c.m[0] || 4)) - 4;
  const m9 = Math.max(1, Math.min(9, c.m[1] || 5)) - 5;
  const [h, s, l] = BASE_HUES[m13];
  return hslToRgb(h + m7 * 3.5 + m9 * 2.0, Math.max(0.20, s + m9 * 0.014), Math.min(0.62, Math.max(0.36, l + m7 * 0.016 - m9 * 0.006)));
}

function mix(a: [number, number, number], b: [number, number, number], t: number): [number, number, number] {
  return [Math.round(a[0] + (b[0] - a[0]) * t), Math.round(a[1] + (b[1] - a[1]) * t), Math.round(a[2] + (b[2] - a[2]) * t)];
}

/**
 * Build a 256x1 RGBA lookup table for the shader: index 0 = sea, index i = polity i.
 * Playable nations take dynamic values from the current projection in non-political modes; the
 * remaining polities keep a restrained political tint (or neutral slate) so the world stays readable.
 */
export function buildLut(mode: MapMode, projection: Projection, world: WorldData): Uint8ClampedArray {
  const lut = new Uint8ClampedArray(256 * 4);
  if (mode === 'terrain') return lut;
  const teal = hexToRgb(MODE_HEX.teal);
  const amber = hexToRgb(MODE_HEX.amber);
  const crimson = hexToRgb(MODE_HEX.crimson);
  const neutral = hexToRgb(MODE_HEX.neutral);
  const slate = hexToRgb(MODE_HEX.slate);
  const slotCountry = new Map<number, Projection['countries'][number]>();
  for (const c of projection.countries) slotCountry.set(c.slot, c);
  const inBloc = (tag: string, slot: number) => projection.blocs.some((b) => b.tag === tag && b.members.includes(slot));

  for (const c of world.countries) {
    if (c.i < 1 || c.i > 255) continue;
    const base = politicalColor(c);
    let rgb: [number, number, number];
    if (mode === 'political') {
      rgb = base;
    } else if (mode === 'bloc') {
      if (c.s >= 0) {
        if (inBloc('EU', c.s)) rgb = amber;
        else if (inBloc('NATO', c.s)) rgb = teal;
        else if (inBloc('BRICS', c.s)) rgb = crimson;
        else rgb = neutral;
      } else {
        rgb = mix(base, slate, 0.58);
      }
    } else {
      const pc = c.s >= 0 ? slotCountry.get(c.s) : undefined;
      if (!pc) {
        rgb = mix(base, slate, 0.62);
      } else if (mode === 'debtRatio') {
        if (pc.debtRatioBps >= projection.constants.restructuringGateBps) rgb = crimson;
        else if (pc.debtRatioBps >= 5000) rgb = amber;
        else rgb = teal;
      } else {
        if (pc.stabilityBps >= 6500) rgb = teal;
        else if (pc.stabilityBps >= 5500) rgb = amber;
        else rgb = crimson;
      }
    }
    const o = c.i * 4;
    lut[o] = rgb[0];
    lut[o + 1] = rgb[1];
    lut[o + 2] = rgb[2];
    lut[o + 3] = 255;
  }
  return lut;
}

export function lutToCanvas(lut: Uint8ClampedArray): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.width = 256;
  canvas.height = 1;
  const ctx = canvas.getContext('2d');
  if (ctx) {
    const img = ctx.createImageData(256, 1);
    img.data.set(lut);
    ctx.putImageData(img, 0, 0);
  }
  return canvas;
}

/** Colour of a polity in the current mode, for DOM tooltips and markers. */
export function colorForId(mode: MapMode, id: number, projection: Projection, world: WorldData): string {
  if (mode === 'terrain') return MODE_HEX.neutral;
  const lut = buildLut(mode, projection, world);
  const o = Math.max(0, Math.min(255, id)) * 4;
  return `rgb(${lut[o]}, ${lut[o + 1]}, ${lut[o + 2]})`;
}
