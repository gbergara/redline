// Self-teaching layer: landing screen (Continue / New Game / Game Guide), searchable Game Guide
// with glossary + contextual links, and the skippable First 30 Days walkthrough driven by live
// projection values and the real worker commands.

import { useEffect, useMemo, useState } from 'react';
import { useCampaign } from '../campaign/CampaignContext';
import { useI18n } from '../i18n';
import type { MirrorState, MirrorStore } from '../sim/mirror';
import type { CampaignProjection, CountrySystemsView, OfferView } from '../campaign/systems/types';
import { sound } from '../audio/sound';
import { uiStore, useUi, type LeftSection } from './uiState';
import { listSaves, readSave } from '../saves/db';
import { Icon } from './icons';
import { BrandMark } from './brandMark';
import { SoundSettings } from './SoundSettings';
import { Flag } from './Flag';

interface Chapter { id: string; titleKey: string; bodyKeys: string[]; links?: Array<{ section: LeftSection; key: string }> }

export const GUIDE_CHAPTERS: Chapter[] = [
  { id: 'overview', titleKey: 'guide.ch.overview', bodyKeys: ['guide.overview.p1', 'guide.overview.p2', 'guide.overview.p3'] },
  { id: 'map', titleKey: 'guide.ch.map', bodyKeys: ['guide.map.p1', 'guide.map.p2', 'guide.map.p3', 'guide.map.p4'] },
  { id: 'budget', titleKey: 'guide.ch.budget', bodyKeys: ['guide.budget.p1', 'guide.budget.p2'], links: [{ section: 'economy', key: 'left.economy' }] },
  { id: 'force', titleKey: 'guide.ch.force', bodyKeys: ['guide.force.p1', 'guide.force.p2', 'guide.force.p3'], links: [{ section: 'force', key: 'left.force' }] },
  { id: 'market', titleKey: 'guide.ch.market', bodyKeys: ['guide.market.p1', 'guide.market.p2', 'guide.market.p3', 'guide.market.p4'], links: [{ section: 'market', key: 'left.market' }] },
  { id: 'designers', titleKey: 'guide.ch.designers', bodyKeys: ['guide.designers.p1', 'guide.designers.p2', 'guide.designers.p3'], links: [{ section: 'designers', key: 'left.designers' }] },
  { id: 'military', titleKey: 'guide.ch.military', bodyKeys: ['guide.military.p1', 'guide.military.p2', 'guide.military.p3'] },
  { id: 'battle', titleKey: 'guide.ch.battle', bodyKeys: ['guide.battle.p1', 'guide.battle.p2', 'guide.battle.p3'] },
  { id: 'exercise', titleKey: 'guide.ch.exercise', bodyKeys: ['guide.exercise.p1'] },
  { id: 'intel', titleKey: 'guide.ch.intel', bodyKeys: ['guide.intel.p1', 'guide.intel.p2', 'guide.intel.p3'], links: [{ section: 'intelligence', key: 'left.intelligence' }] },
  { id: 'research', titleKey: 'guide.ch.research', bodyKeys: ['guide.research.p1', 'guide.research.p2'], links: [{ section: 'force', key: 'left.force' }] },
  { id: 'glossary', titleKey: 'guide.ch.glossary', bodyKeys: ['guide.glossary.intro'] },
];

const GLOSSARY_KEYS: string[] = ['template', 'formation', 'readiness', 'stockpile', 'reserve', 'contract', 'escrow', 'shipment', 'embargo', 'designer', 'module', 'prototype', 'production_line', 'network', 'confidence', 'reliability', 'research', 'decision', 'battle_advantage', 'posture', 'orders', 'supply', 'reinforcement', 'air_support'];
export const GLOSSARY: Array<{ termKey: string; defKey: string }> = GLOSSARY_KEYS.map((k) => ({ termKey: `glossary.${k}`, defKey: `glossary.${k}.def` }));

export function GameGuide() {
  const ui = useUi();
  if (!ui.guideOpen) return null;
  return <GuideModal />;
}

