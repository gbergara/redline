// Shared geography/layout and fill logic for the map shell (Pixi canvas layer and inline SVG
// overlay/fallback). Coordinates live in the 960×600 design space of the map stage.

import type { Projection } from '../sim/types';
import type { Palette } from '../tokens/tokens';

export interface Region {
  slot: number;
  tag: string;
  points: [number, number][];
  center: [number, number];
}

// Stylised twelve-nation theatre layout (clean-room shapes, not a geographic projection).
export const REGIONS: Region[] = [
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

export const MAP_WIDTH = 960;
export const MAP_HEIGHT = 600;

export type FillMode = 'bloc' | 'debtRatio' | 'stability';

export const PALETTE_HEX: Record<Palette, string> = {
  amber: '#e6a84a',
  teal: '#49b0a3',
  crimson: '#e35863',
};

export const NEUTRAL = '#b7c0c7';

export function blocPalette(projection: Projection, slot: number): Palette | null {
  const inBloc = (tag: string) =>
    projection.blocs.some((b) => b.tag === tag && b.members.includes(slot));
  if (inBloc('EU')) return 'amber';
  if (inBloc('NATO')) return 'teal';
  if (inBloc('BRICS')) return 'crimson';
  return null;
}

export function fillFor(mode: FillMode, projection: Projection, slot: number): string {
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

export function regionOf(slot: number): Region | undefined {
  return REGIONS.find((r) => r.slot === slot);
}

/** Even-odd point-in-polygon test in map design space (used for canvas hit testing). */
export function pointInRegion(region: Region, x: number, y: number): boolean {
  let inside = false;
  const pts = region.points;
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i, i += 1) {
    const [xi, yi] = pts[i];
    const [xj, yj] = pts[j];
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) {
      inside = !inside;
    }
  }
  return inside;
}
