import { lazy, Suspense, useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { I18nProvider, useI18n, type Locale } from './i18n';
import { MapView } from './map/MapView';
import { AUTOSAVE_SLOTS, getMeta, putSave, setMeta, type SaveKind } from './saves/db';
import { requestSaveLease, type SaveLease } from './saves/lease';
import { currentPersistState, requestPersistentStorage, type PersistState } from './saves/persistence';
import { MirrorStore } from './sim/mirror';
import { Controls } from './ui/Controls';
import { CountrySelector } from './ui/CountrySelector';
import { CrisisDeskModal } from './ui/CrisisDeskModal';
import { DiplomacyPanel } from './ui/DiplomacyPanel';
import { FrontPanel } from './ui/FrontPanel';
import { Hud } from './ui/Hud';
import { InfluencePanel } from './ui/InfluencePanel';
import { NewsTicker } from './ui/NewsTicker';
import { PolicyPanel } from './ui/PolicyPanel';
import { PoliticsPanel } from './ui/PoliticsPanel';
import { SavesPanel, type SaveRunner } from './ui/SavesPanel';
import { WarPanel } from './ui/WarPanel';
import { WeeklyBrief } from './ui/WeeklyBrief';
import { WorldTimeline } from './ui/WorldTimeline';
import { BrandMark } from './ui/brandMark';
import { Icon, type IconName } from './ui/icons';
import { CampaignStore } from './campaign/store';
import { CampaignProvider } from './campaign/CampaignContext';
import { GovernmentPanel } from './ui/GovernmentPanel';
import { DiplomacyInspector } from './ui/DiplomacyInspector';
import { ConstructionPanel, EconomyPanel } from './ui/EconomyPanel';
import { MilitaryPanel } from './ui/MilitaryPanel';
import { CommandBar } from './ui/CommandBar';
import { BattleInspector } from './ui/BattleInspector';
import { GuidancePanel } from './ui/GuidancePanel';
import { EventCenter, EventToasts } from './ui/EventCenter';
import { CharacterInspectorOverlay } from './ui/CharacterInspector';
import { uiStore, useUi, type LeftSection } from './ui/uiState';
import { EventDispatchBlock } from './ui/DispatchBlock';
import { First30Days, GameGuide, LandingScreen } from './ui/Guide';
import { SoundSettings } from './ui/SoundSettings';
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
const ForcePanel = lazy(() => import('./ui/ForcePanel').then((m) => ({ default: m.ForcePanel })));
const DesignPanel = lazy(() => import('./ui/DesignPanel').then((m) => ({ default: m.DesignPanel })));
const MarketPanel = lazy(() => import('./ui/MarketPanel').then((m) => ({ default: m.MarketPanel })));
const IntelPanel = lazy(() => import('./ui/IntelPanel').then((m) => ({ default: m.IntelPanel })));
const MilitaryCommandCenter = lazy(() => import('./ui/military/MilitaryCommandCenter').then((m) => ({ default: m.default })));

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
  const persistAsked = useRef(false);
  const leaseRef = useRef<SaveLease | null>(null);
  const prevTickRef = useRef<number | null>(null);
  const autosavingRef = useRef(false);
  const lastCrisisSeen = useRef(0);
  const lastPlayerTag = useRef<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    void store.init(initialSeed());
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
  }, [store, campaign]);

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
      __redlineCampaign?: { snapshot: () => unknown; cmd: (op: string, args?: Record<string, unknown>) => Promise<{ ok: boolean; code?: string }> };
      __redlineWalkthrough?: { reset: () => void };
    };
    w.__redlineAutoRun = autoRun;
    w.__redlineCampaign = {
      snapshot: () => store.getSnapshot().projection?.campaign,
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
      setSavesVersion((v) => v + 1);
      if (!result.discarded) void ensurePersistence();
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
          <GuidancePanel />
          <MilitaryPanel />
          <Controls state={state} store={store} autoRun={autoRun} onAutoRun={setAutoRun} />
          <NewsTicker state={state} />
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
                <SoundSettings compact testPrefix="audio" />
              </div>
            )}
            <button type="button" className={`topbar-btn ${ui.soundMuted ? 'muted' : ''}`} data-testid="sound-toggle" aria-label={t(ui.soundMuted ? 'sound.unmute' : 'sound.mute')} title={t(ui.soundMuted ? 'sound.unmute' : 'sound.mute')} onClick={() => { uiStore.setSoundMuted(!ui.soundMuted); sound.play('click'); }}>
              <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d="M4 9v6h4l5 4V5L8 9H4z" />
                {ui.soundMuted ? <path d="M17 9l4 6M21 9l-4 6" /> : <><path d="M16 9a4 4 0 0 1 0 6" /><path d="M18.5 6.5a8 8 0 0 1 0 11" /></>}
              </svg>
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
              {state.projection && <CommandBar />}
            </main>
            <EventCenter />
            <CharacterInspectorOverlay ui={ui} />
            <BattleInspector />
          </>
        )}

        {militaryLoaded && (
          <Suspense fallback={null}>
            <MilitaryCommandCenter open={ui.militaryOpen} />
          </Suspense>
        )}
        <CrisisDeskModal state={state} open={crisisOpen} onClose={() => setCrisisOpen(false)} />
        <GameGuide />
        <First30Days state={state} store={store} />
        <LandingScreen state={state} store={store} />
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
