// One TOKENS geometry table for every renderer (paper §09, skill redline-token):
// 120×72 design space centred at (60, 36), ink #0b1016, 2.2-unit outline, three flat tones.
// Faction palettes swap body/shade/accent only — geometry never changes.

export type UnitId = 'mbt' | 'ifv' | 'frigate' | 'fighter';
export type Palette = 'amber' | 'teal' | 'crimson';
export type MotionKind = 'ground' | 'sea' | 'air';

export interface PaletteColors {
  body: string;
  shade: string;
  accent: string;
  track: string;
  ring: string;
}

export const INK = '#0b1016';
export const ROLE: Record<string, string> = {
  ink: INK,
  glass: '#bfe6f2',
  flame: '#ffb347',
  flame2: '#ff6b4a',
};

export const PALETTES: Record<Palette, PaletteColors> = {
  amber: {
    body: '#e6a84a',
    shade: '#a9742a',
    accent: '#5c3d12',
    track: '#1b2530',
    ring: '#f6c97a',
  },
  teal: {
    body: '#49b0a3',
    shade: '#2c776e',
    accent: '#16443f',
    track: '#16222b',
    ring: '#87d8ce',
  },
  crimson: {
    body: '#e35863',
    shade: '#9c3540',
    accent: '#571c24',
    track: '#1e171c',
    ring: '#ff9aa2',
  },
};

export const PALETTE_IDS: Palette[] = ['amber', 'teal', 'crimson'];

export function colorOf(role: string, pal: PaletteColors): string {
  if (role === 'body') return pal.body;
  if (role === 'shade') return pal.shade;
  if (role === 'accent') return pal.accent;
  if (role === 'track') return pal.track;
  if (role === 'ring') return pal.ring;
  return ROLE[role] ?? pal.body;
}

export type TokenShape =
  | { t: 'poly'; fill: string; pts: [number, number][]; noStroke?: boolean; flame?: boolean }
  | { t: 'rect' | 'rr'; x: number; y: number; w: number; h: number; rx?: number; r?: number; fill: string; noStroke?: boolean }
  | { t: 'circle'; c: [number, number]; r: number; fill: string; noStroke?: boolean }
  | { t: 'ellipse'; c: [number, number]; rx: number; ry: number; fill: string; noStroke?: boolean }
  | { t: 'line'; a: [number, number]; b: [number, number]; w: number; stroke: string };

export interface TokenDef {
  name: string;
  long: string;
  motion: MotionKind;
  shadow?: { cx: number; cy: number; rx: number; ry: number };
  shapes: TokenShape[];
}

