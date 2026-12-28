import type { ReactElement, ReactNode } from 'react';

/**
 * Redline icon set — bespoke geometric glyphs drawn on a 24×24 grid for the
 * command-table UI. Every glyph is original: strokes inherit `currentColor`
 * (default 1.7 weight, round caps/joins) and only small accents use a solid
 * `currentColor` fill. Sizes are tuned to stay legible from 14px to 22px.
 */

export type IconName =
  // Tabs
  | 'command'
  | 'politics'
  | 'diplomacy'
  | 'war'
  | 'tokens'
  | 'crisis'
  // Resources / HUD
  | 'treasury'
  | 'debt'
  | 'debtRatio'
  | 'inflation'
  | 'stability'
  | 'warSupport'
  | 'pp'
  | 'policyRate'
  // Time / controls
  | 'calendar'
  | 'clock'
  | 'play'
  | 'pause'
  | 'stepDay'
  | 'stepWeek'
  | 'seed'
  | 'save'
  | 'export'
  | 'import'
  | 'refresh'
  // Map controls
  | 'zoomIn'
  | 'zoomOut'
  | 'reset'
  | 'layers'
  | 'sun'
  | 'dusk'
  | 'moon'
  | 'eye'
  | 'eyeOff'
  | 'gauge'
  | 'sliders'
  | 'fullscreen'
  | 'fullscreenExit'
  | 'compassNorth'
  | 'mapPin'
  | 'edit'
  | 'anchor'
  | 'plane'
  | 'tank'
  | 'radar'
  | 'factory'
  | 'oilDrop'
  | 'power'
  | 'road'
  | 'rail'
  | 'city'
  // Status
  | 'check'
  | 'close'
  | 'warning'
  | 'info'
  | 'lock'
  | 'chevronDown'
  | 'chevronRight'
  | 'arrowRight'
  | 'globe'
  | 'shield'
  | 'flame';

export interface IconProps {
  name: IconName;
  /** Rendered width and height in px. Defaults to 18. */
  size?: number;
  className?: string;
  /** When present the icon is exposed as `role="img"` with a `<title>`; otherwise it is `aria-hidden`. */
  title?: string;
  /** Stroke weight on the 24×24 grid. Defaults to 1.7. */
  strokeWidth?: number;
}

const DEFAULT_SIZE = 18;
const DEFAULT_STROKE = 1.7;

/** Solid accent dot (no stroke) used sparingly across the set. */
function Dot({ cx, cy, r = 1.15 }: { cx: number; cy: number; r?: number }): ReactElement {
  return <circle cx={cx} cy={cy} r={r} fill="currentColor" stroke="none" />;
}

