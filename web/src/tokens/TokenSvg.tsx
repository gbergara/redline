import type { ReactNode } from 'react';
import {
  INK,
  PALETTES,
  TOKENS,
  colorOf,
  type Palette,
  type PaletteColors,
  type TokenShape,
  type UnitId,
} from './tokens';

const STROKE = 2.2;

function shapeNode(shape: TokenShape, pal: PaletteColors, key: number): ReactNode {
  if (shape.t === 'line') {
    return (
      <line
        key={key}
        x1={shape.a[0]}
        y1={shape.a[1]}
        x2={shape.b[0]}
        y2={shape.b[1]}
        stroke={colorOf(shape.stroke, pal)}
        strokeWidth={shape.w}
        strokeLinecap="round"
      />
    );
  }
  const fill = colorOf(shape.fill, pal);
  const stroke = shape.noStroke ? 'none' : INK;
  const common = {
    fill,
    stroke,
    strokeWidth: shape.noStroke ? 0 : STROKE,
    strokeLinejoin: 'round' as const,
    strokeLinecap: 'round' as const,
  };
  switch (shape.t) {
    case 'poly':
      return (
        <polygon
          key={key}
          className={shape.flame ? 'tok-flame' : undefined}
          points={shape.pts.map((p) => p.join(',')).join(' ')}
          {...common}
        />
      );
    case 'circle':
      return <circle key={key} cx={shape.c[0]} cy={shape.c[1]} r={shape.r} {...common} />;
    case 'ellipse':
      return <ellipse key={key} cx={shape.c[0]} cy={shape.c[1]} rx={shape.rx} ry={shape.ry} {...common} />;
    case 'rect':
    case 'rr':
      return (
        <rect
          key={key}
          x={shape.x}
          y={shape.y}
          width={shape.w}
          height={shape.h}
          rx={shape.rx ?? shape.r ?? 0}
          {...common}
        />
      );
    default:
      return null;
  }
}

/** Draw one silhouette centred on (0,0) in token space, for embedding inside another SVG. */
export function TokenGroup(props: {
  id: UnitId;
  palette: Palette;
  motion?: boolean;
  x?: number;
  y?: number;
  scale?: number;
}) {
  const { id, palette, motion = true, x = 0, y = 0, scale = 1 } = props;
  const t = TOKENS[id];
  const pal = PALETTES[palette];
  const transform = `translate(${x} ${y}) scale(${scale}) translate(-60 -36)`;
  return (
    <g transform={transform}>
      {t.shadow && (
        <ellipse cx={t.shadow.cx} cy={t.shadow.cy} rx={t.shadow.rx} ry={t.shadow.ry} fill="#000" opacity={0.3} />
      )}
      <g className={motion ? `tok-motion tok-${t.motion}` : undefined}>
        {t.shapes.map((shape, i) => shapeNode(shape, pal, i))}
      </g>
    </g>
  );
}

export function TokenSvg(props: {
  id: UnitId;
  palette: Palette;
  size: number;
  motion?: boolean;
  label?: string;
  className?: string;
}) {
  const { id, palette, size, motion = true, label, className } = props;
  const t = TOKENS[id];
  const height = (size * 72) / 120;
  return (
    <svg
      viewBox="0 0 120 72"
      width={size}
      height={height}
      className={className}
      role="img"
      aria-label={label ?? t.name}
      data-unit={id}
      data-palette={palette}
    >
      <TokenGroup id={id} palette={palette} motion={motion} />
    </svg>
  );
}
