// PixiJS v8 canvas layer for the map stage. Lazily imported by the parent so the Pixi runtime
// stays out of the initial bundle. Geometry, fills and hit testing live in mapData.ts; the parent
// SVG overlay owns accessibility and pointer interaction for assistive tech.

import { useEffect, useRef, useState } from 'react';
import { Application, Container, Graphics, Text } from 'pixi.js';
import { MAP_HEIGHT, MAP_WIDTH, REGIONS, fillFor, pointInRegion } from './mapData';
import type { FillMode, Region } from './mapData';
import type { Projection } from '../sim/types';

export interface PixiMapProps {
  projection: Projection;
  selected: number;
  mode: FillMode;
  ariaLabel: string;
  onSelect: (slot: number) => void;
  onHover?: (slot: number | null) => void;
  onReady?: () => void;
  onFallback?: (reason: string) => void;
}

const INK_OUTLINE = 0x0b1016;
const INK_OUTLINE_WIDTH = 2.2;
const SELECTED_OUTLINE = 0xffffff;
const SELECTED_OUTLINE_WIDTH = 4;
const HOVER_OUTLINE = 0xe8f1f8;
const HOVER_OUTLINE_WIDTH = 3;
const HOST_BACKGROUND = 0x102028;

function regionAt(region: Region, x: number, y: number): boolean {
  return pointInRegion(region, x, y);
}

function slotAtPoint(x: number, y: number): number | null {
  for (const region of REGIONS) {
    if (regionAt(region, x, y)) return region.slot;
  }
  return null;
}

function eventSlot(canvas: HTMLCanvasElement, ev: PointerEvent): number | null {
  const rect = canvas.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return null;
  const x = ((ev.clientX - rect.left) / rect.width) * MAP_WIDTH;
  const y = ((ev.clientY - rect.top) / rect.height) * MAP_HEIGHT;
  return slotAtPoint(x, y);
}

function failureReason(err: unknown): string {
  if (err instanceof Error && err.message) return err.message;
  if (typeof err === 'string' && err) return err;
  return 'WebGL unavailable';
}

function clearLayer(layer: Container): void {
  while (layer.children.length > 0) {
    const child = layer.children[layer.children.length - 1];
    layer.removeChild(child);
    if (child instanceof Text) {
      child.destroy({ texture: true, textureSource: true });
    } else if (child instanceof Graphics) {
      child.destroy();
    } else {
      child.destroy({ children: true });
    }
  }
}

function drawScene(
  layer: Container | null,
  projection: Projection,
  mode: FillMode,
  selected: number,
  hover: number | null,
): void {
  if (!layer) return;
  clearLayer(layer);

  for (const region of REGIONS) {
    const coords: number[] = [];
    for (const [x, y] of region.points) {
      coords.push(x, y);
    }

    const shape = new Graphics();
    shape.poly(coords, true);
    shape.fill({ color: fillFor(mode, projection, region.slot) });
    shape.stroke({
      width: INK_OUTLINE_WIDTH,
      color: INK_OUTLINE,
      alignment: 0.5,
      join: 'round',
    });

    if (hover !== null && hover === region.slot) {
      shape.poly(coords, true);
      shape.stroke({
        width: HOVER_OUTLINE_WIDTH,
        color: HOVER_OUTLINE,
        alignment: 0.5,
        join: 'round',
      });
    }
    if (selected === region.slot) {
      shape.poly(coords, true);
      shape.stroke({
        width: SELECTED_OUTLINE_WIDTH,
        color: SELECTED_OUTLINE,
        alignment: 0.5,
        join: 'round',
      });
    }
    layer.addChild(shape);

    const label = new Text({
      text: region.tag,
      style: {
        fontFamily: 'sans-serif',
        fontSize: 17,
        fontWeight: '800',
        fill: INK_OUTLINE,
      },
    });
    label.anchor.set(0.5);
    label.position.set(region.center[0], region.center[1]);
    layer.addChild(label);
  }
}

