import { lazy, Suspense, useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { I18nProvider, useI18n, type Locale } from './i18n';
import { MapView } from './map/MapView';
import { AUTOSAVE_SLOTS, getMeta, listSaves, putSave, readSave, setMeta, type SaveKind, type SaveManifest } from './saves/db';
import { readSession, writeSession, type SessionCamera } from './saves/session';
import { requestSaveLease, type SaveLease } from './saves/lease';
import { currentPersistState, requestPersistentStorage, type PersistState } from './saves/persistence';
import { MirrorStore } from './sim/mirror';
import { Controls } from './ui/Controls';
import { EventToasts } from './ui/EventCenter';
import { CountrySelector } from './ui/CountrySelector';
import { Hud } from './ui/Hud';
import { NewsTicker } from './ui/NewsTicker';
import { BrandMark } from './ui/brandMark';
import { Icon, type IconName } from './ui/icons';
import type { SaveRunner } from './ui/SavesPanel';
import { CampaignStore } from './campaign/store';
import { CampaignProvider } from './campaign/CampaignContext';
import { uiStore, useUi, type LeftSection } from './ui/uiState';
import { EventDispatchBlock } from './ui/DispatchBlock';
import { sound } from './audio/sound';

const LOCALES: Array<{ id: Locale; key: string }> = [
  { id: 'en', key: 'locale.en' },
  { id: 'es', key: 'locale.es' },
  { id: 'en-XA', key: 'locale.xa' },
];

type Tab = 'command' | 'politics' | 'diplomacy' | 'war' | 'tokens';

const TABS: Array<{ id: Tab; key: string; testId: string; icon: IconName }> = [
  { id: 'command', key: 'tab.command', testId: 'tab-command', icon: 'command' },
  { id: 'politics', key: 'tab.politics', testId: 'tab-politics', icon: 'politics' },
  { id: 'diplomacy', key: 'tab.diplomacy', testId: 'tab-diplomacy', icon: 'diplomacy' },
  { id: 'war', key: 'tab.war', testId: 'tab-war', icon: 'war' },
  { id: 'tokens', key: 'tab.tokens', testId: 'tab-tokens', icon: 'tokens' },
];

const LEFT_TABS: Array<{ id: LeftSection; key: string; icon: IconName }> = [
  { id: 'government', key: 'left.government', icon: 'politics' },
  { id: 'diplomacy', key: 'left.diplomacy', icon: 'diplomacy' },
  { id: 'economy', key: 'left.economy', icon: 'treasury' },
  { id: 'construction', key: 'left.construction', icon: 'factory' },
  { id: 'force', key: 'left.force', icon: 'shield' },
  { id: 'designers', key: 'left.designers', icon: 'radar' },
  { id: 'market', key: 'left.market', icon: 'globe' },
  { id: 'intelligence', key: 'left.intelligence', icon: 'gauge' },
];

// Code-split panels that are not needed for the first paint (landing / map-first shell): the
// Token Lab and the campaign-systems panels load on demand, keeping the app shell inside budget.
const TokenLab = lazy(() => import('./tokens/TokenLab').then((m) => ({ default: m.TokenLab })));
const LandingScreen = lazy(() => import('./ui/LandingScreen').then((m) => ({ default: m.LandingScreen })));
const NationalCommandCenter = lazy(() => import('./ui/NationalCommandCenter').then((m) => ({ default: m.NationalCommandCenter })));
const EconomyPanel = lazy(() => import('./ui/EconomyPanel').then((m) => ({ default: m.EconomyPanel })));
const ConstructionPanel = lazy(() => import('./ui/EconomyPanel').then((m) => ({ default: m.ConstructionPanel })));
const PoliticsPanel = lazy(() => import('./ui/PoliticsPanel').then((m) => ({ default: m.PoliticsPanel })));
const PolicyPanel = lazy(() => import('./ui/PolicyPanel').then((m) => ({ default: m.PolicyPanel })));
const InfluencePanel = lazy(() => import('./ui/InfluencePanel').then((m) => ({ default: m.InfluencePanel })));
const DiplomacyPanel = lazy(() => import('./ui/DiplomacyPanel').then((m) => ({ default: m.DiplomacyPanel })));
const FrontPanel = lazy(() => import('./ui/FrontPanel').then((m) => ({ default: m.FrontPanel })));
const WarPanel = lazy(() => import('./ui/WarPanel').then((m) => ({ default: m.WarPanel })));
const StartupScreen = lazy(() => import('./ui/StartupScreen').then((m) => ({ default: m.StartupScreen })));
const GameGuide = lazy(() => import('./ui/Guide').then((m) => ({ default: m.GameGuide })));
const First30Days = lazy(() => import('./ui/Guide').then((m) => ({ default: m.First30Days })));
const ForcePanel = lazy(() => import('./ui/ForcePanel').then((m) => ({ default: m.ForcePanel })));
const DesignPanel = lazy(() => import('./ui/DesignPanel').then((m) => ({ default: m.DesignPanel })));
const MarketPanel = lazy(() => import('./ui/MarketPanel').then((m) => ({ default: m.MarketPanel })));
const IntelPanel = lazy(() => import('./ui/IntelPanel').then((m) => ({ default: m.IntelPanel })));
const MilitaryCommandCenter = lazy(() => import('./ui/military/MilitaryCommandCenter').then((m) => ({ default: m.default })));
const SavesPanel = lazy(() => import('./ui/SavesPanel').then((m) => ({ default: m.SavesPanel })));
const WeeklyBrief = lazy(() => import('./ui/WeeklyBrief').then((m) => ({ default: m.WeeklyBrief })));
const WorldTimeline = lazy(() => import('./ui/WorldTimeline').then((m) => ({ default: m.WorldTimeline })));
const CharacterInspectorOverlay = lazy(() => import('./ui/CharacterInspector').then((m) => ({ default: m.CharacterInspectorOverlay })));
const BattleInspector = lazy(() => import('./ui/BattleInspector').then((m) => ({ default: m.BattleInspector })));
const CrisisDeskModal = lazy(() => import('./ui/CrisisDeskModal').then((m) => ({ default: m.CrisisDeskModal })));
const SoundSettings = lazy(() => import('./ui/SoundSettings').then((m) => ({ default: m.SoundSettings })));
const EventCenter = lazy(() => import('./ui/EventCenter').then((m) => ({ default: m.EventCenter })));
const CommandBar = lazy(() => import('./ui/CommandBar').then((m) => ({ default: m.CommandBar })));
const GovernmentPanel = lazy(() => import('./ui/GovernmentPanel').then((m) => ({ default: m.GovernmentPanel })));
const DiplomacyInspector = lazy(() => import('./ui/DiplomacyInspector').then((m) => ({ default: m.DiplomacyInspector })));
const GuidancePanel = lazy(() => import('./ui/GuidancePanel').then((m) => ({ default: m.GuidancePanel })));
const MilitaryPanel = lazy(() => import('./ui/MilitaryPanel').then((m) => ({ default: m.MilitaryPanel })));

const AUTOSAVE_INTERVAL = 30;
const AUTO_TICK_MS = 250;

function initialSeed(): number {
  try {
    const raw = new URLSearchParams(window.location.search).get('seed');
    if (raw !== null) {
      const parsed = Number.parseInt(raw, 10);
      if (Number.isFinite(parsed) && parsed >= 0) return parsed;
    }
  } catch { /* no query string */ }
  return 42;
}

type BootPhase = 'booting' | 'restoring' | 'landing' | 'active' | 'error';

function validSlot(proj: { countries: Array<{ slot: number; tag: string }> } | null, slot: number, tag: string): number {
  if (!proj) return 0;
  const byTag = tag ? proj.countries.find((c) => c.tag === tag) : null;
  if (byTag) return byTag.slot;
  if (proj.countries.some((c) => c.slot === slot)) return slot;
  return 0;
}

interface InstallPromptEvent extends Event {
  prompt(): Promise<void>;
  userChoice: Promise<{ outcome: 'accepted' | 'dismissed' }>;
}

function AppInner() {
  const { t, locale, setLocale } = useI18n();
  const storeRef = useRef<MirrorStore | null>(null);
  if (!storeRef.current) storeRef.current = new MirrorStore();
  const store = storeRef.current;
  const state = useSyncExternalStore(store.subscribe, store.getSnapshot);
  const campaignRef = useRef<CampaignStore | null>(null);
  if (!campaignRef.current) campaignRef.current = new CampaignStore(store);
  const campaign = campaignRef.current;
  const campaignSnap = useSyncExternalStore(campaign.subscribe, campaign.getSnapshot);
  const ui = useUi();

  const [tab, setTab] = useState<Tab>('command');
  const [autoRun, setAutoRun] = useState(false);
  const [speed, setSpeed] = useState(1);
  const [crisisOpen, setCrisisOpen] = useState(false);
  const [writerHeld, setWriterHeld] = useState<boolean | null>(null);
  const [persistState, setPersistState] = useState<PersistState>('unknown');
  const [savesVersion, setSavesVersion] = useState(0);
  const [militaryLoaded, setMilitaryLoaded] = useState(false);
  const [bootPhase, setBootPhase] = useState<BootPhase>('booting');
  const [bootNonce, setBootNonce] = useState(0);
  const [bootError, setBootError] = useState<string | null>(null);
  const [landingError, setLandingError] = useState<string | null>(null);
  const [landingBusy, setLandingBusy] = useState<'new' | 'continue' | null>(null);
  const [landingSaves, setLandingSaves] = useState<SaveManifest[]>([]);
  const [initialCamera, setInitialCamera] = useState<SessionCamera | null>(null);
  const [online, setOnline] = useState(typeof navigator === 'undefined' ? true : navigator.onLine);
  const [installPrompt, setInstallPrompt] = useState<InstallPromptEvent | null>(null);
  const bootPhaseRef = useRef<BootPhase>('booting');
  bootPhaseRef.current = bootPhase;
  const tRef = useRef(t);
  tRef.current = t;
  const cameraSaveTimer = useRef<number | null>(null);
  const lastQuickSaveAt = useRef(0);
  const quickTimer = useRef<number | null>(null);
  const quickSavingRef = useRef(false);
  const persistAsked = useRef(false);
  const leaseRef = useRef<SaveLease | null>(null);
  const prevTickRef = useRef<number | null>(null);
  const autosavingRef = useRef(false);
  const lastCrisisSeen = useRef(0);
  const lastPlayerTag = useRef<string | null>(null);

  useEffect(() => {
    const goOnline = () => setOnline(true);
    const goOffline = () => setOnline(false);
    window.addEventListener('online', goOnline);
    window.addEventListener('offline', goOffline);
    return () => {
      window.removeEventListener('online', goOnline);
      window.removeEventListener('offline', goOffline);
    };
  }, []);

  useEffect(() => {
    const onPrompt = (ev: Event) => {
      ev.preventDefault();
      setInstallPrompt(ev as InstallPromptEvent);
    };
    const onInstalled = () => setInstallPrompt(null);
    window.addEventListener('beforeinstallprompt', onPrompt);
    window.addEventListener('appinstalled', onInstalled);
    return () => {
      window.removeEventListener('beforeinstallprompt', onPrompt);
      window.removeEventListener('appinstalled', onInstalled);
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    void requestSaveLease().then((lease) => {
      if (cancelled) { lease.release(); return; }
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

  // Boot: restore the last active campaign automatically when possible, otherwise build a fresh
  // world and present the scenario/country-selection landing screen.
  useEffect(() => {
    let cancelled = false;
    const run = async () => {
      setBootError(null);
      setLandingError(null);
      const session = readSession();
      if (session?.active) {
        setBootPhase('restoring');
        try {
          const all = await listSaves();
          const target = (session.saveId ? all.find((sv) => sv.saveId === session.saveId) : undefined) ?? all[0];
          if (target) {
            const loaded = await readSave(target.saveId);
            if (cancelled) return;
            await store.restoreBoot(loaded.bytes);
            if (cancelled) return;
            const proj = store.getSnapshot().projection;
            const slot = validSlot(proj, session.selectedSlot, session.selectedTag);
            store.setSelected(slot);
            const tag = proj?.countries.find((c) => c.slot === slot)?.tag ?? session.selectedTag;
            writeSession({ active: true, saveId: target.saveId, selectedSlot: slot, selectedTag: tag });
            setInitialCamera(session.camera ?? null);
            uiStore.dismissLanding();
            setBootPhase('active');
            return;
          }
        } catch (err) {
          console.warn('Redline: auto-restore failed; starting a fresh session', err);
          if (cancelled) return;
          writeSession({ active: false, saveId: null });
          setLandingError(tRef.current('landing.restoreFailed'));
        }
      }
      try {
        await store.init(initialSeed());
        if (cancelled) return;
        const proj = store.getSnapshot().projection;
        const slot = session ? validSlot(proj, session.selectedSlot, session.selectedTag) : 0;
        if (slot !== 0) store.setSelected(slot);
        setInitialCamera(session?.camera ?? null);
        setBootPhase('landing');
      } catch (err) {
        if (cancelled) return;
        setBootError(err instanceof Error ? err.message : String(err));
        setBootPhase('error');
      }
    };
    void run();
    return () => { cancelled = true; };
  }, [store, bootNonce]);

  // Refresh the landing screen's save summary whenever it is visible or a save is written.
  useEffect(() => {
    if (bootPhase !== 'landing') return undefined;
    let alive = true;
    void listSaves().then((list) => { if (alive) setLandingSaves(list); }).catch(() => { if (alive) setLandingSaves([]); });
    return () => { alive = false; };
  }, [bootPhase, savesVersion]);

  useEffect(() => { if (ui.militaryOpen) setMilitaryLoaded(true); }, [ui.militaryOpen]);
  useEffect(() => {
    document.documentElement.style.setProperty('--ui-scale', String(ui.uiScale / 100));
  }, [ui.uiScale]);
  // Map-first keyboard shortcuts: Space toggles pause/auto-run, ? opens the Field Manual.
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (ev.defaultPrevented || ev.metaKey || ev.ctrlKey || ev.altKey) return;
      const target = ev.target as HTMLElement | null;
      if (target && target.closest('input, select, textarea, [contenteditable="true"]')) return;
      if (document.querySelector('[role="dialog"][aria-modal="true"], [data-testid="landing"]')) return;
      if (ev.code === 'Space') {
        ev.preventDefault();
        if (state.status === 'ready') setAutoRun((v) => !v);
      } else if (ev.key === '?') {
        ev.preventDefault();
        uiStore.openGuide();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [state.status]);

  // Keep the campaign layer synchronised with the authoritative simulation mirror.
  useEffect(() => {
    campaign.sync(state.projection, state.tick, state.header?.seed ?? initialSeed(), state.selected, state.news);
  }, [campaign, state.projection, state.tick, state.header?.seed, state.selected, state.news]);

  useEffect(() => {
    if (!autoRun) return undefined;
    const stepMs = Math.max(70, Math.round(AUTO_TICK_MS / speed));
    const started = performance.now();
    let done = 0;
    let inFlight = false;
    // Sample finer than one tick and catch up after long frames (e.g. first shader compile on a
    // software renderer) by advancing up to four days in one worker slice, so the wall-clock
    // cadence stays ≈ 1 tick / stepMs instead of silently dropping beats.
    const timer = window.setInterval(() => {
      if (inFlight) return;
      const due = Math.floor((performance.now() - started) / stepMs) - done;
      if (due <= 0) return;
      const n = Math.min(4, due);
      inFlight = true;
      done += n;
      void store.advance(n).finally(() => { inFlight = false; });
    }, Math.max(25, Math.floor(stepMs / 6)));
    return () => window.clearInterval(timer);
  }, [autoRun, speed, store]);

  useEffect(() => {
    if (state.status === 'error') setAutoRun(false);
  }, [state.status]);

  useEffect(() => {
    if (state.status !== 'ready') return;
    const latest = state.news.reduce((m, e) => Math.max(m, e.id), 0);
    const fired = state.news.filter(
      (e) => (e.key === 'news.crisis.fired' || e.key === 'news.crisis.alt') && e.id > lastCrisisSeen.current,
    );
    if (fired.length > 0) {
      lastCrisisSeen.current = Math.max(...fired.map((e) => e.id));
      setCrisisOpen(true);
      sound.play('alert');
    } else if (lastCrisisSeen.current === 0) {
      lastCrisisSeen.current = latest;
    }
  }, [state.news, state.status]);

  // UI sound settings → audio engine (master + interface / effects / ambience buses).
  useEffect(() => {
    sound.configure({
      muted: ui.soundMuted, volume: ui.soundVolume, ui: ui.uiVolume, effects: ui.effectsVolume,
      ambience: ui.ambienceVolume, music: ui.musicOn,
    });
  }, [ui.soundMuted, ui.soundVolume, ui.uiVolume, ui.effectsVolume, ui.ambienceVolume, ui.musicOn]);

  // Automation/test hooks + walkthrough pause bridge. These only expose read views and the same
  // command channel the UI uses; authoritative state stays in the simulation worker.
  useEffect(() => {
    const w = window as unknown as {
      __redlineAutoRun?: boolean;
      __redlineCampaign?: { snapshot: () => unknown; projection?: () => unknown; state?: () => unknown; cmd: (op: string, args?: Record<string, unknown>) => Promise<{ ok: boolean; code?: string }> };
      __redlineWalkthrough?: { reset: () => void };
    };
    w.__redlineAutoRun = autoRun;
    w.__redlineCampaign = {
      snapshot: () => store.getSnapshot().projection?.campaign,
      projection: () => store.getSnapshot().projection,
      state: () => store.getSnapshot(),
      cmd: (op, args) => store.campaign(op, args ?? {}),
    };
    const onPause = () => setAutoRun(false);
    window.addEventListener('redline-pause', onPause);
    return () => window.removeEventListener('redline-pause', onPause);
  }, [autoRun, store]);

  // The simulation worker treats every covered country except the player's as AI. Tell it which
  // country is currently selected.
  useEffect(() => {
    const proj = state.projection;
    if (!proj?.campaign?.loaded) return;
    const c = proj.countries.find((x) => x.slot === state.selected);
    if (c && c.tag !== lastPlayerTag.current) {
      lastPlayerTag.current = c.tag;
      void store.campaign('set_player', { tag: c.tag }, { refresh: false });
    }
  }, [state.projection, state.selected, store]);

  const ensurePersistence = useCallback(async () => {
    if (persistAsked.current) return;
    persistAsked.current = true;
    const next = await requestPersistentStorage();
    setPersistState(next);
    try { await setMeta('persistState', next); } catch { /* metadata best effort */ }
  }, []);

  const runSave = useCallback<SaveRunner>(
    async (options: { saveId: string; kind: SaveKind; name: string }) => {
      const snap = await store.snapshot();
      const result = await putSave(options, snap.header, snap.bytes);
      if (options.saveId !== 'session-latest') setSavesVersion((v) => v + 1);
      if (!result.discarded) {
        void ensurePersistence();
        const cur = store.getSnapshot();
        const proj = cur.projection;
        const selectedSlot = cur.selected;
        const tag = proj?.countries.find((c) => c.slot === selectedSlot)?.tag
          ?? proj?.campaign?.map?.activeTag
          ?? '';
        writeSession({ active: true, saveId: result.manifest.saveId, selectedSlot, selectedTag: tag });
      }
      return result;
    },
    [store, ensurePersistence],
  );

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
      .catch(() => { /* quiet autosave */ })
      .finally(() => { autosavingRef.current = false; });
  }, [state.status, state.projection, state.tick, state.tickSource, writerHeld, runSave]);

  const quickSaveNow = useCallback(() => {
    if (quickSavingRef.current || autosavingRef.current) return;
    if (bootPhaseRef.current !== 'active') return;
    if (writerHeld !== true || store.getSnapshot().status !== 'ready') return;
    quickSavingRef.current = true;
    lastQuickSaveAt.current = Date.now();
    void runSave({ saveId: 'session-latest', kind: 'autosave', name: '' })
      .catch(() => { /* quiet session autosave */ })
      .finally(() => { quickSavingRef.current = false; });
  }, [runSave, writerHeld]);

  // Quick session autosave: keeps reload loss small without writing on every fast-forward tick.
  useEffect(() => {
    if (bootPhase !== 'active' || state.status !== 'ready' || state.tickSource !== 'tick') return undefined;
    if (writerHeld !== true) return undefined;
    const wait = 1200 - (Date.now() - lastQuickSaveAt.current);
    if (wait <= 0) { quickSaveNow(); return undefined; }
    if (quickTimer.current === null) {
      quickTimer.current = window.setTimeout(() => {
        quickTimer.current = null;
        quickSaveNow();
      }, wait);
    }
    return undefined;
  }, [bootPhase, state.tick, state.tickSource, state.status, writerHeld, quickSaveNow]);

  // After loading a save from the Saves panel, make that restored state the active session.
  useEffect(() => {
    if (bootPhase !== 'active' || state.status !== 'ready' || state.tickSource !== 'restore') return undefined;
    lastQuickSaveAt.current = 0;
    const timer = window.setTimeout(() => quickSaveNow(), 250);
    return () => window.clearTimeout(timer);
  }, [bootPhase, state.tickSource, quickSaveNow]);

  // A one-time legacy import mutates campaign state without a tick: persist it promptly.
  useEffect(() => {
    const onImported = () => {
      lastQuickSaveAt.current = 0;
      window.setTimeout(() => quickSaveNow(), 120);
    };
    window.addEventListener('redline:legacy-imported', onImported);
    return () => window.removeEventListener('redline:legacy-imported', onImported);
  }, [quickSaveNow]);

  // Persist immediately when the tab is hidden/closed; fixups always land within the throttle.
  useEffect(() => {
    const saveOnHide = () => { if (bootPhaseRef.current === 'active') quickSaveNow(); };
    const onVis = () => { if (document.visibilityState === 'hidden') saveOnHide(); };
    document.addEventListener('visibilitychange', onVis);
    window.addEventListener('pagehide', saveOnHide);
    return () => {
      document.removeEventListener('visibilitychange', onVis);
      window.removeEventListener('pagehide', saveOnHide);
      if (quickTimer.current !== null) { window.clearTimeout(quickTimer.current); quickTimer.current = null; }
      if (cameraSaveTimer.current !== null) { window.clearTimeout(cameraSaveTimer.current); cameraSaveTimer.current = null; }
    };
  }, [quickSaveNow]);

  const activeTagNow = state.projection?.countries.find((c) => c.slot === state.selected)?.tag ?? campaignSnap.state.activeTag;
  useEffect(() => {
    if (bootPhase !== 'active') return;
    writeSession({ active: true, selectedSlot: state.selected, selectedTag: activeTagNow });
  }, [bootPhase, state.selected, activeTagNow]);

  const onMapCameraChange = useCallback((cam: SessionCamera) => {
    if (bootPhaseRef.current !== 'active') return;
    if (cameraSaveTimer.current !== null) window.clearTimeout(cameraSaveTimer.current);
    cameraSaveTimer.current = window.setTimeout(() => {
      cameraSaveTimer.current = null;
      writeSession({ camera: cam });
    }, 250);
  }, []);

  const handleSelectLandingSlot = useCallback((slot: number) => {
    store.setSelected(slot);
    sound.play('select');
  }, [store]);

  const handleStartNew = useCallback(async (slot: number, seed: number) => {
    if (landingBusy) return;
    setLandingError(null);
    setLandingBusy('new');
    setBootPhase('booting');
    try {
      await store.init(seed, slot);
      if (store.getSnapshot().status !== 'ready') {
        throw new Error(store.getSnapshot().errorCode ?? 'sim.error');
      }
      const proj = store.getSnapshot().projection;
      const tag = proj?.countries.find((c) => c.slot === slot)?.tag ?? '';
      if (tag) await store.campaign('set_player', { tag }, { refresh: true });
      const snap = await store.snapshot();
      await putSave({ saveId: 'session-latest', kind: 'autosave', name: '' }, snap.header, snap.bytes);
      writeSession({ active: true, saveId: 'session-latest', selectedSlot: slot, selectedTag: tag, camera: null });
      setInitialCamera(null);
      setSavesVersion((v) => v + 1);
      uiStore.dismissLanding();
      setBootPhase('active');
      uiStore.focusMap(1024, 512, 1, true);
    } catch (err) {
      const code = err instanceof Error ? err.message : String(err);
      setBootPhase('landing');
      setLandingError(t('landing.startFailed', { error: code }));
    } finally {
      setLandingBusy(null);
    }
  }, [landingBusy, store, t]);

  const handleContinue = useCallback(async () => {
    if (landingBusy) return;
    setLandingError(null);
    setLandingBusy('continue');
    try {
      let all: SaveManifest[] = [];
      try {
        all = await listSaves();
      } catch {
        // IndexedDB unavailable or blocked (e.g. locked-down WebKit): Continue starts fresh.
        all = [];
      }
      const latest = all[0] ?? null;
      if (latest) {
        const loaded = await readSave(latest.saveId);
        await store.loadSnapshot(loaded.bytes);
        const proj = store.getSnapshot().projection;
        if (store.getSnapshot().status !== 'ready' || !proj) {
          throw new Error(store.getSnapshot().errorCode ?? 'sim.error');
        }
        const session = readSession();
        const activeTag = proj.campaign?.map?.activeTag;
        const activeSlot = activeTag ? proj.countries.find((c) => c.tag === activeTag)?.slot : undefined;
        const slot = activeSlot ?? validSlot(proj, session?.selectedSlot ?? store.getSnapshot().selected, session?.selectedTag ?? '');
        store.setSelected(slot);
        writeSession({
          active: true,
          saveId: latest.saveId,
          selectedSlot: slot,
          selectedTag: proj.countries.find((c) => c.slot === slot)?.tag ?? activeTag ?? '',
        });
      } else {
        const cur = store.getSnapshot();
        const proj = cur.projection;
        const slot = cur.selected;
        const tag = proj?.countries.find((c) => c.slot === slot)?.tag ?? '';
        writeSession({ active: true, saveId: null, selectedSlot: slot, selectedTag: tag });
        lastQuickSaveAt.current = 0;
        bootPhaseRef.current = 'active';
        void quickSaveNow();
      }
      uiStore.dismissLanding();
      setBootPhase('active');
    } catch (err) {
      const code = err instanceof Error ? err.message : String(err);
      setLandingError(t('landing.continueFailed', { error: code }));
    } finally {
      setLandingBusy(null);
    }
  }, [landingBusy, store, t, quickSaveNow]);

  const readOnly = writerHeld === false;

  const selectorPanel = state.projection ? (
    <div className="panel selector-panel">
      <CountrySelector
        projection={state.projection}
        selected={state.selected}
        onSelect={(slot) => { sound.play('select'); store.setSelected(slot); }}
      />
    </div>
  ) : null;

  const unreadEvents = campaignSnap.state.events.filter((e) => !e.read).length;
  const openBell = () => {
    const latest = [...campaignSnap.state.events].reverse().find((e) => !e.read);
    if (latest) {
      campaign.markEventRead(latest.id);
      uiStore.openEvent(latest.id);
    } else {
      uiStore.setLeftSection('intelligence');
      if (tab !== 'command') setTab('command');
    }
  };

  const rightDock = (
    <aside className={`dock dock-right ${ui.rightOpen ? 'open' : 'closed'}`} data-testid="dock-right" aria-label={t('dock.military')}>
      {ui.rightOpen && (
        <div className="dock-scroll">
          <EventToasts />
          <Suspense fallback={null}><GuidancePanel /></Suspense>
          <Suspense fallback={null}><MilitaryPanel /></Suspense>
          <Controls state={state} store={store} autoRun={autoRun} onAutoRun={setAutoRun} />
          <NewsTicker state={state} />
          <Suspense fallback={null}>
            <WeeklyBrief state={state} />
            <WorldTimeline state={state} />
            <SavesPanel
              store={store}
              state={state}
              writerHeld={writerHeld}
              persistState={persistState}
              savesVersion={savesVersion}
              refreshSaves={() => setSavesVersion((v) => v + 1)}
              runSave={runSave}
            />
          </Suspense>
        </div>
      )}
      <button type="button" className="dock-edge-btn right" data-testid="toggle-right-dock" aria-label={t(ui.rightOpen ? 'dock.hideRight' : 'dock.showRight')} title={t(ui.rightOpen ? 'dock.hideRight' : 'dock.showRight')} onClick={() => uiStore.toggleRight()}>
        <Icon name={ui.rightOpen ? 'chevronRight' : 'layers'} size={15} />
      </button>
    </aside>
  );

  const leftContent = (() => {
    if (tab === 'politics') {
      return <PoliticsPanel state={state} store={store} />;
    }
    if (tab === 'diplomacy') {
      return (
        <>
          <DiplomacyInspector />
          {state.projection && <DiplomacyPanel state={state} store={store} />}
          {state.projection && <InfluencePanel state={state} store={store} />}
        </>
      );
    }
    if (tab === 'war') {
      return (
        <>
          {state.projection && <FrontPanel state={state} store={store} />}
          {state.projection && <WarPanel state={state} />}
        </>
      );
    }
    switch (ui.leftSection) {
      case 'diplomacy': return <DiplomacyInspector />;
      case 'economy': return <EconomyPanel />;
      case 'construction': return <ConstructionPanel />;
      case 'force': return <ForcePanel />;
      case 'designers': return <DesignPanel />;
      case 'market': return <MarketPanel />;
      case 'intelligence': return <IntelPanel />;
      default:
        return (
          <>
            <EventDispatchBlock />
            <GovernmentPanel />
            {state.projection && <PolicyPanel state={state} store={store} />}
            {state.projection && <InfluencePanel state={state} store={store} />}
            {state.projection && <FrontPanel state={state} store={store} />}
          </>
        );
    }
  })();

  const leftDock = (
    <aside className={`dock dock-left ${ui.leftOpen ? 'open' : 'closed'}`} data-testid="dock-left" aria-label={t('dock.contextual')}>
      {ui.leftOpen && (
        <>
          <div className="dock-head">
            {tab === 'command' ? (
              <div className="dock-tabs" role="tablist" aria-label={t('dock.sections')}>
                {LEFT_TABS.map((s) => (
                  <button
                    key={s.id}
                    type="button"
                    role="tab"
                    aria-selected={ui.leftSection === s.id}
                    className={`dock-tab ${ui.leftSection === s.id ? 'active' : ''}`}
                    data-testid={`left-tab-${s.id}`}
                    onClick={() => { uiStore.setLeftSection(s.id); sound.play('click'); }}
                  >
                    <Icon name={s.icon} size={14} />
                    <span>{t(s.key)}</span>
                  </button>
                ))}
              </div>
            ) : (
              <div className="dock-title">
                <Icon name={tab === 'politics' ? 'politics' : tab === 'diplomacy' ? 'diplomacy' : 'war'} size={15} />
                <strong>{t(tab === 'politics' ? 'tab.politics' : tab === 'diplomacy' ? 'tab.diplomacy' : 'tab.war')}</strong>
              </div>
            )}
          </div>
          <div className={`dock-scroll dock-scroll-left ${state.status === 'error' ? 'has-error' : ''}`} data-testid="dock-left-scroll">
            {state.status === 'error' && (
              <section className="panel error-panel" role="alert" data-testid="sim-error">
                {t('app.failed', { code: t(state.errorCode ?? 'sim.error') })}
              </section>
            )}
            {state.projection || tab === 'command' ? (
              <Suspense fallback={<section className="panel loading-panel">{t('app.loading')}</section>}>{leftContent}</Suspense>
            ) : (
              <section className="panel loading-panel" data-testid="loading-panel">
                {state.status === 'error' ? t('app.failed', { code: t(state.errorCode ?? 'sim.error') }) : t('app.loading')}
              </section>
            )}
          </div>
        </>
      )}
      <button type="button" className="dock-edge-btn left" data-testid="toggle-left-dock" aria-label={t(ui.leftOpen ? 'dock.hideLeft' : 'dock.showLeft')} title={t(ui.leftOpen ? 'dock.hideLeft' : 'dock.showLeft')} onClick={() => uiStore.toggleLeft()}>
        <Icon name={ui.leftOpen ? 'chevronRight' : 'layers'} size={15} />
      </button>
    </aside>
  );

  return (
    <CampaignProvider store={campaign}>
      <div className="app">
        <header className="topbar">
          <div className="brand">
            <BrandMark size={32} />
            <div className="brand-wrap">
              <h1>{t('app.title')}</h1>
              <span className="tagline">{t('brand.tagline')}</span>
            </div>
          </div>
          <nav className="tabs" aria-label={t('tabs.label')}>
            {TABS.map((item) => (
              <button
                key={item.id}
                type="button"
                className={`tab ${tab === item.id ? 'active' : ''}`}
                data-testid={item.testId}
                aria-pressed={tab === item.id}
                onClick={() => { setTab(item.id); sound.play('click'); }}
              >
                <Icon name={item.icon} size={15} />
                <span>{t(item.key)}</span>
              </button>
            ))}
          </nav>
          <div className="topbar-actions">
            <button type="button" className={`topbar-btn event-bell ${unreadEvents > 0 ? 'has-unread' : ''}`} data-testid="event-bell" aria-label={t('event.bell')} title={t('event.bell')} onClick={openBell}>
              <Icon name="crisis" size={16} />
              {unreadEvents > 0 && <span className="event-bell-count" data-testid="event-unread-count">{unreadEvents > 9 ? '9+' : unreadEvents}</span>}
            </button>
            <button type="button" className="topbar-btn" data-testid="guide-open" aria-label={t('guide.title')} title={t('guide.title')} onClick={() => { uiStore.openGuide(); sound.play('click'); }}>
              <Icon name="info" size={16} />
            </button>
            <button type="button" className={`topbar-btn ${ui.soundPanelOpen ? 'active' : ''}`} data-testid="sound-settings-toggle" aria-label={t('audio.settings')} title={t('audio.settings')} aria-pressed={ui.soundPanelOpen} onClick={() => { uiStore.toggleSoundPanel(); sound.play('click'); }}>
              <Icon name="sliders" size={16} />
            </button>
            {ui.soundPanelOpen && (
              <div className="sound-popover" data-testid="sound-popover">
                <strong className="small">{t('audio.settings')}</strong>
                <Suspense fallback={null}><SoundSettings compact testPrefix="audio" /></Suspense>
              </div>
            )}
            <button type="button" className={`topbar-btn ${ui.soundMuted ? 'muted' : ''}`} data-testid="sound-toggle" aria-label={t(ui.soundMuted ? 'sound.unmute' : 'sound.mute')} title={t(ui.soundMuted ? 'sound.unmute' : 'sound.mute')} onClick={() => { uiStore.setSoundMuted(!ui.soundMuted); sound.play('click'); }}>
              <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d="M4 9v6h4l5 4V5L8 9H4z" />
                {ui.soundMuted ? <path d="M17 9l4 6M21 9l-4 6" /> : <><path d="M16 9a4 4 0 0 1 0 6" /><path d="M18.5 6.5a8 8 0 0 1 0 11" /></>}
              </svg>
            </button>
            {installPrompt && !(typeof window !== 'undefined' && window.matchMedia?.('(display-mode: standalone)').matches) && (
              <button
                type="button"
                className="btn small"
                data-testid="pwa-install"
                aria-label={t('pwa.install')}
                title={t('pwa.install')}
                onClick={async () => {
                  const ev = installPrompt;
                  setInstallPrompt(null);
                  await ev.prompt();
                  await ev.userChoice;
                  sound.play('click');
                }}
              >
                {t('pwa.install')}
              </button>
            )}
            <button type="button" className="btn small national-center-button" data-testid="open-national-center" onClick={() => { uiStore.openNational('economy'); sound.play('click'); }}>
              <Icon name="treasury" size={14} /> {t('national.open')}
            </button>
            <button type="button" className="btn small military-center-button" data-testid="open-military-center" onClick={() => { uiStore.openMilitary(); sound.play('click'); }}>
              <Icon name="shield" size={14} /> {t('mil.open')}
            </button>
            <label className="scale-control"><span className="sr-only">{t('ui.scale')}</span><select data-testid="ui-scale" aria-label={t('ui.scale')} value={ui.uiScale} onChange={(e) => uiStore.setUiScale(Number(e.target.value))}>{[90, 100, 110, 125].map((v) => <option key={v} value={v}>{v}%</option>)}</select></label>
            <button
              type="button"
              className="btn small crisis-button"
              data-testid="crisis-desk-button"
              onClick={() => { setCrisisOpen(true); sound.play('click'); }}
            >
              <Icon name="crisis" size={14} />
              {t('news.crisisDesk')}
            </button>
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
          </div>
        </header>

        {readOnly && (
          <div className="banner readonly" role="status" data-testid="read-only-banner">
            {t('saves.readOnly')}
          </div>
        )}

        {!online && (
          <div className="banner offline-banner" role="status" data-testid="offline-badge">
            {t('pwa.offline')}
          </div>
        )}

        <Hud state={state} />

        {tab === 'tokens' ? (
          <main className="layout single">
            <Suspense fallback={<section className="panel loading-panel">{t('app.loading')}</section>}>
              <TokenLab />
            </Suspense>
          </main>
        ) : (
          <>
            <div className="map-toolrow">
              {selectorPanel}
              <div className="map-toolrow-right">
                <button type="button" className={`btn small ${autoRun ? 'active' : ''}`} data-testid="topbar-auto" onClick={() => setAutoRun((v) => !v)} disabled={state.status !== 'ready'}>
                  <Icon name={autoRun ? 'pause' : 'play'} size={12} /> {autoRun ? t('controls.autoOn') : t('controls.autoOff')}
                </button>
                <div className="speed-group segmented" role="group" aria-label={t('controls.speed')}>
                  {[1, 2, 4].map((sp) => (
                    <button key={sp} type="button" className={`chip ${speed === sp ? 'active' : ''}`} data-testid={`speed-${sp}`} aria-pressed={speed === sp} onClick={() => setSpeed(sp)}>
                      {sp}×
                    </button>
                  ))}
                </div>
              </div>
            </div>
            <main className="map-workspace" data-testid="map-workspace">
              {state.projection ? (
                <MapView
                  projection={state.projection}
                  selected={state.selected}
                  onSelect={(slot) => { store.setSelected(slot); }}
                  onInspectCountry={(c) => { uiStore.openCountry(c.t); }}
                  onBattleOpen={() => uiStore.openBattle(true)}
                  initialCamera={initialCamera}
                  onCameraChange={onMapCameraChange}
                />
              ) : (
                <section className="panel loading-panel" data-testid="loading-panel">
                  {state.status === 'error' ? t('app.failed', { code: t(state.errorCode ?? 'sim.error') }) : t('app.loading')}
                </section>
              )}
              <div className="workspace-docks">
                {leftDock}
                {rightDock}
              </div>
              {state.projection && <Suspense fallback={null}><CommandBar /></Suspense>}
            </main>
            <Suspense fallback={null}><EventCenter /></Suspense>
            <Suspense fallback={null}><CharacterInspectorOverlay ui={ui} /></Suspense>
            <Suspense fallback={null}><BattleInspector /></Suspense>
          </>
        )}

        {militaryLoaded && (
          <Suspense fallback={null}>
            <MilitaryCommandCenter open={ui.militaryOpen} />
          </Suspense>
        )}
        <Suspense fallback={null}><NationalCommandCenter state={state} store={store} /></Suspense>
        <Suspense fallback={null}><CrisisDeskModal state={state} open={crisisOpen} onClose={() => setCrisisOpen(false)} /></Suspense>
        <Suspense fallback={null}>
          <GameGuide />
          <First30Days state={state} store={store} />
        </Suspense>
        {bootPhase === 'landing' && ui.landingOpen && (
          <Suspense fallback={<div className="landing-backdrop" data-testid="landing-loading" />}>
            <LandingScreen
              state={state}
              store={store}
              saves={landingSaves}
              busy={landingBusy}
              error={landingError}
              onSelectSlot={handleSelectLandingSlot}
              onStartNew={handleStartNew}
              onContinue={handleContinue}
            />
          </Suspense>
        )}
        {(bootPhase === 'booting' || bootPhase === 'restoring' || bootPhase === 'error') && (
          <Suspense fallback={<div className="startup-backdrop" data-testid="startup-loading" />}>
            <StartupScreen
              state={state}
              error={bootPhase === 'error' ? bootError : null}
              onRetry={() => { setBootError(null); setBootNonce((v) => v + 1); }}
              onDismissError={bootPhase === 'error' ? () => { setBootError(null); setBootNonce((v) => v + 1); } : undefined}
            />
          </Suspense>
        )}
      </div>
    </CampaignProvider>
  );
}

export function App() {
  return (
    <I18nProvider>
      <AppInner />
    </I18nProvider>
  );
}
