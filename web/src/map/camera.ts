// Camera maths for the map viewport: cursor-anchored zoom, clamped pan, semantic zoom bands.

import {
  MAP_HEIGHT,
  MAP_WIDTH,
  fitScaleFor,
  semanticFor,
  type CameraState,
  type CameraView,
  type SemanticLevel,
} from './types';

export const MIN_ZOOM = 1;
export const MAX_ZOOM = 22;

export interface Viewport {
  width: number;
  height: number;
}

export function clampZoom(zoom: number): number {
  return Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, zoom));
}

/** Clamp a camera centre so the viewport never leaves the map frame. */
export function clampCamera(cam: CameraState, vp: Viewport): CameraState {
  const zoom = clampZoom(cam.zoom);
  const fit = fitScaleFor(vp.width, vp.height);
  const scale = fit * zoom;
  const halfW = vp.width / (2 * scale);
  const halfH = vp.height / (2 * scale);
  const x = halfW * 2 >= MAP_WIDTH ? MAP_WIDTH / 2 : Math.max(halfW, Math.min(MAP_WIDTH - halfW, cam.x));
  const y = halfH * 2 >= MAP_HEIGHT ? MAP_HEIGHT / 2 : Math.max(halfH, Math.min(MAP_HEIGHT - halfH, cam.y));
  return { x, y, zoom };
}

export function toView(cam: CameraState, vp: Viewport): CameraView {
  const fit = fitScaleFor(vp.width, vp.height);
  const scale = fit * cam.zoom;
  const halfW = vp.width / (2 * scale);
  const halfH = vp.height / (2 * scale);
  return {
    x: cam.x,
    y: cam.y,
    zoom: cam.zoom,
    scale,
    semantic: semanticFor(cam.zoom),
    minX: cam.x - halfW,
    minY: cam.y - halfH,
    maxX: cam.x + halfW,
    maxY: cam.y + halfH,
  };
}

export function worldToScreen(view: CameraView, vp: Viewport, x: number, y: number): [number, number] {
  return [(x - view.x) * view.scale + vp.width / 2, (y - view.y) * view.scale + vp.height / 2];
}

export function screenToWorld(view: CameraView, vp: Viewport, sx: number, sy: number): [number, number] {
  return [(sx - vp.width / 2) / view.scale + view.x, (sy - vp.height / 2) / view.scale + view.y];
}

/** Zoom keeping the map point under (sx, sy) pinned to that screen position. */
export function zoomAround(cam: CameraState, vp: Viewport, sx: number, sy: number, nextZoom: number): CameraState {
  const zoom = clampZoom(nextZoom);
  const before = toView(cam, vp);
  const [wx, wy] = screenToWorld(before, vp, sx, sy);
  const fit = fitScaleFor(vp.width, vp.height);
  const scale = fit * zoom;
  const nx = wx - (sx - vp.width / 2) / scale;
  const ny = wy - (sy - vp.height / 2) / scale;
  return clampCamera({ x: nx, y: ny, zoom }, vp);
}

export function levelIndex(level: SemanticLevel): number {
  return level === 'global' ? 0 : level === 'regional' ? 1 : level === 'operational' ? 2 : 3;
}

export function formatZoom(zoom: number): string {
  return `${Math.round(zoom * 100)}%`;
}

export function formatLatLon(proj: { scale: number; offsetX: number; offsetY: number }, x: number, y: number): [number, number] {
  // Inverse Equal Earth projection in the fitted map frame.
  const A1 = 1.340264, A2 = -0.081106, A3 = 0.000893, A4 = 0.003796;
  const RAD = Math.PI / 180;
  const rawX = (x - proj.offsetX) / proj.scale;
  const rawY = ((MAP_HEIGHT - y) - proj.offsetY) / proj.scale;
  let theta = rawY;
  for (let i = 0; i < 10; i += 1) {
    const t2 = theta * theta;
    const f = theta * (A1 + A2 * t2 + A3 * t2 * t2 + A4 * t2 * t2 * t2) - rawY;
    const fp = A1 + 3 * A2 * t2 + 7 * A3 * t2 * t2 + 9 * A4 * t2 * t2 * t2;
    theta -= f / fp;
  }
  const t2 = theta * theta;
  const denom = A1 + 3 * A2 * t2 + 7 * A3 * t2 * t2 + 9 * A4 * t2 * t2 * t2;
  const lat = Math.asin(Math.max(-1, Math.min(1, (Math.sin(theta) * 2) / Math.sqrt(3)))) / RAD;
  const lon = (rawX * 3 * denom) / (2 * Math.sqrt(3) * Math.cos(theta)) / RAD;
  return [lat, lon];
}
