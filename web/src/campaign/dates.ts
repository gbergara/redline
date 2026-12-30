// Deterministic campaign date helpers: tick 0 is 2000-01-01 UTC (matches the engine calendar).
export const CAMPAIGN_EPOCH_UTC = Date.UTC(2000, 0, 1);
const DAY_MS = 86_400_000;

/** UTC days from 2000-01-01 to an ISO `YYYY-MM-DD` date (clamped at 0 for earlier dates). */
export function dayOffsetFromEpoch(iso: string): number {
  const ms = Date.parse(`${iso}T00:00:00Z`);
  if (!Number.isFinite(ms)) return 0;
  return Math.max(0, Math.round((ms - CAMPAIGN_EPOCH_UTC) / DAY_MS));
}