function GuideModal() {
  const { t } = useI18n();
  const ui = useUi();
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => { if (ev.key === 'Escape' && !document.querySelector('.infotip.open')) { ev.preventDefault(); uiStore.closeGuide(); } };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
  const q = ui.guideQuery.trim().toLowerCase();
  const chapters = useMemo(() => {
    if (!q) return GUIDE_CHAPTERS;
    return GUIDE_CHAPTERS.filter((ch) => [t(ch.titleKey), ...ch.bodyKeys.map((k) => t(k))].some((s) => s.toLowerCase().includes(q)));
  }, [q, t]);
  const glossary = useMemo(() => {
    if (!q) return GLOSSARY;
    return GLOSSARY.filter((g) => `${t(g.termKey)} ${t(g.defKey)}`.toLowerCase().includes(q));
  }, [q, t]);
  const active = GUIDE_CHAPTERS.find((c) => c.id === ui.guideChapter) ?? GUIDE_CHAPTERS[0];
  // Chapter navigation behaves like tabs when browsing; search shows every matching chapter.
  const visibleChapters = q ? chapters : [active];
  const openLink = (section: LeftSection) => {
    uiStore.setLeftSection(section);
    uiStore.closeGuide();
    uiStore.dismissLanding();
  };
  return (
    <div className="guide-backdrop" role="dialog" aria-modal="true" aria-label={t('guide.title')} data-testid="guide-modal">
      <div className="guide-modal">
        <header className="guide-head">
          <div>
            <span className="guide-eyebrow">{t('guide.eyebrow')}</span>
            <h2>{t('guide.title')}</h2>
          </div>
          <div className="guide-head-actions">
            <button type="button" className="btn small primary" data-testid="guide-start-walkthrough" onClick={() => { sound.play('click'); uiStore.openWalkthrough(); }}>
              <Icon name="play" size={13} /> {t('guide.startWalkthrough')}
            </button>
            <button type="button" className="btn small" data-testid="guide-close" onClick={() => { sound.play('click'); uiStore.closeGuide(); }}>
              <Icon name="close" size={13} /> {t('common.close')}
            </button>
          </div>
        </header>
        <div className="guide-body">
          <aside className="guide-nav">
            <label className="field guide-search">
              <span>{t('guide.search')}</span>
              <input type="search" value={ui.guideQuery} data-testid="guide-search" placeholder={t('guide.searchPlaceholder')} onChange={(e) => uiStore.setGuideQuery(e.target.value)} />
            </label>
            <nav aria-label={t('guide.chapters')}>
              {GUIDE_CHAPTERS.map((ch) => (
                <button key={ch.id} type="button" className={`guide-chapter ${ui.guideChapter === ch.id ? 'active' : ''}`} data-testid={`guide-chapter-${ch.id}`} onClick={() => uiStore.setGuideChapter(ch.id)}>
                  {t(ch.titleKey)}
                </button>
              ))}
            </nav>
          </aside>
          <section className="guide-content" data-testid="guide-content">
            {chapters.length === 0 && <p className="muted">{t('guide.noResults')}</p>}
            {visibleChapters.map((ch) => (
              <article key={ch.id} className="guide-article" data-testid={`guide-article-${ch.id}`}>
                <h3>{t(ch.titleKey)}</h3>
                {ch.bodyKeys.map((k) => <p key={k}>{t(k)}</p>)}
                {ch.id === 'overview' && (
                  <div className="guide-callout">
                    <strong>{t('guide.actionFormula')}</strong>
                    <span>{t('guide.actionFormulaBody')}</span>
                  </div>
                )}
                {ch.links && (
                  <div className="guide-links">
                    {ch.links.map((l) => (
                      <button key={l.section} type="button" className="btn small" data-testid={`guide-link-${l.section}`} onClick={() => openLink(l.section)}>
                        <Icon name="arrowRight" size={12} /> {t('guide.open')} {t(l.key)}
                      </button>
                    ))}
                  </div>
                )}
                {ch.id === 'exercise' && <FieldExercise />}
                {ch.id === 'glossary' && (
                  <dl className="guide-glossary">
                    {glossary.map((g) => (
                      <div key={g.termKey} data-testid={`glossary-${g.termKey}`}>
                        <dt>{t(g.termKey)}</dt>
                        <dd>{t(g.defKey)}</dd>
                      </div>
                    ))}
                  </dl>
                )}
              </article>
            ))}
          </section>
        </div>
        <footer className="guide-foot muted small">{t('guide.foot', { chapter: t(active.titleKey) })}</footer>
      </div>
    </div>
  );
}

