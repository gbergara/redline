// Geographic helpers for the campaign layer: playable power roster, capital/sea design
// coordinates, path sampling and route length/ETA maths. All coordinates are in the map design
// space (2048x1024, Equal Earth fitted frame) shared with the PixiJS renderer.

import { MAP_HEIGHT } from '../map/types';
import type { WorldData } from '../map/types';

export const PLAYABLE_TAGS = ['USA', 'CHN', 'RUS', 'DEU', 'JPN', 'GBR', 'FRA', 'IND', 'BRA', 'TUR', 'POL', 'ZAF'] as const;
export type PlayableTag = (typeof PLAYABLE_TAGS)[number];

export const TAG_META: Record<string, { nameKey: string; code: string; capitalNameKey: string; armyNameKey: string }> = {
  USA: { nameKey: 'country.USA', code: 'USA', capitalNameKey: 'capital.USA', armyNameKey: 'army.USA' },
  CHN: { nameKey: 'country.CHN', code: 'CHN', capitalNameKey: 'capital.CHN', armyNameKey: 'army.CHN' },
  RUS: { nameKey: 'country.RUS', code: 'RUS', capitalNameKey: 'capital.RUS', armyNameKey: 'army.RUS' },
  DEU: { nameKey: 'country.DEU', code: 'DEU', capitalNameKey: 'capital.DEU', armyNameKey: 'army.DEU' },
  JPN: { nameKey: 'country.JPN', code: 'JPN', capitalNameKey: 'capital.JPN', armyNameKey: 'army.JPN' },
  GBR: { nameKey: 'country.GBR', code: 'GBR', capitalNameKey: 'capital.GBR', armyNameKey: 'army.GBR' },
  FRA: { nameKey: 'country.FRA', code: 'FRA', capitalNameKey: 'capital.FRA', armyNameKey: 'army.FRA' },
  IND: { nameKey: 'country.IND', code: 'IND', capitalNameKey: 'capital.IND', armyNameKey: 'army.IND' },
  BRA: { nameKey: 'country.BRA', code: 'BRA', capitalNameKey: 'capital.BRA', armyNameKey: 'army.BRA' },
  TUR: { nameKey: 'country.TUR', code: 'TUR', capitalNameKey: 'capital.TUR', armyNameKey: 'army.TUR' },
  POL: { nameKey: 'country.POL', code: 'POL', capitalNameKey: 'capital.POL', armyNameKey: 'army.POL' },
  ZAF: { nameKey: 'country.ZAF', code: 'ZAF', capitalNameKey: 'capital.ZAF', armyNameKey: 'army.ZAF' },
};

/** Capital-city map design coordinates (verified against world.json projection). */
export const CAPITALS: Record<string, [number, number]> = {
  USA: [630.6, 272.3],
  CHN: [1602.7, 265.7],
  RUS: [1185.6, 169.2],
  DEU: [1080.3, 187.4],
  JPN: [1737.3, 293.9],
  GBR: [1018.6, 193.3],
  FRA: [1030.3, 209.0],
  IND: [1430.3, 343.3],
  BRA: [753.1, 676.2],
  TUR: [1183.9, 265.5],
  POL: [1115.2, 189.0],
  ZAF: [1171.1, 749.3],
};

/** Naval picket anchors in adjacent seas (design coordinates). */
export const NAVAL_ANCHORS: Partial<Record<string, [number, number]>> = {
  USA: [660.1, 291.8],
  CHN: [1675.3, 333.4],
  RUS: [1102.9, 160.3],
  DEU: [1046.0, 173.4],
  JPN: [1761.1, 305.5],
  GBR: [1010.5, 162.5],
  FRA: [995.4, 220.3],
  IND: [1401.5, 427.9],
  BRA: [821.4, 707.4],
  TUR: [1179.2, 298.6],
  POL: [1101.4, 171.2],
  ZAF: [1097.5, 800.7],
};

/** RUS–POL front anchor (nearest shared border point near Kaliningrad). */
export const RUS_POL_FRONT_ANCHOR: [number, number] = [1107.0, 176.4];

export const ARMY_HOME: Record<string, [number, number]> = {
  RUS: [1107.0, 176.4],
  POL: [1107.0, 176.4],
};

export function dist(ax: number, ay: number, bx: number, by: number): number {
  return Math.hypot(bx - ax, by - ay);
}

export function forwardProject(world: WorldData, lon: number, lat: number): [number, number] {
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
  return [px * world.proj.scale + world.proj.offsetX, MAP_HEIGHT - (py * world.proj.scale + world.proj.offsetY)];
}

/** Quadratic curved route (slight bow) as flat [x,y,...] design coords. */
export function makeRoute(fromX: number, fromY: number, toX: number, toY: number, bow = 0.12, segments = 18): number[] {
  const mx = (fromX + toX) / 2;
  const my = (fromY + toY) / 2;
  const dx = toX - fromX;
  const dy = toY - fromY;
  const nx = -dy;
  const ny = dx;
  const cx = mx + nx * bow;
  const cy = my + ny * bow;
  const out: number[] = [];
  for (let i = 0; i <= segments; i += 1) {
    const t = i / segments;
    const u = 1 - t;
    out.push(u * u * fromX + 2 * u * t * cx + t * t * toX, u * u * fromY + 2 * u * t * cy + t * t * toY);
  }
  return out;
}

export function routeLength(path: number[]): number {
  let len = 0;
  for (let i = 2; i < path.length; i += 2) {
    len += Math.hypot(path[i] - path[i - 2], path[i + 1] - path[i - 1]);
  }
  return len;
}

/** Position and heading along a flat path at fraction 0..1. */
export function pointAlong(path: number[], fraction: number): { x: number; y: number; heading: number } {
  if (path.length < 4) return { x: path[0] ?? 0, y: path[1] ?? 0, heading: 0 };
  const total = routeLength(path);
  const want = Math.max(0, Math.min(1, fraction)) * total;
  let acc = 0;
  for (let i = 2; i < path.length; i += 2) {
    const x0 = path[i - 2], y0 = path[i - 1], x1 = path[i], y1 = path[i + 1];
    const seg = Math.hypot(x1 - x0, y1 - y0);
    if (acc + seg >= want || i === path.length - 2) {
      const t = seg > 0 ? Math.min(1, (want - acc) / seg) : 0;
      return { x: x0 + (x1 - x0) * t, y: y0 + (y1 - y0) * t, heading: Math.atan2(y1 - y0, x1 - x0) };
    }
    acc += seg;
  }
  return { x: path[path.length - 2], y: path[path.length - 1], heading: 0 };
}

export function pointInPolygons(poly: number[][], x: number, y: number): boolean {
  let inside = false;
  for (const ring of poly) {
    const n = ring.length / 2;
    for (let i = 0, j = n - 1; i < n; j = i, i += 1) {
      const xi = ring[i * 2] / 10, yi = ring[i * 2 + 1] / 10;
      const xj = ring[j * 2] / 10, yj = ring[j * 2 + 1] / 10;
      if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside;
    }
  }
  return inside;
}

export function hash01(seed: string): number {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i += 1) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  h ^= h >>> 15;
  h = Math.imul(h, 2246822507);
  h ^= h >>> 13;
  return (h >>> 0) / 4294967295;
}
