import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { I18nProvider, useI18n, type Locale } from './i18n';
import { MapView } from './map/MapView';
import { AUTOSAVE_SLOTS, getMeta, putSave, setMeta, type SaveKind } from './saves/db';
import { requestSaveLease, type SaveLease } from './saves/lease';
import { currentPersistState, requestPersistentStorage, type PersistState } from './saves/persistence';
import { MirrorStore } from './sim/mirror';
import { TokenLab } from './tokens/TokenLab';
import { Controls } from './ui/Controls';
import { CountrySelector } from './ui/CountrySelector';
import { FrontPanel } from './ui/FrontPanel';
import { Hud } from './ui/Hud';
import { InfluencePanel } from './ui/InfluencePanel';
import { NewsTicker } from './ui/NewsTicker';
import { PolicyPanel } from './ui/PolicyPanel';
import { SavesPanel, type SaveRunner } from './ui/SavesPanel';

const LOCALES: Array<{ id: Locale; key: string }> = [
  { id: 'en', key: 'locale.en' },
  { id: 'es', key: 'locale.es' },
  { id: 'en-XA', key: 'locale.xa' },
];

const AUTOSAVE_INTERVAL = 30;
const AUTO_TICK_MS = 250; // ~4 ticks per second

function initialSeed(): number {
  try {
    const raw = new URLSearchParams(window.location.search).get('seed');
    if (raw !== null) {
      const parsed = Number.parseInt(raw, 10);
      if (Number.isFinite(parsed) && parsed >= 0) return parsed;
    }
  } catch {
    // no query string access
  }
  return 42;
}