export const TOKENS: Record<UnitId, TokenDef> = {
  mbt: {
    name: 'MBT',
    long: 'Main Battle Tank',
    motion: 'ground',
    shadow: { cx: 60, cy: 66, rx: 46, ry: 3.5 },
    shapes: [
      { t: 'rr', x: 12, y: 52, w: 96, h: 10, r: 5, fill: 'track' },
      { t: 'poly', fill: 'body', pts: [[17, 46], [27, 37], [84, 37], [99, 44], [104, 48], [104, 55], [17, 55]] },
      { t: 'poly', fill: 'shade', pts: [[17, 50], [104, 50], [104, 55], [17, 55]], noStroke: true },
      { t: 'poly', fill: 'body', pts: [[44, 37], [50, 28], [70, 28], [79, 37]] },
      { t: 'poly', fill: 'shade', pts: [[50, 32], [74, 32], [77, 37], [46, 37]], noStroke: true },
      { t: 'poly', fill: 'shade', pts: [[76, 30.2], [113, 28.6], [113, 31.8], [76, 33.4]] },
      { t: 'rect', x: 109, y: 27.6, w: 6, h: 5.4, rx: 1, fill: 'accent' },
      { t: 'circle', c: [59, 27.3], r: 3.2, fill: 'accent' },
      { t: 'line', a: [52, 28], b: [47, 15], w: 1.8, stroke: 'ink' },
      { t: 'circle', c: [28, 58.3], r: 3.6, fill: 'accent' },
      { t: 'circle', c: [44, 58.3], r: 3.6, fill: 'accent' },
      { t: 'circle', c: [60, 58.3], r: 3.6, fill: 'accent' },
      { t: 'circle', c: [76, 58.3], r: 3.6, fill: 'accent' },
      { t: 'circle', c: [92, 58.3], r: 3.6, fill: 'accent' },
    ],
  },
  ifv: {
    name: 'IFV',
    long: 'Infantry Fighting Vehicle',
    motion: 'ground',
    shadow: { cx: 60, cy: 66, rx: 44, ry: 3.4 },
    shapes: [
      { t: 'rr', x: 15, y: 51, w: 90, h: 11, r: 5.5, fill: 'track' },
      { t: 'poly', fill: 'body', pts: [[19, 36], [30, 29], [88, 29], [102, 40], [102, 54], [19, 54]] },
      { t: 'poly', fill: 'shade', pts: [[19, 48], [102, 48], [102, 54], [19, 54]], noStroke: true },
      { t: 'poly', fill: 'accent', pts: [[22, 38], [30, 36], [30, 49], [22, 49]] },
      { t: 'poly', fill: 'body', pts: [[48, 29], [55, 20], [72, 20], [78, 29]] },
      { t: 'poly', fill: 'shade', pts: [[76, 22.6], [100, 21.4], [100, 24.2], [76, 25.6]] },
      { t: 'rect', x: 53, y: 13.5, w: 14, h: 5.5, rx: 1.5, fill: 'accent' },
      { t: 'circle', c: [64, 23], r: 2.4, fill: 'accent' },
      { t: 'line', a: [58, 20], b: [54, 9], w: 1.8, stroke: 'ink' },
      { t: 'circle', c: [31, 57.6], r: 4.2, fill: 'accent' },
      { t: 'circle', c: [50, 57.6], r: 4.2, fill: 'accent' },
      { t: 'circle', c: [70, 57.6], r: 4.2, fill: 'accent' },
      { t: 'circle', c: [89, 57.6], r: 4.2, fill: 'accent' },
    ],
  },
  frigate: {
    name: 'Frigate',
    long: 'Guided-Missile Frigate',
    motion: 'sea',
    shapes: [
      { t: 'line', a: [11, 49], b: [2, 51], w: 2, stroke: 'glass' },
      { t: 'line', a: [13, 52], b: [5, 54], w: 1.6, stroke: 'glass' },
      { t: 'poly', fill: 'body', pts: [[14, 40], [92, 40], [111, 46], [98, 52], [26, 52], [14, 47]] },
      { t: 'poly', fill: 'shade', pts: [[14, 46], [26, 52], [98, 52], [104, 49.3], [20, 49.3]], noStroke: true },
      { t: 'poly', fill: 'body', pts: [[36, 40], [40, 27], [78, 27], [86, 40]] },
      { t: 'poly', fill: 'shade', pts: [[40, 27], [78, 27], [80, 31], [38, 31]], noStroke: true },
      { t: 'poly', fill: 'glass', pts: [[72, 31], [80, 31], [83, 37], [72, 37]] },
      { t: 'rect', x: 45, y: 20, w: 9, h: 8, rx: 1, fill: 'accent' },
      { t: 'line', a: [57, 27], b: [57, 11], w: 2.2, stroke: 'ink' },
      { t: 'rect', x: 48, y: 12, w: 18, h: 3, rx: 1.5, fill: 'accent' },
      { t: 'circle', c: [57, 10.5], r: 2.2, fill: 'glass' },
      { t: 'rect', x: 88, y: 34, w: 13, h: 3, rx: 1, fill: 'accent' },
      { t: 'rect', x: 86, y: 36, w: 6, h: 4, rx: 1, fill: 'shade' },
      { t: 'rect', x: 64, y: 37.5, w: 3.5, h: 3, fill: 'accent', noStroke: true },
      { t: 'rect', x: 69, y: 37.5, w: 3.5, h: 3, fill: 'accent', noStroke: true },
    ],
  },
  fighter: {
    name: 'Fighter',
    long: 'Multi-role Fighter',
    motion: 'air',
    shadow: { cx: 64, cy: 51, rx: 34, ry: 7 },
    shapes: [
      { t: 'poly', fill: 'flame', pts: [[17, 33.5], [2, 36], [17, 38.5]], noStroke: true, flame: true },
      { t: 'poly', fill: 'shade', pts: [[78, 31.5], [92, 23], [89, 31.5]] },
      { t: 'poly', fill: 'shade', pts: [[78, 40.5], [92, 49], [89, 40.5]] },
      { t: 'poly', fill: 'body', pts: [[58, 32], [38, 9], [51, 9], [90, 33.5]] },
      { t: 'poly', fill: 'body', pts: [[58, 40], [38, 63], [51, 63], [90, 38.5]] },
      { t: 'poly', fill: 'shade', pts: [[38, 9], [51, 9], [57, 15.5], [45, 15.5]], noStroke: true },
      { t: 'poly', fill: 'shade', pts: [[38, 63], [51, 63], [57, 56.5], [45, 56.5]], noStroke: true },
      { t: 'poly', fill: 'shade', pts: [[28, 32], [16, 22], [24, 32]] },
      { t: 'poly', fill: 'shade', pts: [[28, 40], [16, 50], [24, 40]] },
      { t: 'poly', fill: 'body', pts: [[16, 36], [34, 31.5], [86, 32], [111, 36], [86, 40], [34, 40.5]] },
      { t: 'poly', fill: 'shade', pts: [[98, 34.3], [111, 36], [98, 37.7]], noStroke: true },
      { t: 'rect', x: 12, y: 33, w: 6, h: 6, rx: 1.5, fill: 'accent' },
      { t: 'ellipse', c: [86, 36], rx: 7, ry: 3.2, fill: 'glass' },
    ],
  },
};

export const UNIT_IDS: UnitId[] = ['mbt', 'ifv', 'frigate', 'fighter'];
