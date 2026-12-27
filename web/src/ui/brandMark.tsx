import type { ReactElement } from 'react';

export interface BrandMarkProps {
  /** Rendered width and height in px. Designed for 24–32px. */
  size?: number;
  className?: string;
  /** Optional accessible label. Without it the mark is decorative (`aria-hidden`). */
  title?: string;
  /** Crimson used for the "red line" accent. Defaults to the Redline brand red. */
  accent?: string;
}

/** Default "red line" crimson — bright enough to read on graphite surfaces. */
const BRAND_RED = '#e5484d';

/**
 * Redline logomark — an original reticle ("target") built from four quadrant
 * arcs with cardinal gaps, a broken horizon bar and a solid hub, with a
 * crimson line running straight through the north–south axis. The structure
 * is drawn in `currentColor` so it sits on any dark command-table surface;
 * the crimson accent stays fixed so the "red line" always reads as the brand
 * note. Pass `accent` to override it (e.g. for single-colour reproduction).
 */
export function BrandMark({
  size = 28,
  className,
  title,
  accent = BRAND_RED,
}: BrandMarkProps): ReactElement {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 32 32"
      fill="none"
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      role={title ? 'img' : undefined}
      aria-hidden={title ? undefined : true}
    >
      {title ? <title>{title}</title> : null}
      {/* Reticle ring — four quadrant arcs with cardinal gaps. */}
      <g stroke="currentColor" strokeWidth={2.4}>
        <path d="M17.75 4.94 A11.2 11.2 0 0 1 27.06 14.25" />
        <path d="M27.06 17.75 A11.2 11.2 0 0 1 17.75 27.06" />
        <path d="M14.25 27.06 A11.2 11.2 0 0 1 4.94 17.75" />
        <path d="M4.94 14.25 A11.2 11.2 0 0 1 14.25 4.94" />
        {/* Broken horizon bar flanking the hub. */}
        <path d="M7.6 16 H12.2 M19.8 16 H24.4" />
      </g>
      {/* The red line. */}
      <path d="M16 2.4 V29.6" stroke={accent} strokeWidth={2.8} />
      {/* Locked-on hub sits over the crossing. */}
      <circle cx="16" cy="16" r="3.2" fill="currentColor" />
    </svg>
  );
}