/** Landing screen shown on every fresh page load: Continue, New Game, Game Guide, sound settings. */
export function LandingScreen(props: { state: MirrorState; store: MirrorStore }) {
  const { t, date, money } = useI18n();
  const ui = useUi();
  const [seed, setSeed] = useState('42');
  const [busy, setBusy] = useState(false);
  const [continuing, setContinuing] = useState(false);
  if (!ui.landingOpen) return null;
  const { state, store } = props;
  const ready = state.status === 'ready';
  const camp = state.projection?.campaign;
  const tag = state.projection?.countries.find((c) => c.slot === state.selected)?.tag ?? 'USA';
  const view = camp?.loaded ? camp.countries?.[tag] : undefined;
  const pack = state.projection ? { packId: camp?.packId ?? '', latest: camp?.latestHistoricalDate ?? '', today: camp?.today ?? '' } : null;
  // Continue resumes the latest save (campaign state lives in the sealed snapshot; nothing
  // campaign-related is stored in localStorage). Without saves it starts a fresh session.
  const continueGame = async () => {
    if (busy || continuing) return;
    setContinuing(true);
    try {
      try {
        const [latest] = await listSaves();
        if (latest) {
          const loaded = await readSave(latest.saveId);
          await store.loadSnapshot(loaded.bytes);
        }
      } catch {
        // no IndexedDB / no saves: continue with the fresh session
      }
      sound.play('click');
      uiStore.dismissLanding();
    } finally {
      setContinuing(false);
    }
  };
  const newGame = async () => {
    if (busy) return;
    setBusy(true);
    try {
      const n = Number.parseInt(seed, 10);
      await store.init(Number.isFinite(n) && n >= 0 ? n : 42);
      sound.play('click');
      uiStore.dismissLanding();
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="landing-backdrop" role="dialog" aria-modal="true" aria-label={t('landing.title')} data-testid="landing">
      <div className="landing-panel">
        <div className="landing-brand">
          <BrandMark size={64} />
          <div>
            <span className="landing-eyebrow">{t('landing.eyebrow')}</span>
            <h1>{t('landing.title')}</h1>
            <p className="landing-tagline">{t('brand.tagline')}</p>
          </div>
        </div>
        <p className="landing-lead">{t('landing.lead')}</p>
        {pack && ready && (
          <div className="landing-status">
            <span><Flag tag={tag} size={18} /> {t(`country.${tag}`)}</span>
            <span>{t('landing.dateLine', { date: date(state.tick) })}</span>
            {view && <span>{t('landing.budgetLine', { value: money(view.budgetCents, true) })}</span>}
          </div>
        )}
        <div className="landing-actions">
          <button type="button" className="btn primary landing-btn" data-testid="landing-continue" disabled={!ready || continuing} onClick={() => void continueGame()}>
            <Icon name="play" size={16} /> {t('landing.continue')}
          </button>
          <div className="landing-new">
            <label className="field landing-seed">
              <span>{t('controls.seed')}</span>
              <input type="number" inputMode="numeric" value={seed} data-testid="landing-seed" onChange={(e) => setSeed(e.target.value)} />
            </label>
            <button type="button" className="btn landing-btn" data-testid="landing-new-game" disabled={busy || !ready} onClick={() => void newGame()}>
              <Icon name="refresh" size={15} /> {t('landing.newGame')}
            </button>
          </div>
          <button type="button" className="btn landing-btn" data-testid="landing-guide" onClick={() => { sound.play('click'); uiStore.openGuide('overview'); }}>
            <Icon name="info" size={15} /> {t('landing.guide')}
          </button>
          <button type="button" className="btn landing-btn" data-testid="landing-walkthrough" onClick={() => { sound.play('click'); uiStore.openWalkthrough(); }}>
            <Icon name="compassNorth" size={15} /> {t('landing.walkthrough')}
          </button>
        </div>
        <div className="landing-sound">
          <span className="landing-section-label">{t('audio.settings')}</span>
          <SoundSettings testPrefix="landing-audio" />
        </div>
        {pack && (
          <p className="landing-foot muted small">
            {t('landing.packFoot', { pack: pack.packId || '—', latest: pack.latest || '—' })}
          </p>
        )}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Field Exercise — optional interactive tutorial checklist for map control, orders, planning,
// battle reading and time control. Status is read from live campaign state; actions close the
// guide where needed so the player performs the real map interaction themselves.
// ---------------------------------------------------------------------------------------------

const EX_KEY = 'redline.exercise.v1';

interface ExProgress { opsBase: string[] | null; tickBase: number | null; planStarted: boolean; battleSeen: boolean; selectDone: boolean }

function loadExercise(initialOps: string[], tick: number): ExProgress {
  try {
    const raw = window.localStorage.getItem(EX_KEY);
    if (raw) {
      const p = JSON.parse(raw) as Partial<ExProgress>;
      return {
        opsBase: Array.isArray(p.opsBase) ? p.opsBase.filter((x): x is string => typeof x === 'string') : initialOps,
        tickBase: typeof p.tickBase === 'number' ? p.tickBase : tick,
        planStarted: !!p.planStarted,
        battleSeen: !!p.battleSeen || window.localStorage.getItem('redline.battle.seen') === '1',
        selectDone: !!p.selectDone,
      };
    }
  } catch { /* ignore */ }
  return { opsBase: initialOps, tickBase: tick, planStarted: false, battleSeen: window.localStorage.getItem('redline.battle.seen') === '1', selectDone: false };
}

function FieldExercise() {
  const { t, pct } = useI18n();
  const ui = useUi();
  const { store, snap } = useCampaign();
  const proj = snap.projection;
  const activeTag = snap.state.activeTag;
  const currentOps = Object.keys(snap.state.operations ?? {});
  const [ex, setEx] = useState<ExProgress>(() => loadExercise(currentOps, snap.tick));
  useEffect(() => { try { window.localStorage.setItem(EX_KEY, JSON.stringify(ex)); } catch { /* ignore */ } }, [ex]);
  const update = (patch: Partial<ExProgress>) => {
    const next = { ...ex, ...patch };
    setEx(next);
    try { window.localStorage.setItem(EX_KEY, JSON.stringify(next)); } catch { /* ignore */ }
  };
  const activeUnits = Object.values(snap.state.units).filter((u) => u.tag === activeTag).sort((a, b) => a.id.localeCompare(b.id));
  const firstUnit = activeUnits[0];
  const ordered = activeUnits.some((u) => !!u.order || u.orderQueue.length > 0);
  const selected = snap.selectedUnitIds.length > 0 || !!snap.selectedArmyId;
  const newOperation = currentOps.some((id) => !(ex.opsBase ?? []).includes(id));
  const planned = ex.planStarted || newOperation || snap.mode === 'plan' || snap.planDraft.length > 0;
  const battleSeen = ex.battleSeen || ui.battleOpen || (() => { try { return window.localStorage.getItem('redline.battle.seen') === '1'; } catch { return false; } })();
  const advanced = ex.tickBase !== null && snap.tick > ex.tickBase;
  const front = proj?.fronts[0];
  const steps: Array<{ id: string; done: boolean; titleKey: string; bodyKey: string; actionKey: string; testId: string; run: () => void; disabled?: boolean }> = [
    {
      id: 'select', done: selected || ex.selectDone, titleKey: 'exercise.select.title', bodyKey: 'exercise.select.body', actionKey: 'exercise.select.action', testId: 'exercise-select',
      disabled: !firstUnit, run: () => { update({ selectDone: true }); if (firstUnit) { store.selectUnit(firstUnit.id); uiStore.focusMap(firstUnit.x, firstUnit.y, 4.4); } },
    },
    {
      id: 'order', done: ordered, titleKey: 'exercise.order.title', bodyKey: 'exercise.order.body', actionKey: 'exercise.order.action', testId: 'exercise-order',
      disabled: !firstUnit, run: () => { if (firstUnit) { store.selectUnit(firstUnit.id); store.setMode('move'); uiStore.closeGuide(); uiStore.focusMap(firstUnit.x, firstUnit.y, 3.8); } },
    },
    {
      id: 'plan', done: planned, titleKey: 'exercise.plan.title', bodyKey: 'exercise.plan.body', actionKey: 'exercise.plan.action', testId: 'exercise-plan',
      run: () => { update({ planStarted: true }); store.setMode('plan'); uiStore.closeGuide(); sound.play('click'); },
    },
    {
      id: 'battle', done: battleSeen, titleKey: 'exercise.battle.title', bodyKey: 'exercise.battle.body', actionKey: 'exercise.battle.action', testId: 'exercise-battle',
      disabled: !front, run: () => { uiStore.closeGuide(); uiStore.openBattle(true); sound.play('click'); },
    },
    {
      id: 'advance', done: advanced, titleKey: 'exercise.advance.title', bodyKey: 'exercise.advance.body', actionKey: 'exercise.advance.action', testId: 'exercise-advance',
      run: () => { void store.advance(1); },
    },
  ];
  const doneCount = steps.filter((st) => st.done).length;
  const reset = () => {
    try { window.localStorage.removeItem(EX_KEY); window.localStorage.removeItem('redline.battle.seen'); } catch { /* ignore */ }
    store.setMode('default');
    setEx({ opsBase: currentOps, tickBase: snap.tick, planStarted: false, battleSeen: false, selectDone: false });
  };
  const advantage = front && proj ? (() => {
    // Display live advantage in the exercise footer so the step "read the battle" has context.
    return null;
  })() : null;
  void advantage; void pct;
  return (
    <div className="field-exercise" data-testid="field-exercise">
      <div className="exercise-head">
        <div>
          <strong>{t('exercise.title')}</strong>
          <span className="muted small" data-testid="exercise-progress-text">{t('exercise.progress', { done: doneCount, total: steps.length })}</span>
        </div>
        <button type="button" className="btn small ghost" data-testid="exercise-reset" onClick={reset}>{t('exercise.reset')}</button>
      </div>
      <div className="exercise-progress" data-testid="exercise-progress"><i style={{ width: `${Math.round((doneCount / steps.length) * 100)}%` }} /></div>
      <ul className="exercise-list">
        {steps.map((st) => (
          <li key={st.id} className={`exercise-step ${st.done ? 'done' : ''}`} data-testid={`exercise-step-${st.id}`} data-done={st.done ? '1' : '0'}>
            <span className="exercise-check" aria-hidden="true">{st.done ? '✓' : '○'}</span>
            <div className="exercise-copy">
              <strong>{t(st.titleKey)}</strong>
              <p>{t(st.bodyKey)}</p>
            </div>
            <button type="button" className={`btn small ${st.done ? '' : 'primary'}`} data-testid={st.testId} disabled={st.disabled} onClick={st.run}>
              {t(st.done ? 'exercise.redo' : st.actionKey)}
            </button>
          </li>
        ))}
      </ul>
      <p className="muted small exercise-foot">{t('exercise.foot', { tag: activeTag })}</p>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// First 30 Days walkthrough
// ---------------------------------------------------------------------------------------------

const WALK_KEY = 'redline.walkthrough.v1';
const STEP_IDS = ['pause', 'map', 'budget', 'research', 'formation', 'shortage', 'procure', 'advance', 'check'] as const;
type WalkStepId = (typeof STEP_IDS)[number];

interface WalkProgress { step: number; flags: string[]; tickBase: number | null; startTick: number; formationId: string | null }

function loadWalk(): WalkProgress {
  try {
    const raw = window.localStorage.getItem(WALK_KEY);
    if (raw) {
      const p = JSON.parse(raw) as Partial<WalkProgress>;
      return {
        step: Math.max(0, Math.min(STEP_IDS.length - 1, Math.trunc(p.step ?? 0))),
        flags: Array.isArray(p.flags) ? p.flags.filter((f): f is string => typeof f === 'string') : [],
        tickBase: typeof p.tickBase === 'number' ? p.tickBase : null,
        startTick: typeof p.startTick === 'number' ? p.startTick : 0,
        formationId: typeof p.formationId === 'string' ? p.formationId : null,
      };
    }
  } catch { /* ignore */ }
  return { step: 0, flags: [], tickBase: null, startTick: 0, formationId: null };
}

function bestOffer(view: CountrySystemsView | undefined, category: string | null, tag: string): OfferView | undefined {
  if (!view || !category) return undefined;
  // Only foreign sellers can supply a shortage; own offers are already our own stock.
  return view.offers.filter((o) => o.category === category && o.sellable > 0 && !o.embargoed && o.seller !== tag)
    .sort((a, b) => (a.unitPriceCents - b.unitPriceCents) || a.id.localeCompare(b.id))[0];
}
function shortageCategory(formation: CountrySystemsView['formations'][number] | undefined, view: CountrySystemsView | undefined, tag: string) {
  const short = (formation?.readiness.categories ?? []).filter((c) => c.short > 0);
  return short.find((c) => !!bestOffer(view, c.category, tag)) ?? short[0] ?? formation?.readiness.categories[0] ?? null;
}
function firstShortageFormation(view: CountrySystemsView | undefined, tag: string) {
  const list = view?.formations ?? [];
  // Prefer a formation whose shortage can actually be sourced from a foreign offer.
  return list.find((f) => f.readiness.categories.some((c) => c.short > 0 && bestOffer(view, c.category, tag)))
    ?? list.find((f) => f.readiness.categories.some((c) => c.short > 0)) ?? list[0];
}

/** Skippable guided first 30 days using live projection values and the real worker commands. */
export function First30Days(props: { state: MirrorState; store: MirrorStore }) {
  const { t, money, date, pct } = useI18n();
  const ui = useUi();
  const { state, store } = props;
  const [prog, setProg] = useState<WalkProgress>(loadWalk);
  const [before, setBefore] = useState<{ id: string; readiness: number } | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    try { window.localStorage.setItem(WALK_KEY, JSON.stringify(prog)); } catch { /* ignore */ }
  }, [prog]);
  if (!ui.walkOpen) return null;

  const camp: CampaignProjection | undefined = state.projection?.campaign;
  const tag = state.projection?.countries.find((c) => c.slot === state.selected)?.tag ?? 'USA';
  const view: CountrySystemsView | undefined = camp?.loaded ? camp.countries?.[tag] : undefined;
  const stepId: WalkStepId = STEP_IDS[prog.step] ?? 'pause';
  const hasFlag = (f: string) => prog.flags.includes(f);
  const addFlag = (f: string) => setProg((p) => (p.flags.includes(f) ? p : { ...p, flags: [...p.flags, f] }));
  const formation = (prog.formationId ? view?.formations.find((f) => f.id === prog.formationId) : undefined) ?? firstShortageFormation(view, tag);
  const shortage = shortageCategory(formation, view, tag);
  const offer = bestOffer(view, shortage?.category ?? null, tag);
  const activeContract = formation ? view?.contracts.find((c) => c.buyerTag === tag && c.destinationFormationId === formation.id && c.status === 'active') : undefined;
  const deliveredContract = formation ? view?.contracts.find((c) => c.buyerTag === tag && c.destinationFormationId === formation.id) : undefined;
  const research = view?.research.current ?? null;
  const tech = research ? camp?.catalog?.techs.find((x) => x.id === research) : undefined;

  const command = async (op: string, args: Record<string, unknown>) => {
    if (busy) return;
    setBusy(true);
    try { await store.campaign(op, args); } finally { setBusy(false); }
  };

  const advanceTo = (next: number) => {
    sound.play('click');
    setProg((p) => {
      const target = Math.max(0, Math.min(STEP_IDS.length - 1, next));
      return { ...p, step: target, tickBase: STEP_IDS[target] === 'advance' && p.tickBase === null ? state.tick : p.tickBase };
    });
  };
  const restart = () => { setBefore(null); setProg({ step: 0, flags: [], tickBase: null, startTick: state.tick, formationId: null }); };
  const skip = () => { sound.play('click'); uiStore.closeWalkthrough(); };

  const startResearch = async () => {
    const avail = camp?.catalog?.techs.find((x) => !view?.techs.includes(x.id) && x.prerequisites.every((p) => view?.techs.includes(p)));
    if (avail) await command('set_research', { tag, tech: avail.id });
  };

  const signOrder = async () => {
    if (!offer || !shortage || !formation) return;
    const qty = Math.min(shortage.short, offer.sellable, Math.max(1, Math.floor(view!.budgetCents / 4 / offer.unitPriceCents)));
    if (qty <= 0) return;
    await command('sign_contract', { buyer: tag, offer: offer.id, qty, destination: formation.id });
    addFlag('ordered');
  };

  const steps: Record<WalkStepId, { done: boolean; body: React.ReactNode; action?: React.ReactNode }> = {
    pause: {
      done: !window.__redlineAutoRun,
      body: <p>{t('walk.pause.body', { date: date(state.tick), tick: state.tick })}</p>,
      action: <button type="button" className="btn small primary" data-testid="walk-action-pause" onClick={() => { window.dispatchEvent(new CustomEvent('redline-pause')); addFlag('paused'); }}>{t('walk.pause.action')}</button>,
    },
    map: {
      done: hasFlag('map'),
      body: <p>{t('walk.map.body', { country: t(`country.${tag}`) })}</p>,
      action: <button type="button" className="btn small" data-testid="walk-action-map" onClick={() => {
        addFlag('map');
        uiStore.focusMap(1024, 512, 2.6);
      }}>{t('walk.map.action')}</button>,
    },
    budget: {
      done: hasFlag('budget') || ui.leftSection === 'economy',
      body: <p>{t('walk.budget.body', { budget: view ? money(view.budgetCents, true) : '—', income: view ? money(view.incomePerDay, true) : '—' })}</p>,
      action: <button type="button" className="btn small" data-testid="walk-action-budget" onClick={() => { addFlag('budget'); uiStore.setLeftSection('economy'); }}>{t('walk.budget.action')}</button>,
    },
    research: {
      done: research !== null,
      body: (
        <div>
          <p>{t('walk.research.body', { days: tech?.days ?? '—' })}</p>
          <p className="walk-live" data-testid="walk-research-live">{research ? t('walk.research.live', { tech: t(tech?.nameKey ?? research), progress: view?.research.progress[research] ?? 0, days: tech?.days ?? 0 }) : t('walk.research.none')}</p>
        </div>
      ),
      action: research === null
        ? <button type="button" className="btn small primary" data-testid="walk-action-research" disabled={busy} onClick={() => void startResearch()}>{t('walk.research.action')}</button>
        : <button type="button" className="btn small" onClick={() => uiStore.setLeftSection('force')}>{t('walk.openForce')}</button>,
    },
    formation: {
      done: hasFlag('formation') || ui.leftSection === 'force',
      body: <p>{t('walk.formation.body', { id: formation?.id ?? '—', rev: formation?.templateRev ?? 1 })}</p>,
      action: <button type="button" className="btn small" data-testid="walk-action-formation" onClick={() => { addFlag('formation'); uiStore.setLeftSection('force'); if (formation) uiStore.inspectFormation(formation.id); }}>{t('walk.formation.action')}</button>,
    },
    shortage: {
      done: hasFlag('shortage') || (!!formation && before?.id === formation.id),
      body: (
        <div>
          <p>{t('walk.shortage.body')}</p>
          {formation && (
            <ul className="walk-list" data-testid="walk-shortage-live">
              {formation.readiness.categories.map((c) => (
                <li key={c.category} className={c.short > 0 ? 'short' : ''}>{t(c.category)}: {t('walk.shortage.line', { assigned: c.assigned, required: c.required, short: c.short })}</li>
              ))}
            </ul>
          )}
        </div>
      ),
      action: formation
        ? <button type="button" className="btn small" data-testid="walk-action-shortage" onClick={() => { addFlag('shortage'); setBefore({ id: formation.id, readiness: formation.readiness.readiness }); setProg((p) => ({ ...p, formationId: formation.id, flags: p.flags.includes('shortage') ? p.flags : [...p.flags, 'shortage'] })); uiStore.inspectFormation(formation.id); uiStore.setLeftSection('force'); }}>{t('walk.shortage.action')}</button>
        : undefined,
    },
    procure: {
      done: hasFlag('ordered') || !!deliveredContract,
      body: (
        <div>
          <p>{t('walk.procure.body', { model: offer ? t(camp!.catalog!.equipment[offer.model]?.nameKey ?? offer.model) : '—', seller: offer?.seller ?? '—' })}</p>
          {shortage && offer && <p className="walk-live" data-testid="walk-procure-live">{t('walk.procure.live', { price: money(offer.unitPriceCents, true), sellable: offer.sellable, short: shortage.short })}</p>}
          {!offer && <p className="walk-live">{t('walk.procure.noOffer')}</p>}
        </div>
      ),
      action: offer && formation && shortage && shortage.short > 0 && !activeContract && !deliveredContract
        ? <button type="button" className="btn small primary" data-testid="walk-action-order" disabled={busy || view!.budgetCents < offer.unitPriceCents} onClick={() => void signOrder()}>{t('walk.procure.action')}</button>
        : <button type="button" className="btn small" data-testid="walk-action-open-market" onClick={() => { uiStore.setLeftSection('market'); if (shortage) addFlag('ordered'); }}>{t('walk.procure.openMarket')}</button>,
    },
    advance: {
      done: prog.tickBase !== null && state.tick >= prog.tickBase + 7,
      body: (
        <div>
          <p>{t('walk.advance.body')}</p>
          {deliveredContract && (
            <p className="walk-live" data-testid="walk-advance-live">
              {t('walk.advance.live', {
                delivered: deliveredContract.shipments.filter((s) => s.status === 'delivered').reduce((n, s) => n + s.qty, 0),
                pending: deliveredContract.shipments.filter((s) => s.status === 'pending').reduce((n, s) => n + s.qty, 0),
                status: t(`market.contract.status.${deliveredContract.status}`),
              })}
            </p>
          )}
        </div>
      ),
      action: <button type="button" className="btn small primary" data-testid="walk-action-advance" disabled={busy || state.advancing} onClick={async () => {
        setProg((p) => ({ ...p, tickBase: p.tickBase ?? state.tick }));
        await store.advance(7);
      }}>{t('walk.advance.action')}</button>,
    },
    check: {
      done: hasFlag('checked'),
      body: (
        <div>
          <p>{t('walk.check.body')}</p>
          {formation && (
            <div className="walk-live" data-testid="walk-check-live">
              <p>{t('walk.check.readiness', { id: formation.id, value: pct(formation.readiness.readiness * 100) })}
                {before && before.id === formation.id ? ` (${t('walk.check.before', { value: pct(before.readiness * 100) })})` : ''}</p>
              <ul className="walk-list">
                {formation.readiness.causes.map((c) => (
                  <li key={c.key}>{t(`readiness.cause.${c.key}`, { penalty: c.penalty, value: c.value ?? '', outstanding: c.outstanding ?? 0 })} — {t(`readiness.remedy.${c.key}`)}</li>
                ))}
                {formation.readiness.fullyEquipped && <li className="ok">{t('readiness.equipmentOk')}</li>}
              </ul>
              {formation.readiness.categories.some((c) => c.pending > 0) && (
                <p className="walk-pending">{t('walk.check.pending', { days: 30, pending: formation.readiness.categories.reduce((n, c) => n + c.pending, 0) })}</p>
              )}
            </div>
          )}
        </div>
      ),
      action: <button type="button" className="btn small primary" data-testid="walk-action-check" onClick={() => { addFlag('checked'); uiStore.setLeftSection('force'); if (formation) uiStore.inspectFormation(formation.id); }}>{t('walk.check.action')}</button>,
    },
  };
  const current = steps[stepId] ?? steps.pause;
  const last = prog.step >= STEP_IDS.length - 1;
  return (
    <aside className="walkthrough" role="complementary" aria-label={t('walk.title')} data-testid="walkthrough">
      <header className="walk-head">
        <div>
          <span className="walk-eyebrow">{t('walk.eyebrow')}</span>
          <h3>{t('walk.title')}</h3>
        </div>
        <button type="button" className="btn small" data-testid="walk-skip" onClick={skip} aria-label={t('walk.skip')}><Icon name="close" size={13} /></button>
      </header>
      <div className="walk-progress" data-testid="walk-progress">
        <span>{t('walk.progress', { step: prog.step + 1, total: STEP_IDS.length })}</span>
        <div className="walk-dots">{STEP_IDS.map((id, i) => <i key={id} className={i < prog.step ? 'done' : i === prog.step ? 'current' : ''} />)}</div>
      </div>
      <div className="walk-body">
        <h4 data-testid="walk-step-title">{t(`walk.${stepId}.title`)}</h4>
        {current.body}
        <div className="walk-actions">
          {current.action}
          {current.done && !last && <button type="button" className="btn small primary" data-testid="walk-next" onClick={() => advanceTo(prog.step + 1)}>{t('walk.next')} <Icon name="chevronRight" size={12} /></button>}
          {current.done && last && <button type="button" className="btn small primary" data-testid="walk-finish" onClick={skip}>{t('walk.finish')}</button>}
        </div>
      </div>
      <footer className="walk-foot">
        <button type="button" className="btn small ghost" data-testid="walk-restart" onClick={restart}>{t('walk.restart')}</button>
        <button type="button" className="btn small ghost" data-testid="walk-skip-2" onClick={skip}>{t('walk.skip')}</button>
      </footer>
    </aside>
  );
}

// Exposed for tests (auto-run state set by App) — keeps the walkthrough's pause step honest.
declare global {
  interface Window { __redlineAutoRun?: boolean; __redlineCampaign?: unknown }
}

