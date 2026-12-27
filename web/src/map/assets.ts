// Static asset loading for the map renderer: vector JSON, terrain rasters, noise generation and
// the unit sprite atlas. Everything resolves relative to document.baseURI so the same build works
// at /redline/, /redline/latest/ and in the Vite dev server.

import { ImageSource, Texture } from 'pixi.js';
import type { DetailData, WorldData } from './types';

export function assetUrl(path: string): string {
  const base = import.meta.env.BASE_URL || './';
  return new URL(`${base}${path.replace(/^\/+/, '')}`, document.baseURI).href;
}

export async function fetchJson<T>(path: string): Promise<T> {
  const res = await fetch(assetUrl(path));
  if (!res.ok) throw new Error(`${path}: HTTP ${res.status}`);
  return (await res.json()) as T;
}

let worldPromise: Promise<WorldData> | null = null;
let detailPromise: Promise<DetailData> | null = null;

export function loadWorld(): Promise<WorldData> {
  if (!worldPromise) worldPromise = fetchJson<WorldData>('assets/map/world.json');
  return worldPromise;
}

export function loadDetail(): Promise<DetailData> {
  if (!detailPromise) detailPromise = fetchJson<DetailData>('assets/map/detail.json');
  return detailPromise;
}

export async function loadImage(path: string): Promise<HTMLImageElement> {
  const img = new Image();
  img.decoding = 'async';
  img.src = assetUrl(path);
  await img.decode();
  return img;
}

export interface TextureOptions {
  mipmaps?: boolean;
  nearest?: boolean;
  repeat?: boolean;
}

export async function textureFromAsset(path: string, opts: TextureOptions = {}): Promise<Texture> {
  const img = await loadImage(path);
  const source = new ImageSource({
    resource: img,
    autoGenerateMipmaps: opts.mipmaps ?? false,
    scaleMode: opts.nearest ? 'nearest' : 'linear',
    addressMode: opts.repeat ? 'repeat' : 'clamp-to-edge',
  });
  return new Texture({ source });
}

export function textureFromCanvas(canvas: HTMLCanvasElement, repeat = false): Texture {
  const source = new ImageSource({
    resource: canvas,
    scaleMode: 'linear',
    addressMode: repeat ? 'repeat' : 'clamp-to-edge',
    autoGenerateMipmaps: false,
  });
  return new Texture({ source });
}

/** Deterministic tileable value-noise texture (RGBA = 4 independent frequencies). */
export function makeNoiseCanvas(size = 256): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext('2d');
  if (!ctx) return canvas;
  const img = ctx.createImageData(size, size);
  const mk = (cells: number, seed: number) => {
    const lattice = new Float32Array(cells * cells);
    let s = seed >>> 0;
    for (let i = 0; i < lattice.length; i += 1) {
      s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
      lattice[i] = s / 4294967296;
    }
    const out = new Float32Array(size * size);
    const smooth = (t: number) => t * t * (3 - 2 * t);
    for (let y = 0; y < size; y += 1) {
      const fy = (y / size) * cells;
      const y0 = Math.floor(fy), ty = smooth(fy - y0);
      const y1 = (y0 + 1) % cells;
      for (let x = 0; x < size; x += 1) {
        const fx = (x / size) * cells;
        const x0 = Math.floor(fx), tx = smooth(fx - x0);
        const x1 = (x0 + 1) % cells;
        const a = lattice[(y0 % cells) * cells + (x0 % cells)];
        const b = lattice[(y0 % cells) * cells + (x1 % cells)];
        const c = lattice[y1 * cells + (x0 % cells)];
        const d = lattice[y1 * cells + (x1 % cells)];
        out[y * size + x] = a + (b - a) * tx + (c - a) * ty + (a - b - c + d) * tx * ty;
      }
    }
    return out;
  };
  // Channels: R low-frequency macro, G mid, B high, A very high detail.
  const ch = [mk(8, 1337), mk(16, 4242), mk(32, 9917), mk(64, 2718)];
  for (let i = 0; i < size * size; i += 1) {
    const o = i * 4;
    img.data[o] = Math.round(ch[0][i] * 255);
    img.data[o + 1] = Math.round(ch[1][i] * 255);
    img.data[o + 2] = Math.round(ch[2][i] * 255);
    img.data[o + 3] = Math.round(ch[3][i] * 255);
  }
  ctx.putImageData(img, 0, 0);
  return canvas;
}

export interface UnitAtlasMeta {
  cell: number;
  cols: number;
  rows: number;
  image: string;
  types: Record<string, { offset: number; dirs: number; label?: string }>;
}

export interface UnitAtlas {
  meta: UnitAtlasMeta;
  texture: Texture;
}

/** Loads web/public/assets/units/units.json + units.webp; null when the atlas is absent. */
export async function loadUnitAtlas(): Promise<UnitAtlas | null> {
  try {
    const res = await fetch(assetUrl('assets/units/units.json'));
    if (!res.ok) return null;
    const meta = (await res.json()) as UnitAtlasMeta;
    const texture = await textureFromAsset(`assets/units/${meta.image}`);
    return { meta, texture };
  } catch {
    return null;
  }
}
