// Shared data + camera types for the Redline map engine (PixiJS 8 renderer and React shell).

export type MapMode = 'political' | 'bloc' | 'debtRatio' | 'stability' | 'terrain';
export type Atmosphere = 'day' | 'dusk' | 'night';
export type Quality = 'auto' | 'low' | 'medium' | 'high' | 'ultra';
export type QualityTier = 'softwareLite' | 'integrated' | 'desktop' | 'ultra';
export type SemanticLevel = 'global' | 'regional' | 'operational' | 'close';
export type MapEngine = 'loading' | 'pixi' | 'svg';

export const MAP_WIDTH = 2048;
export const MAP_HEIGHT = 1024;

export interface WorldCountry {
  /** polity id 1..N, raster index in polity.png */
  i: number;
  /** ISO-like tag (matches Redline pack tags where present) */
  t: string;
  /** playable slot 0..11, or -1 */
  s: number;
  /** display name (English) */
  n: string;
  /** Spanish display name from Natural Earth */
  es: string;
  /** label anchor in decipixels */
  l: [number, number];
  /** bbox in decipixels [minx,miny,maxx,maxy] */
  b: [number, number, number, number];
  /** approximate area in map px² */
  a: number;
  /** population estimate */
  p: number;
  /** GDP in millions USD */
  g: number;
  continent: string;
  subregion: string;
  economy: string;
  income: string;
  /** Natural Earth map colors [m7, m9, m13] */
  m: [number, number, number];
  /** rings in decipixels (x0,y0,x1,y1,...); even-odd fills */
  poly: number[][];
}

export interface WorldData {
  width: number;
  height: number;
  projection: string;
  margin: number;
  proj: { scale: number; offsetX: number; offsetY: number; minX: number; maxX: number; minY: number; maxY: number };
  playable: string[];
  tagsInPack: number;
  countries: WorldCountry[];
}

export interface Admin1Area { t: string; r: number[][] }
export interface River { n: string; r: number; l: number[][] }
export interface Lake { n: string; r: number; p: number[][] }
export interface UrbanArea { a: number; c: [number, number]; p: number[] }
export interface City { n: string; x: number; y: number; p: number; cap: number; wc: number; meg: number; cc: string; r: number; lr: number }
export interface Airport { n: string; x: number; y: number; i: string; m: number; r: number }
export interface Port { n: string; x: number; y: number; r: number }
export interface SeaLabel { n: string; x: number; y: number; a: number; r: number }
export interface Route { r: number; p: number[] }

export interface TerrainLabel { n: string; x: number; y: number; k: 'range' | 'desert' | 'forest' | 'plain' | 'plateau' }

export interface DetailData {
  admin1: Admin1Area[];
  rivers: River[];
  lakes: Lake[];
  urban: UrbanArea[];
  cities: City[];
  airports: Airport[];
  ports: Port[];
  seas: SeaLabel[];
  roads: Route[];
}

export interface CameraState {
  /** map design px at viewport centre */
  x: number;
  y: number;
  /** multiplier over fit (1 = whole world) */
  zoom: number;
}

export interface CameraView {
  x: number;
  y: number;
  zoom: number;
  /** screen px per map design px */
  scale: number;
  semantic: SemanticLevel;
  /** visible map bounds in design px */
  minX: number;
  minY: number;
  maxX: number;
  maxY: number;
}

export interface MapDiagnostics {
  fps: number;
  frameMs: number;
  frameMsP95: number;
  zoom: number;
  semantic: SemanticLevel;
  quality: Quality;
  tier: QualityTier;
  uniform: number;
  autoDetected: boolean;
  gpu: string;
  backend: string;
  labels: number;
  units: number;
  drawCalls: number;
  textures: number;
  resolution: number;
  labelUpdateMs: number;
}

export interface MapTierInfo {
  quality: Quality;
  tier: QualityTier;
  uniform: number;
  resolution: number;
  autoDetected: boolean;
  gpu: string;
}

export function fitScaleFor(width: number, height: number): number {
  return Math.min(width / MAP_WIDTH, height / MAP_HEIGHT);
}

export function semanticFor(zoom: number): SemanticLevel {
  if (zoom < 1.75) return 'global';
  if (zoom < 4.0) return 'regional';
  if (zoom < 8.5) return 'operational';
  return 'close';
}

export interface MapPointerInfo {
  mapX: number;
  mapY: number;
  screenX: number;
  screenY: number;
  country: WorldCountry | null;
  unit: { type: 'unit' | 'army'; id: string } | null;
  battle: boolean;
}
