// Active-campaign session metadata (view-state only). Authoritative state lives in IndexedDB
// snapshots; this small pointer lets a browser reload resume the exact campaign, selected
// country and map camera without bouncing through the landing screen.

export interface SessionCamera {
  x: number;
  y: number;
  zoom: number;
}

export interface SessionMeta {
  v: 1;
  active: boolean;
  /** Most recent save written for this campaign (manual, autosave or quick-save). */
  saveId: string | null;
  selectedSlot: number;
  selectedTag: string;
  camera: SessionCamera | null;
  updatedAt: number;
}

const SESSION_KEY = 'redline.session.v1';

function parse(raw: string | null): SessionMeta | null {
  if (!raw) return null;
  try {
    const p = JSON.parse(raw) as Partial<SessionMeta>;
    if (!p || p.v !== 1) return null;
    const camera = p.camera && Number.isFinite(p.camera.x) && Number.isFinite(p.camera.y) && Number.isFinite(p.camera.zoom)
      ? { x: Number(p.camera.x), y: Number(p.camera.y), zoom: Number(p.camera.zoom) }
      : null;
    return {
      v: 1,
      active: !!p.active,
      saveId: typeof p.saveId === 'string' ? p.saveId : null,
      selectedSlot: Number.isInteger(p.selectedSlot) ? Number(p.selectedSlot) : 0,
      selectedTag: typeof p.selectedTag === 'string' ? p.selectedTag : '',
      camera,
      updatedAt: typeof p.updatedAt === 'number' ? p.updatedAt : 0,
    };
  } catch {
    return null;
  }
}

export function readSession(): SessionMeta | null {
  try {
    return parse(window.localStorage.getItem(SESSION_KEY));
  } catch {
    return null;
  }
}

export function writeSession(patch: Partial<Omit<SessionMeta, 'v' | 'updatedAt'>>): SessionMeta {
  const prev = readSession();
  const next: SessionMeta = {
    v: 1,
    active: patch.active ?? prev?.active ?? false,
    saveId: patch.saveId !== undefined ? patch.saveId : prev?.saveId ?? null,
    selectedSlot: patch.selectedSlot ?? prev?.selectedSlot ?? 0,
    selectedTag: patch.selectedTag ?? prev?.selectedTag ?? '',
    camera: patch.camera !== undefined ? patch.camera : prev?.camera ?? null,
    updatedAt: Date.now(),
  };
  try {
    window.localStorage.setItem(SESSION_KEY, JSON.stringify(next));
  } catch {
    // Storage unavailable (private mode/quota): the save itself still works in memory.
  }
  return next;
}

export function clearSession(): void {
  try {
    window.localStorage.removeItem(SESSION_KEY);
  } catch {
    // ignore
  }
}