export default function PixiMap(props: PixiMapProps) {
  const { projection, selected, mode } = props;
  const hostRef = useRef<HTMLDivElement | null>(null);
  const appRef = useRef<Application | null>(null);
  const layerRef = useRef<Container | null>(null);
  const hoverRef = useRef<number | null>(null);
  const propsRef = useRef<PixiMapProps>(props);
  const [hover, setHover] = useState<number | null>(null);

  propsRef.current = props;

  // Mount Pixi once; the host div stays put across redraws.
  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;

    let alive = true;
    let initialized = false;
    let attached = false;
    const app = new Application();
    const layer = new Container();

    const handlePointerDown = (ev: PointerEvent) => {
      const canvas = ev.currentTarget as HTMLCanvasElement;
      const slot = eventSlot(canvas, ev);
      if (slot !== null) propsRef.current.onSelect(slot);
    };

    const handlePointerMove = (ev: PointerEvent) => {
      const canvas = ev.currentTarget as HTMLCanvasElement;
      const slot = eventSlot(canvas, ev);
      if (hoverRef.current !== slot) {
        hoverRef.current = slot;
        setHover(slot);
      }
      canvas.style.cursor = slot !== null ? 'pointer' : 'default';
      propsRef.current.onHover?.(slot);
    };

    const handlePointerLeave = () => {
      if (hoverRef.current !== null) {
        hoverRef.current = null;
        setHover(null);
      }
      if (appRef.current === app) {
        const current = app.canvas as HTMLCanvasElement;
        current.style.cursor = 'default';
      }
      propsRef.current.onHover?.(null);
    };

    // A lost WebGL context (tab pressure, GPU reset) falls back to the inline SVG map.
    const handleContextLost = (ev: Event) => {
      ev.preventDefault();
      if (alive) propsRef.current.onFallback?.('webgl-context-lost');
    };

    const setup = async () => {
      try {
        await app.init({
          width: MAP_WIDTH,
          height: MAP_HEIGHT,
          background: HOST_BACKGROUND,
          antialias: true,
          autoDensity: true,
          resolution: window.devicePixelRatio || 1,
          preference: 'webgl',
        });
        initialized = true;
      } catch (err) {
        if (alive) propsRef.current.onFallback?.(failureReason(err));
        try {
          app.destroy({ removeView: true }, { children: true });
        } catch {
          // Renderer never came up; nothing to clean up.
        }
        return;
      }

      if (!alive) {
        try {
          app.destroy({ removeView: true }, { children: true });
        } catch {
          // Ignore teardown errors after an unmount race.
        }
        return;
      }

      const canvas = app.canvas as HTMLCanvasElement;
      canvas.style.display = 'block';
      canvas.style.width = '100%';
      canvas.style.height = '100%';
      canvas.setAttribute('aria-hidden', 'true');
      canvas.setAttribute('focusable', 'false');
      canvas.tabIndex = -1;

      app.stage.addChild(layer);
      host.appendChild(canvas);
      layerRef.current = layer;
      appRef.current = app;
      attached = true;

      canvas.addEventListener('pointerdown', handlePointerDown);
      canvas.addEventListener('pointermove', handlePointerMove);
      canvas.addEventListener('pointerleave', handlePointerLeave);
      canvas.addEventListener('webglcontextlost', handleContextLost, false);

      const latest = propsRef.current;
      drawScene(layer, latest.projection, latest.mode, latest.selected, hoverRef.current);
      latest.onReady?.();
    };

    void setup();

    return () => {
      alive = false;
      if (attached) {
        const canvas = app.canvas as HTMLCanvasElement;
        canvas.removeEventListener('pointerdown', handlePointerDown);
        canvas.removeEventListener('pointermove', handlePointerMove);
        canvas.removeEventListener('pointerleave', handlePointerLeave);
        canvas.removeEventListener('webglcontextlost', handleContextLost);
        attached = false;
      }
      if (appRef.current === app) {
        appRef.current = null;
        layerRef.current = null;
      }
      if (initialized) {
        try {
          app.destroy({ removeView: true }, { children: true });
        } catch {
          // Ignore teardown errors; the canvas is already detached.
        }
      }
    };
  }, []);

  // Redraw when the visual inputs change (no Pixi re-init).
  useEffect(() => {
    drawScene(layerRef.current, projection, mode, selected, hover);
  }, [projection, mode, selected, hover]);

  return (
    <div
      ref={hostRef}
      data-testid="pixi-map"
      style={{ width: '100%', height: '100%' }}
    />
  );
}