function AppInner() {
  const { t, locale, setLocale } = useI18n();
  const storeRef = useRef<MirrorStore | null>(null);
  if (!storeRef.current) storeRef.current = new MirrorStore();
  const store = storeRef.current;
  const state = useSyncExternalStore(store.subscribe, store.getSnapshot);

  const [tab, setTab] = useState<'command' | 'tokens'>('command');
  const [autoRun, setAutoRun] = useState(false);
  const [writerHeld, setWriterHeld] = useState<boolean | null>(null);
  const [persistState, setPersistState] = useState<PersistState>('unknown');
  const [savesVersion, setSavesVersion] = useState(0);
  const persistAsked = useRef(false);
  const leaseRef = useRef<SaveLease | null>(null);
  const prevTickRef = useRef<number | null>(null);
  const autosavingRef = useRef(false);

  useEffect(() => {
    let cancelled = false;
    void store.init(initialSeed());
    void requestSaveLease().then((lease) => {
      if (cancelled) {
        lease.release();
        return;
      }
      leaseRef.current = lease;
      setWriterHeld(lease.held);
    });
    void (async () => {
      let next: PersistState = 'unknown';
      try {
        const stored = await getMeta<PersistState>('persistState');
        if (stored === 'persisted' || stored === 'best-effort') next = stored;
        else next = await currentPersistState();
      } catch {
        next = await currentPersistState();
      }
      if (!cancelled) setPersistState(next);
    })();
    return () => {
      cancelled = true;
      leaseRef.current?.release();
      leaseRef.current = null;
      store.client.terminate();
    };
  }, [store]);

  useEffect(() => {
    if (!autoRun) return;
    const timer = window.setInterval(() => {
      void store.advance(1);
    }, AUTO_TICK_MS);
    return () => window.clearInterval(timer);
  }, [autoRun, store]);

  useEffect(() => {
    if (state.status === 'error') setAutoRun(false);
  }, [state.status]);

  const ensurePersistence = useCallback(async () => {
    if (persistAsked.current) return;
    persistAsked.current = true;
    const next = await requestPersistentStorage();
    setPersistState(next);
    try {
      await setMeta('persistState', next);
    } catch {
      // metadata is best-effort
    }
  }, []);

  const runSave = useCallback<SaveRunner>(
    async (options: { saveId: string; kind: SaveKind; name: string }) => {
      const snap = await store.snapshot();
      const result = await putSave(options, snap.header, snap.bytes);
      setSavesVersion((v) => v + 1);
      if (!result.discarded) void ensurePersistence();
      return result;
    },
    [store, ensurePersistence],
  );

  // Autosave every 30 ticks between slices, never on the tick path, only for the writer tab.
  useEffect(() => {
    if (state.status !== 'ready' || !state.projection || state.tickSource !== 'tick') {
      prevTickRef.current = state.status === 'ready' ? state.tick : null;
      return;
    }
    const prev = prevTickRef.current;
    prevTickRef.current = state.tick;
    if (prev === null || state.tick <= prev) return;
    if (writerHeld !== true || autosavingRef.current) return;
    if (Math.floor(state.tick / AUTOSAVE_INTERVAL) <= Math.floor(prev / AUTOSAVE_INTERVAL)) return;
    const ring = Math.floor(state.tick / AUTOSAVE_INTERVAL) % AUTOSAVE_SLOTS;
    autosavingRef.current = true;
    void runSave({ saveId: `autosave-${ring}`, kind: 'autosave', name: '' })
      .catch(() => {
        // Autosave failures stay quiet; the saves panel surfaces manual save errors.
      })
      .finally(() => {
        autosavingRef.current = false;
      });
  }, [state.status, state.projection, state.tick, state.tickSource, writerHeld, runSave]);

  const readOnly = writerHeld === false;

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <h1>{t('app.title')}</h1>
          <span className="tagline">{t('brand.tagline')}</span>
        </div>
        <nav className="tabs" aria-label={t('tabs.label')}>
          <button
            type="button"
            className={`tab ${tab === 'command' ? 'active' : ''}`}
            data-testid="tab-command"
            aria-pressed={tab === 'command'}
            onClick={() => setTab('command')}
          >
            {t('tab.command')}
          </button>
          <button
            type="button"
            className={`tab ${tab === 'tokens' ? 'active' : ''}`}
            data-testid="tab-tokens"
            aria-pressed={tab === 'tokens'}
            onClick={() => setTab('tokens')}
          >
            {t('tab.tokens')}
          </button>
        </nav>
        <div className="locale-switch" role="group" aria-label={t('ui.language')}>
          <span className="muted small">{t('ui.language')}</span>
          {LOCALES.map((l) => (
            <button
              key={l.id}
              type="button"
              className={`chip ${locale === l.id ? 'active' : ''}`}
              data-testid={`locale-${l.id === 'en-XA' ? 'xa' : l.id}`}
              aria-pressed={locale === l.id}
              onClick={() => setLocale(l.id)}
            >
              {t(l.key)}
            </button>
          ))}
        </div>
      </header>

      {readOnly && (
        <div className="banner readonly" role="status" data-testid="read-only-banner">
          {t('saves.readOnly')}
        </div>
      )}

      <Hud state={state} />

      {tab === 'command' ? (
        <main className="layout">
          <div className="col main-col">
            {state.status === 'error' && (
              <section className="panel error-panel" role="alert" data-testid="sim-error">
                {t('app.failed', { code: t(state.errorCode ?? 'sim.error') })}
              </section>
            )}
            {state.projection ? (
              <>
                <div className="panel selector-panel">
                  <CountrySelector
                    projection={state.projection}
                    selected={state.selected}
                    onSelect={(slot) => store.setSelected(slot)}
                  />
                </div>
                <MapView
                  projection={state.projection}
                  selected={state.selected}
                  onSelect={(slot) => store.setSelected(slot)}
                />
                <div className="panels-grid">
                  <PolicyPanel state={state} store={store} />
                  <InfluencePanel state={state} store={store} />
                  <FrontPanel state={state} store={store} />
                </div>
              </>
            ) : (
              <section className="panel loading-panel" data-testid="loading-panel">
                {state.status === 'error'
                  ? t('app.failed', { code: t(state.errorCode ?? 'sim.error') })
                  : t('app.loading')}
              </section>
            )}
          </div>
          <aside className="col side-col">
            <Controls state={state} store={store} autoRun={autoRun} onAutoRun={setAutoRun} />
            <NewsTicker state={state} />
            <SavesPanel
              store={store}
              state={state}
              writerHeld={writerHeld}
              persistState={persistState}
              savesVersion={savesVersion}
              refreshSaves={() => setSavesVersion((v) => v + 1)}
              runSave={runSave}
            />
          </aside>
        </main>
      ) : (
        <main className="layout single">
          <TokenLab />
        </main>
      )}
    </div>
  );
}

export function App() {
  return (
    <I18nProvider>
      <AppInner />
    </I18nProvider>
  );
}