const GLYPHS: Record<IconName, ReactNode> = {
  // ── Tabs ────────────────────────────────────────────────────────────────
  command: (
    <>
      <circle cx="12" cy="12" r="9.3" />
      <path d="M12 5 L13.6 10.4 L19 12 L13.6 13.6 L12 19 L10.4 13.6 L5 12 L10.4 10.4 Z" />
      <Dot cx={12} cy={12} r={1.1} />
    </>
  ),
  politics: (
    <>
      <path d="M3.6 8.8 L12 4 L20.4 8.8 Z" />
      <path d="M7 11.4 V19.4 M10.35 11.4 V19.4 M13.65 11.4 V19.4 M17 11.4 V19.4" />
      <path d="M3.8 19.4 H20.2" />
    </>
  ),
  diplomacy: (
    <>
      <circle cx="8.9" cy="12" r="6.1" />
      <circle cx="15.1" cy="12" r="6.1" />
      <Dot cx={12} cy={12} r={1.25} />
    </>
  ),
  war: (
    <>
      <path d="M12 3 L19 5.7 V11.4 C19 15.9 16 19.4 12 21 C8 19.4 5 15.9 5 11.4 V5.7 Z" />
      <path d="M8.9 10.6 L15.1 16.2 M15.1 10.6 L8.9 16.2" />
    </>
  ),
  tokens: (
    <>
      <path d="M12 3 L20 7.6 L12 12.2 L4 7.6 Z" fill="currentColor" fillOpacity={0.2} />
      <path d="M12 3 L20 7.6 V16.4 L12 21 L4 16.4 V7.6 Z" />
      <path d="M4 7.6 L12 12.2 L20 7.6 M12 12.2 V21" />
    </>
  ),
  crisis: (
    <>
      <path d="M7.6 17.4 V12.8 A4.4 4.4 0 0 1 16.4 12.8 V17.4" />
      <path d="M5 17.4 H19 M6.8 20.4 H17.2" />
      <path d="M12 4.6 V6.4 M4.4 7.6 L6 8.9 M19.6 7.6 L18 8.9 M2.4 12.6 H4.6 M19.4 12.6 H21.6" />
    </>
  ),

  // ── Resources / HUD ─────────────────────────────────────────────────────
  treasury: (
    <>
      <ellipse cx="12" cy="7" rx="7" ry="3" />
      <path d="M5 7 V17 C5 18.7 8.1 20 12 20 C15.9 20 19 18.7 19 17 V7" />
      <path d="M5 12 C5 13.7 8.1 15 12 15 C15.9 15 19 13.7 19 12" />
    </>
  ),
  debt: (
    <>
      <path d="M4 4.5 V19.5 H20.5" />
      <path d="M7.4 8.6 L11 11.8 L13.5 10.4 L18.6 15.4" />
      <path d="M18.6 15.4 H14.9 M18.6 15.4 V11.7" />
    </>
  ),
  debtRatio: (
    <>
      <path d="M12 4.2 V19.8 M8 19.8 H16" />
      <path d="M4.4 8 H19.6" />
      <path d="M4.4 8 L2.4 13 M4.4 8 L6.4 13 M2.4 13 A2 2 0 0 0 6.4 13" />
      <path d="M19.6 8 L17.6 13 M19.6 8 L21.6 13 M17.6 13 A2 2 0 0 0 21.6 13" />
    </>
  ),
  inflation: (
    <>
      <path d="M4 18.8 L9 13.4 L12.4 16 L19.4 8.2" />
      <path d="M19.4 8.2 H14.8 M19.4 8.2 V12.8" />
    </>
  ),
  stability: (
    <>
      <path d="M5.8 4.4 H18.2 M7.6 7.6 H16.4" />
      <path d="M9.3 7.6 V17.2 M14.7 7.6 V17.2" />
      <path d="M6 17.2 H18 M4.6 20.2 H19.4" />
    </>
  ),
  warSupport: (
    <>
      <path d="M6 3.6 V20.6" />
      <path d="M6 5 H18.6 L15.9 9.2 L18.6 13.4 H6 Z" fill="currentColor" fillOpacity={0.15} />
    </>
  ),
  pp: (
    <>
      <path
        d="M12 4.7 L13.4 8 L17 8.4 L14.3 10.8 L15.1 14.3 L12 12.5 L8.9 14.3 L9.7 10.8 L7 8.4 L10.6 8 Z"
        fill="currentColor"
        stroke="none"
      />
      <path d="M12 21.2 C8 21 4.6 18.4 3.6 14.4 M12 21.2 C16 21 19.4 18.4 20.4 14.4" />
    </>
  ),
  policyRate: (
    <>
      <circle cx="7.3" cy="7.3" r="2.7" />
      <circle cx="16.7" cy="16.7" r="2.7" />
      <path d="M18.6 5.4 L5.4 18.6" />
    </>
  ),

  // ── Time / controls ─────────────────────────────────────────────────────
  calendar: (
    <>
      <rect x="4" y="5.6" width="16" height="14.4" rx="2.2" />
      <path d="M8 3.4 V7.2 M16 3.4 V7.2 M4 10.4 H20" />
      <Dot cx={8.4} cy={14.6} r={1.05} />
      <Dot cx={12} cy={14.6} r={1.05} />
      <Dot cx={15.6} cy={14.6} r={1.05} />
    </>
  ),
  clock: (
    <>
      <circle cx="12" cy="12" r="8.8" />
      <path d="M12 7.2 V12 L15.5 14.1" />
    </>
  ),
  play: <path d="M8 5.2 L18.8 12 L8 18.8 Z" fill="currentColor" />,
  pause: (
    <>
      <rect x="6.4" y="5.2" width="3.6" height="13.6" rx="1.2" fill="currentColor" stroke="none" />
      <rect x="14" y="5.2" width="3.6" height="13.6" rx="1.2" fill="currentColor" stroke="none" />
    </>
  ),
  stepDay: (
    <>
      <path d="M6.2 5.6 L14.6 12 L6.2 18.4 Z" fill="currentColor" />
      <path d="M17.8 6.2 V17.8" strokeWidth={2} />
    </>
  ),
  stepWeek: <path d="M5.2 6.4 L11.2 12 L5.2 17.6 M12.8 6.4 L18.8 12 L12.8 17.6" />,
  seed: (
    <>
      <rect x="4" y="4" width="16" height="16" rx="3.4" />
      <Dot cx={8.4} cy={8.4} />
      <Dot cx={15.6} cy={8.4} />
      <Dot cx={12} cy={12} />
      <Dot cx={8.4} cy={15.6} />
      <Dot cx={15.6} cy={15.6} />
    </>
  ),
  save: (
    <>
      <path d="M5 4.5 H15.4 L19.5 8.6 V19.5 H5 Z" />
      <path d="M8.2 4.5 V8.8 H14 V4.5" />
      <path d="M8 19.5 V13.6 H16 V19.5" />
    </>
  ),
  export: (
    <>
      <path d="M5 13.6 V19.5 H19 V13.6" />
      <path d="M12 15.4 V4.6 M8 8.4 L12 4.6 L16 8.4" />
    </>
  ),
  import: (
    <>
      <path d="M5 13.6 V19.5 H19 V13.6" />
      <path d="M12 4.4 V14.8 M8 10.8 L12 14.8 L16 10.8" />
    </>
  ),
  refresh: (
    <>
      <path d="M18.9 16 A8 8 0 1 1 17.7 6.3" />
      <path d="M14.6 5.8 L17.7 6.3 L17.1 3.2" />
    </>
  ),

  // ── Map controls ────────────────────────────────────────────────────────
  zoomIn: (
    <>
      <circle cx="10.6" cy="10.6" r="6.4" />
      <path d="M15.4 15.4 L20.4 20.4" />
      <path d="M7.6 10.6 H13.6 M10.6 7.6 V13.6" />
    </>
  ),
  zoomOut: (
    <>
      <circle cx="10.6" cy="10.6" r="6.4" />
      <path d="M15.4 15.4 L20.4 20.4" />
      <path d="M7.6 10.6 H13.6" />
    </>
  ),
  reset: (
    <>
      <circle cx="12" cy="12" r="7.4" />
      <path d="M12 2.6 V6 M12 18 V21.4 M2.6 12 H6 M18 12 H21.4" />
      <Dot cx={12} cy={12} r={1.6} />
    </>
  ),
  layers: (
    <>
      <path d="M12 3.6 L20.8 8 L12 12.4 L3.2 8 Z" />
      <path d="M3.2 12 L12 16.4 L20.8 12" />
      <path d="M3.2 16 L12 20.4 L20.8 16" />
    </>
  ),
  sun: (
    <>
      <circle cx="12" cy="12" r="4.1" />
      <path d="M12 2.8 V5.2 M12 18.8 V21.2 M2.8 12 H5.2 M18.8 12 H21.2 M5.5 5.5 L7.2 7.2 M16.8 16.8 L18.5 18.5 M18.5 5.5 L16.8 7.2 M7.2 16.8 L5.5 18.5" />
    </>
  ),
  dusk: (
    <>
      <path d="M7.4 17.4 A4.6 4.6 0 0 1 16.6 17.4" />
      <path d="M3 17.4 H21 M6 20.6 H9.4 M14.6 20.6 H18" />
      <path d="M12 6.6 V9.8 M5.4 10.8 L7 12.4 M18.6 10.8 L17 12.4" />
    </>
  ),
  moon: <path d="M19.8 13.8 A8.5 8.5 0 1 1 12.05 3.5 A6.5 6.5 0 1 0 19.8 13.8 Z" />,
  eye: (
    <>
      <path d="M2.6 12 C5.6 7.2 9 5.2 12 5.2 C15 5.2 18.4 7.2 21.4 12 C18.4 16.8 15 18.8 12 18.8 C9 18.8 5.6 16.8 2.6 12 Z" />
      <circle cx="12" cy="12" r="3.1" />
      <Dot cx={12} cy={12} r={1.15} />
    </>
  ),
  eyeOff: (
    <>
      <path d="M2.6 12 C5.6 7.2 9 5.2 12 5.2 C15 5.2 18.4 7.2 21.4 12 C18.4 16.8 15 18.8 12 18.8 C9 18.8 5.6 16.8 2.6 12 Z" />
      <circle cx="12" cy="12" r="3.1" />
      <Dot cx={12} cy={12} r={1.15} />
      <path d="M4 4 L20 20" />
    </>
  ),
  gauge: (
    <>
      <path d="M4.9 17.7 A8.2 8.2 0 1 1 19.1 17.7" />
      <path d="M12 13.6 L16.6 7.9" />
      <Dot cx={12} cy={13.6} r={1.6} />
    </>
  ),
  sliders: (
    <>
      <path d="M4 6.6 H20 M4 12 H20 M4 17.4 H20" />
      <path d="M9 4.3 V8.9 M15.6 9.7 V14.3 M8.4 15.1 V19.7" />
    </>
  ),
  fullscreen: <path d="M4 9.2 V4 H9.2 M14.8 4 H20 V9.2 M20 14.8 V20 H14.8 M9.2 20 H4 V14.8" />,
  fullscreenExit: <path d="M9 4 V9 H4 M20 9 H15 V4 M15 20 V15 H20 M4 15 H9 V20" />,
  compassNorth: (
    <>
      <path d="M12 3.4 L18.2 20.2 L12 16.4 L5.8 20.2 Z" />
      <path d="M12 3.4 L18.2 20.2 L12 16.4 Z" fill="currentColor" />
    </>
  ),
  mapPin: (
    <>
      <path d="M12 21 C12 21 5.6 15 5.6 10 A6.4 6.4 0 0 1 18.4 10 C18.4 15 12 21 12 21 Z" />
      <circle cx="12" cy="10" r="2.3" />
    </>
  ),
  edit: (
    <>
      <path d="M4.5 19.5 L5.4 15.2 L15.8 4.8 L19.2 8.2 L8.8 18.6 Z" />
      <path d="M13.6 7 L17 10.4" />
    </>
  ),
  anchor: (
    <>
      <circle cx="12" cy="5.2" r="2.1" />
      <path d="M12 7.3 V20.4 M8.2 10.4 H15.8" />
      <path d="M3.8 13.6 C4.2 17.6 7.6 20.4 12 20.4 C16.4 20.4 19.8 17.6 20.2 13.6" />
      <path d="M2.5 15.6 L3.8 13.6 L6.1 14.3 M21.5 15.6 L20.2 13.6 L17.9 14.3" />
    </>
  ),
  plane: (
    <path
      d="M12 3 C12.8 4.2 13 5.8 13 8 L13 10.4 L20.5 15 V16.6 L13 14.2 V17.8 L15.4 19.6 V21 L12 20 L8.6 21 V19.6 L11 17.8 V14.2 L3.5 16.6 V15 L11 10.4 V8 C11 5.8 11.2 4.2 12 3 Z"
      fill="currentColor"
    />
  ),
  tank: (
    <>
      <rect x="3" y="14.8" width="18" height="5" rx="2.4" />
      <path d="M7.6 14.8 V13 C7.6 11.7 8.6 10.8 9.9 10.8 H13.3 C14.6 10.8 15.6 11.7 15.6 13 V14.8" />
      <path d="M15.6 12.4 H21.2" />
    </>
  ),
  radar: (
    <>
      <path d="M5 13.5 A5.5 5.5 0 0 1 10.5 19" />
      <path d="M5 9 A10 10 0 0 1 15 19" />
      <path d="M5 4.5 A14.5 14.5 0 0 1 19.5 19" />
      <path d="M5 19 L14.9 9.1" />
      <Dot cx={5} cy={19} r={1.2} />
      <Dot cx={12.4} cy={17} r={1.25} />
    </>
  ),
  factory: (
    <>
      <path d="M3 20.2 V9.8 L8.4 13.2 V9.8 L13.8 13.2 V7.4 H18.2 V20.2 Z" />
      <Dot cx={7} cy={17} r={1} />
      <Dot cx={11.2} cy={17} r={1} />
    </>
  ),
  oilDrop: (
    <>
      <path d="M12 3.2 C12 3.2 5.8 10 5.8 14.6 A6.2 6.2 0 0 0 18.2 14.6 C18.2 10 12 3.2 12 3.2 Z" />
      <path d="M9.2 14.9 A2.9 2.9 0 0 0 11.7 17.5" />
    </>
  ),
  power: <path d="M13.4 2.6 L5.6 13.2 H11.2 L10.6 21.4 L18.4 10.8 H12.8 Z" />,
  road: (
    <>
      <path d="M5.6 20.4 L10.4 3.6 M18.4 20.4 L13.6 3.6" />
      <path d="M12 4.8 V7 M12 10.2 V13.4 M12 16.6 V19.8" />
    </>
  ),
  rail: (
    <>
      <path d="M8 3.6 V20.8 M16 3.6 V20.8" />
      <path d="M4.4 7.4 H19.6 M4.4 12 H19.6 M4.4 16.6 H19.6" />
    </>
  ),
  city: (
    <>
      <path d="M3 20.6 V13.4 H6.6 V9.4 H10.4 V20.6" />
      <path d="M10.4 20.6 V5.6 H15.8 V20.6" />
      <path d="M15.8 20.6 V11.2 H21 V20.6" />
      <path d="M2.4 20.6 H21.6" />
      <Dot cx={13.1} cy={9.2} r={1} />
      <Dot cx={13.1} cy={12.4} r={1} />
      <Dot cx={8.5} cy={13.8} r={0.9} />
      <Dot cx={8.5} cy={17} r={0.9} />
    </>
  ),

  // ── Status ──────────────────────────────────────────────────────────────
  check: <path d="M4.8 12.8 L9.6 17.6 L19.2 6.8" />,
  close: <path d="M6 6 L18 18 M18 6 L6 18" />,
  warning: (
    <>
      <path d="M12 4.2 L20.8 19.6 H3.2 Z" />
      <path d="M12 9.6 V14.2" />
      <Dot cx={12} cy={17} r={1.05} />
    </>
  ),
  info: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 11 V16.4" />
      <Dot cx={12} cy={8} r={1.15} />
    </>
  ),
  lock: (
    <>
      <rect x="5" y="10.5" width="14" height="10" rx="2.2" />
      <path d="M8.2 10.5 V8 A3.8 3.8 0 0 1 15.8 8 V10.5" />
      <Dot cx={12} cy={15.2} r={1.3} />
      <path d="M12 15.2 V17.2" />
    </>
  ),
  chevronDown: <path d="M6 9.2 L12 15.2 L18 9.2" />,
  chevronRight: <path d="M9.2 6 L15.2 12 L9.2 18" />,
  arrowRight: <path d="M4.5 12 H19.5 M14 6.8 L19.5 12 L14 17.2" />,
  globe: (
    <>
      <circle cx="12" cy="12" r="9" />
      <ellipse cx="12" cy="12" rx="4" ry="9" />
      <path d="M3 12 H21" />
    </>
  ),
  shield: <path d="M12 3 L19 5.7 V11.4 C19 15.9 16 19.4 12 21 C8 19.4 5 15.9 5 11.4 V5.7 Z" />,
  flame: (
    <>
      <path d="M12.4 2.8 C12.9 6.2 17 8.6 17 13.8 C17 17.4 14.8 20.2 12 20.2 C9.2 20.2 7 17.6 7 14.2 C7 12 8.2 10.2 9.6 8.6 C9.8 10.2 10.5 10.9 11.3 11.3 C11.1 8.2 11.5 5.2 12.4 2.8 Z" />
      <path
        d="M12 19.4 C10.6 18.4 10.4 16.8 11 15.2 C11.5 16 12.3 16.4 12.7 17.2 C13.2 18 12.9 18.8 12 19.4 Z"
        fill="currentColor"
        stroke="none"
      />
    </>
  ),
};

/** Canonical, stable ordering of every icon name (tabs → HUD → time → map → status). */
export const ICON_NAMES: IconName[] = Object.keys(GLYPHS) as IconName[];

/**
 * Inline SVG icon. Decorative (`aria-hidden`) unless a `title` is supplied,
 * in which case it renders as `role="img"` with an accessible `<title>`.
 * Colour follows `currentColor`; weight and size are inherited from CSS if
 * not given explicitly.
 */
export function Icon({
  name,
  size = DEFAULT_SIZE,
  className,
  title,
  strokeWidth = DEFAULT_STROKE,
}: IconProps): ReactElement {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={strokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      role={title ? 'img' : undefined}
      aria-hidden={title ? undefined : true}
    >
      {title ? <title>{title}</title> : null}
      {GLYPHS[name]}
    </svg>
  );
}
