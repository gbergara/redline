// Ask the browser for persistent storage once, after the first successful save; report the
// answer honestly and quietly. Never blocks play.

export type PersistState = 'persisted' | 'best-effort' | 'unknown';

/** On load: report persisted or unknown until this session asks persist() after its first save. */
export async function currentPersistState(): Promise<PersistState> {
  if (!navigator.storage?.persisted) return 'unknown';
  try {
    return (await navigator.storage.persisted()) ? 'persisted' : 'unknown';
  } catch {
    return 'unknown';
  }
}

export async function requestPersistentStorage(): Promise<PersistState> {
  if (!navigator.storage?.persist) return 'best-effort';
  try {
    if (await navigator.storage.persisted()) return 'persisted';
    return (await navigator.storage.persist()) ? 'persisted' : 'best-effort';
  } catch {
    return 'best-effort';
  }
}
