import { useCallback, useEffect, useRef, useState } from 'react';
import { useI18n } from '../i18n';
import { deleteSave, listSaves, readSave, storageEstimate, type PutSaveResult, type SaveKind, type SaveManifest } from '../saves/db';
import type { PersistState } from '../saves/persistence';
import { decodeRedsave, encodeRedsave } from '../saves/redsave';
import type { MirrorStore, MirrorState } from '../sim/mirror';

export type SaveRunner = (options: { saveId: string; kind: SaveKind; name: string }) => Promise<PutSaveResult>;

interface Message {
  key: string;
  vars?: Record<string, string | number>;
  code?: string;
}

function errorCode(error: unknown): string {
  if (error instanceof Error && /^(saves|reject|sim)\./.test(error.message)) return error.message;
  return 'saves.error';
}

function newId(prefix: string): string {
  try {
    return `${prefix}-${crypto.randomUUID()}`;
  } catch {
    return `${prefix}-${Date.now().toString(36)}-${Math.floor(Math.random() * 1e9).toString(36)}`;
  }
}

export function SavesPanel(props: {
  store: MirrorStore;
  state: MirrorState;
  writerHeld: boolean | null;
  persistState: PersistState;
  savesVersion: number;
  refreshSaves: () => void;
  runSave: SaveRunner;
}) {
  const { store, state, writerHeld, persistState, savesVersion, refreshSaves, runSave } = props;
  const { t, intlLocale, date, num } = useI18n();
  const [saves, setSaves] = useState<SaveManifest[]>([]);
  const [message, setMessage] = useState<Message | null>(null);
  const [busy, setBusy] = useState(false);
  const [name, setName] = useState('');
  const [storage, setStorage] = useState<{ usage: number; quota: number } | null>(null);
  const fileRef = useRef<HTMLInputElement | null>(null);

  const readOnly = writerHeld !== true;

  const refresh = useCallback(async () => {
    try {
      const [list, estimate] = await Promise.all([listSaves(), storageEstimate()]);
      setSaves(list);
      setStorage(estimate);
    } catch {
      // IndexedDB unavailable: the list stays empty and saves fail with a code.
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh, savesVersion]);

  const bytesFmt = (bytes: number): string =>
    new Intl.NumberFormat(intlLocale, {
      style: 'unit',
      unit: 'megabyte',
      maximumFractionDigits: 1,
      minimumFractionDigits: 1,
    }).format(bytes / (1024 * 1024));

  const displayName = (m: SaveManifest): string => {
    if (m.name.trim() !== '') return m.name;
    return t('saves.untitled', { tick: m.tick });
  };

  const renderMessage = (m: Message): string => {
    if (m.code) return t(m.key, { code: t(m.code) });
    return t(m.key, m.vars);
  };

  const handleSave = async () => {
    if (readOnly || busy) return;
    setBusy(true);
    const tick = state.projection?.tick ?? state.tick;
    try {
      await runSave({ saveId: newId('manual'), kind: 'manual', name: name.trim() });
      setMessage({ key: 'saves.saved', vars: { tick } });
      setName('');
      await refresh();
    } catch (error) {
      setMessage({ key: 'saves.error', code: errorCode(error) });
    } finally {
      setBusy(false);
    }
  };

  const handleLoad = async (m: SaveManifest) => {
    if (busy) return;
    setBusy(true);
    try {
      const loaded = await readSave(m.saveId);
      const header = await store.loadSnapshot(loaded.bytes);
      setMessage({ key: 'saves.loaded', vars: { tick: header.tick } });
    } catch (error) {
      setMessage({ key: 'saves.error', code: errorCode(error) });
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async (m: SaveManifest) => {
    if (readOnly || busy) return;
    setBusy(true);
    try {
      await deleteSave(m.saveId);
      setMessage({ key: 'saves.deleted' });
      refreshSaves();
      await refresh();
    } catch (error) {
      setMessage({ key: 'saves.error', code: errorCode(error) });
    } finally {
      setBusy(false);
    }
  };

  const handleExport = async () => {
    if (busy) return;
    setBusy(true);
    try {
      const snap = await store.snapshot();
      const file = await encodeRedsave(snap.bytes);
      const copy = new Uint8Array(file.byteLength);
      copy.set(file);
      const blob = new Blob([copy], { type: 'application/octet-stream' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `redline-seed${snap.header.seed}-day${snap.header.tick}.redsave`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
      setMessage({ key: 'saves.exported' });
    } catch (error) {
      setMessage({ key: 'saves.error', code: errorCode(error) });
    } finally {
      setBusy(false);
    }
  };

  const handleImportFile = async (file: File) => {
    if (readOnly || busy) return;
    setBusy(true);
    try {
      const raw = new Uint8Array(await file.arrayBuffer());
      const payload = await decodeRedsave(raw);
      const header = await store.loadSnapshot(payload);
      await runSave({ saveId: newId('import'), kind: 'import', name: file.name });
      setMessage({ key: 'saves.imported', vars: { tick: header.tick } });
      refreshSaves();
      await refresh();
    } catch (error) {
      setMessage({ key: 'saves.importError', code: errorCode(error) });
    } finally {
      setBusy(false);
      if (fileRef.current) fileRef.current.value = '';
    }
  };

  const leaseLabel =
    writerHeld === null
      ? t('saves.persist.unknown')
      : writerHeld
        ? t('saves.lease.held')
        : t('saves.lease.other');

  return (
    <section className="panel saves-panel" data-testid="saves-panel">
      <div className="panel-head">
        <h2>{t('saves.title')}</h2>
        <span className="muted small" data-testid="lease-status">
          {t('saves.lease', { state: leaseLabel })}
        </span>
      </div>

      <p className="muted small">{t('saves.autosaveInfo', { days: 30 })}</p>

      {persistState === 'best-effort' && (
        <p className="cue" data-testid="persist-cue">
          {t('saves.bestEffort.cue')}
        </p>
      )}
      {persistState === 'persisted' && (
        <p className="muted small" data-testid="persist-state">
          {t('saves.persisted')}
        </p>
      )}
      {storage && storage.quota > 0 && (
        <p className="muted small" data-testid="storage-estimate">
          {t('saves.storage', {
            used: bytesFmt(storage.usage),
            quota: bytesFmt(storage.quota),
          })}
        </p>
      )}

      <div className="save-actions">
        <label className="field">
          <span>{t('saves.name')}</span>
          <input
            type="text"
            data-testid="save-name"
            value={name}
            disabled={readOnly}
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <div className="button-row">
          <button
            type="button"
            className="btn primary"
            data-testid="save-now"
            disabled={readOnly || busy || state.status !== 'ready'}
            onClick={() => void handleSave()}
          >
            {t('saves.save')}
          </button>
          <button
            type="button"
            className="btn"
            data-testid="export-redsave"
            disabled={busy || state.status !== 'ready'}
            onClick={() => void handleExport()}
          >
            {t('saves.export')}
          </button>
          <button
            type="button"
            className="btn"
            data-testid="import-redsave"
            disabled={readOnly || busy}
            onClick={() => fileRef.current?.click()}
          >
            {t('saves.import')}
          </button>
          <input
            ref={fileRef}
            type="file"
            accept=".redsave,application/octet-stream"
            data-testid="import-file"
            className="visually-hidden"
            onChange={(e) => {
              const file = e.target.files?.[0];
              if (file) void handleImportFile(file);
            }}
          />
        </div>
        {readOnly && (
          <p className="muted small" data-testid="readonly-save-note">
            {t('saves.readOnlySave')}
          </p>
        )}
      </div>

      {message && (
        <p className="save-message" role="status" data-testid="save-message">
          {renderMessage(message)}
        </p>
      )}

      <h3>{t('saves.list')}</h3>
      {saves.length === 0 ? (
        <p className="muted small" data-testid="saves-empty">
          {t('saves.empty')}
        </p>
      ) : (
        <ul className="save-list" data-testid="save-list">
          {saves.map((m) => (
            <li key={m.saveId} className="save-row" data-testid="save-row" data-save-id={m.saveId} data-kind={m.kind}>
              <div className="save-info">
                <strong>{displayName(m)}</strong>
                <span className="muted small">
                  {m.kind === 'autosave'
                    ? t('saves.entryAuto', { tick: m.tick, date: date(m.tick) })
                    : t('saves.entry', { tick: m.tick, date: date(m.tick) })}{' '}
                  · {t(`saves.kind.${m.kind}`)} · {num(m.rev)}
                </span>
              </div>
              <div className="button-row">
                <button
                  type="button"
                  className="btn small"
                  data-testid="save-load"
                  disabled={busy}
                  onClick={() => void handleLoad(m)}
                >
                  {t('saves.load')}
                </button>
                <button
                  type="button"
                  className="btn small"
                  data-testid="save-delete"
                  disabled={readOnly || busy}
                  onClick={() => void handleDelete(m)}
                >
                  {t('saves.delete')}
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
