// Web Locks single-writer lease: one tab holds `redline-save`; other tabs become read-only
// and refuse save writes. If the Web Locks API is missing (very old browser) the tab proceeds
// as writer, matching the storage best-effort policy.

export interface SaveLease {
  held: boolean;
  release: () => void;
}

export const SAVE_LEASE_NAME = 'redline-save';

export function requestSaveLease(): Promise<SaveLease> {
  if (!navigator.locks?.request) {
    return Promise.resolve({ held: true, release: () => {} });
  }
  return new Promise((resolve) => {
    let settled = false;
    let releaseLock: (() => void) | null = null;
    const finish = (lease: SaveLease) => {
      if (settled) return;
      settled = true;
      resolve(lease);
    };
    navigator.locks
      .request(
        SAVE_LEASE_NAME,
        { mode: 'exclusive', ifAvailable: true },
        (lock) => {
          if (!lock) {
            finish({ held: false, release: () => {} });
            return Promise.resolve();
          }
          finish({
            held: true,
            release: () => releaseLock?.(),
          });
          return new Promise<void>((release) => {
            releaseLock = release;
          });
        },
      )
      .catch(() => finish({ held: false, release: () => {} }));
  });
}
