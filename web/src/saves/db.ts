// IndexedDB save store: chunks first, manifest last in one transaction. The manifest records
// build pins, tick/rev, digest and chunk layout; an older revision never overwrites a newer one.

import type { Header } from '../sim/types';
import { sha256Hex } from './redsave';

export const DB_NAME = 'redline-saves';
export const DB_VERSION = 1;
export const CHUNK_BYTES = 64 * 1024;
export const AUTOSAVE_SLOTS = 3;

export type SaveKind = 'manual' | 'autosave' | 'import';

export interface SaveManifest {
  saveId: string;
  kind: SaveKind;
  name: string;
  seed: number;
  tick: number;
  rev: number;
  ruleVersion: number;
  wasmHash: string;
  packHash: string;
  createdAt: number;
  updatedAt: number;
  chunkCount: number;
  chunkSize: number;
  totalBytes: number;
  digest: string;
}

export interface StoredChunk {
  saveId: string;
  index: number;
  bytes: ArrayBuffer;
}

export interface LoadedSave {
  manifest: SaveManifest;
  bytes: Uint8Array;
}

let dbPromise: Promise<IDBDatabase> | null = null;

function openDb(): Promise<IDBDatabase> {
  if (dbPromise) return dbPromise;
  dbPromise = new Promise((resolve, reject) => {
    if (!globalThis.indexedDB) {
      reject(new Error('saves.idbUnavailable'));
      return;
    }
    const request = indexedDB.open(DB_NAME, DB_VERSION);
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains('manifests')) {
        db.createObjectStore('manifests', { keyPath: 'saveId' });
      }
      if (!db.objectStoreNames.contains('chunks')) {
        db.createObjectStore('chunks', { keyPath: ['saveId', 'index'] });
      }
      if (!db.objectStoreNames.contains('meta')) {
        db.createObjectStore('meta', { keyPath: 'key' });
      }
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error('saves.idbError'));
  });
  return dbPromise;
}

function txDone(tx: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error ?? new Error('saves.idbError'));
    tx.onabort = () => reject(tx.error ?? new Error('saves.idbAborted'));
  });
}

function reqDone<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error('saves.idbError'));
  });
}

function chunkKeyRange(saveId: string): IDBKeyRange {
  return IDBKeyRange.bound([saveId, 0], [saveId, Number.MAX_SAFE_INTEGER]);
}

export async function listSaves(): Promise<SaveManifest[]> {
  const db = await openDb();
  const tx = db.transaction('manifests', 'readonly');
  const all = await reqDone(tx.objectStore('manifests').getAll() as IDBRequest<SaveManifest[]>);
  await txDone(tx);
  return all.sort((a, b) => b.updatedAt - a.updatedAt);
}

export async function getManifest(saveId: string): Promise<SaveManifest | undefined> {
  const db = await openDb();
  const tx = db.transaction('manifests', 'readonly');
  const manifest = await reqDone(
    tx.objectStore('manifests').get(saveId) as IDBRequest<SaveManifest | undefined>,
  );
  await txDone(tx);
  return manifest;
}

export interface PutSaveOptions {
  saveId: string;
  kind: SaveKind;
  name: string;
}

export interface PutSaveResult {
  manifest: SaveManifest;
  discarded: boolean;
}

export async function putSave(
  options: PutSaveOptions,
  header: Header,
  bytes: Uint8Array,
): Promise<PutSaveResult> {
  const db = await openDb();
  const existing = await getManifest(options.saveId);
  // Late autosave after a newer write loses: never replace a newer revision.
  if (existing && existing.rev > header.rev) {
    return { manifest: existing, discarded: true };
  }
  const digest = await sha256Hex(bytes);
  const chunkCount = Math.max(1, Math.ceil(bytes.byteLength / CHUNK_BYTES));
  const now = Date.now();
  const manifest: SaveManifest = {
    saveId: options.saveId,
    kind: options.kind,
    name: options.name,
    seed: header.seed,
    tick: header.tick,
    rev: header.rev,
    ruleVersion: header.ruleVersion,
    wasmHash: header.wasmHash,
    packHash: header.packHash,
    createdAt: existing?.createdAt ?? now,
    updatedAt: now,
    chunkCount,
    chunkSize: CHUNK_BYTES,
    totalBytes: bytes.byteLength,
    digest,
  };

  // Chunks first, manifest last, in a single transaction.
  const tx = db.transaction(['manifests', 'chunks'], 'readwrite');
  const chunks = tx.objectStore('chunks');
  const manifests = tx.objectStore('manifests');
  chunks.delete(chunkKeyRange(options.saveId));
  for (let i = 0; i < chunkCount; i += 1) {
    const slice = bytes.slice(i * CHUNK_BYTES, Math.min(bytes.byteLength, (i + 1) * CHUNK_BYTES));
    const record: StoredChunk = { saveId: options.saveId, index: i, bytes: slice.buffer };
    chunks.put(record);
  }
  manifests.put(manifest);
  await txDone(tx);
  return { manifest, discarded: false };
}

export async function readSave(saveId: string): Promise<LoadedSave> {
  const db = await openDb();
  const tx = db.transaction(['manifests', 'chunks'], 'readonly');
  const manifest = await reqDone(
    tx.objectStore('manifests').get(saveId) as IDBRequest<SaveManifest | undefined>,
  );
  if (!manifest) {
    await txDone(tx);
    throw new Error('saves.missing');
  }
  const chunks = await reqDone(
    tx.objectStore('chunks').getAll(chunkKeyRange(saveId)) as IDBRequest<StoredChunk[]>,
  );
  await txDone(tx);
  chunks.sort((a, b) => a.index - b.index);
  if (chunks.length !== manifest.chunkCount) throw new Error('saves.corrupt');
  const bytes = new Uint8Array(manifest.totalBytes);
  let offset = 0;
  for (const chunk of chunks) {
    const slice = new Uint8Array(chunk.bytes);
    bytes.set(slice, offset);
    offset += slice.byteLength;
  }
  if (offset !== manifest.totalBytes) throw new Error('saves.corrupt');
  const digest = await sha256Hex(bytes);
  if (digest !== manifest.digest) throw new Error('saves.corrupt');
  return { manifest, bytes };
}

export async function deleteSave(saveId: string): Promise<void> {
  const db = await openDb();
  const tx = db.transaction(['manifests', 'chunks'], 'readwrite');
  tx.objectStore('manifests').delete(saveId);
  tx.objectStore('chunks').delete(chunkKeyRange(saveId));
  await txDone(tx);
}

export async function getMeta<T>(key: string): Promise<T | undefined> {
  const db = await openDb();
  const tx = db.transaction('meta', 'readonly');
  const record = await reqDone(
    tx.objectStore('meta').get(key) as IDBRequest<{ key: string; value: T } | undefined>,
  );
  await txDone(tx);
  return record?.value;
}

export async function setMeta<T>(key: string, value: T): Promise<void> {
  const db = await openDb();
  const tx = db.transaction('meta', 'readwrite');
  tx.objectStore('meta').put({ key, value });
  await txDone(tx);
}

export async function storageEstimate(): Promise<{ usage: number; quota: number } | null> {
  if (!navigator.storage?.estimate) return null;
  try {
    const estimate = await navigator.storage.estimate();
    return { usage: estimate.usage ?? 0, quota: estimate.quota ?? 0 };
  } catch {
    return null;
  }
}
