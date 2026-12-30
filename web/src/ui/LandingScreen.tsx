// Scenario and country selection landing screen: searchable playable-power list, interactive
// world map, selected-country dossier with leader/government/economy/military/data provenance,
// fast Continue from the latest save, new-campaign seed control, guide and audio settings.

import { useMemo, useState } from 'react';
import { useI18n } from '../i18n';
import type { MirrorState, MirrorStore } from '../sim/mirror';
import type { SaveManifest } from '../saves/db';
import { useWorldData } from '../map/useWorld';
import { leaderFor } from '../campaign/roster';
import { dayOffsetFromEpoch } from '../campaign/dates';
import { sound } from '../audio/sound';
import { uiStore } from './uiState';
import { BrandMark } from './brandMark';
import { Flag } from './Flag';
import { Portrait } from './Portrait';
import { SoundSettings } from './SoundSettings';
import { Icon } from './icons';
import { WorldPicker } from './WorldPicker';

const GROUND = new Set(['mbt', 'ifv', 'spg', 'mlrs', 'sam', 'truck']);
const DATA_FIELDS = ['borders', 'government', 'population', 'gdp', 'indicators', 'regions', 'budget', 'inventory', 'formations', 'equipment_stats', 'designers', 'research', 'intelligence'];

function difficultyKey(rank: number): string {
  if (rank <= 0) return 'easy';
  if (rank === 1) return 'moderate';
  if (rank === 2) return 'challenging';
  return 'hard';
}

function dataStatus(meta: { dataStatus?: Record<string, string> } | undefined, key: string): string {
  const map = meta?.dataStatus ?? {};
  if (map[key]) return map[key];
  if (key === 'gdp' && map.gdp_musd) return map.gdp_musd;
  return 'missing';
}

export function LandingScreen(props: {
  state: MirrorState;
  store: MirrorStore;
  saves: SaveManifest[];
  busy: 'new' | 'continue' | null;
  error: string | null;
  onSelectSlot: (slot: number) => void;
  onStartNew: (slot: number, seed: number, startDate?: string) => Promise<void>;
  onContinue: () => Promise<void>;
}) {
  const { state, saves, busy, error, onSelectSlot, onStartNew, onContinue } = props;
  const { t, date, money, pct, num } = useI18n();
  const world = useWorldData();
  const [seed, setSeed] = useState(String(state.header?.seed ?? 42));
  const [startDate, setStartDate] = useState('2000-01-01');
  const [query, setQuery] = useState('');
  const [showSources, setShowSources] = useState(false);

  const proj = state.projection;
  const ready = state.status === 'ready' && !!proj;
  const countries = useMemo(() => [...(proj?.countries ?? [])].sort((a, b) => a.slot - b.slot), [proj]);
  const selected = countries.find((c) => c.slot === state.selected) ?? countries[0] ?? null;
  const tag = selected?.tag ?? 'USA';
  const meta = proj?.campaign?.catalog?.countries?.find((c) => c.tag === tag);
  const systems = proj?.campaign?.countries?.[tag];
  const leader = leaderFor(tag, meta);
  const startOptions = proj?.campaign?.supportedStarts?.length
    ? proj.campaign.supportedStarts
    : [{ date: proj?.campaign?.startDate ?? '2000-01-01', latestHistoricalDate: proj?.campaign?.latestHistoricalDate ?? '' }];
  const selectedStart = startOptions.find((o) => o.date === startDate) ?? startOptions[0];
  const formations = systems?.formations ?? [];
  const avgReadiness = formations.length > 0
    ? Math.round(formations.reduce((sum, f) => sum + f.readiness.readiness, 0) / formations.length)
    : null;
  const units = Object.values(proj?.campaign?.map?.units ?? {}).filter((u) => u.tag === tag);
  const groundUnits = units.filter((u) => GROUND.has(u.kind));
  const industrial = systems?.industrial;
  const wb = meta?.indicators ?? {};
  const hasHistory = Object.keys(wb).length > 0;
  const latestSave = saves[0] ?? null;

  const q = query.trim().toLowerCase();
  const visibleCountries = useMemo(() => {
    if (!q) return countries;
    return countries.filter((c) => {
      const name = t(`country.${c.tag}`).toLowerCase();
      return c.tag.toLowerCase().includes(q) || name.includes(q);
    });
  }, [countries, q, t]);

  const selectByTag = (nextTag: string, nextSlot: number) => {
    sound.play('select');
    const target = countries.find((c) => c.tag === nextTag) ?? countries.find((c) => c.slot === nextSlot);
    if (target) onSelectSlot(target.slot);
  };

  const parsedSeed = (() => {
    const n = Number.parseInt(seed, 10);
    return Number.isFinite(n) && n >= 0 ? n : 42;
  })();

  const busyNow = busy !== null;
  const startNew = () => { if (!busyNow && ready && selected) void onStartNew(selected.slot, parsedSeed, selectedStart.date); };
  const continueGame = () => { if (!busyNow && ready) void onContinue(); };

  return (
    <div className="landing-backdrop landing-v2" role="dialog" aria-modal="true" aria-label={t('landing.title')} data-testid="landing">
      <div className="landing-shell">
        <header className="landing-header">
          <div className="landing-brand">
            <BrandMark size={52} />
            <div>
              <span className="landing-eyebrow">{t('landing.eyebrow')}</span>
              <h1>{t('landing.title')}</h1>
              <p className="landing-tagline">{t('brand.tagline')}</p>
            </div>
          </div>
          <div className="landing-scenario">
            <span className="landing-scenario-badge">{t('landing.scenarioBadge')}</span>
            <div>
              <strong>{t('landing.scenarioTitle')}</strong>
              <small>{t('landing.scenarioSub', { date: date(dayOffsetFromEpoch(selectedStart.date)) })}</small>
            </div>
          </div>
        </header>

        {error && (
          <div className="landing-error" role="alert" data-testid="landing-error">
            <Icon name="info" size={14} /> {error}
          </div>
        )}

        <div className="landing-grid">
          {/* Left column: continue, new campaign, guide, audio */}
          <aside className="landing-col landing-col-left">
            <section className="landing-card landing-continue-card">
              <span className="landing-card-label">{t('landing.resumeLabel')}</span>
              {latestSave ? (
                <p className="landing-save-meta" data-testid="landing-save-meta">
                  <strong>{t(`saves.kind.${latestSave.kind}`)}</strong>
                  <span>{t('landing.saveMeta', { date: date(latestSave.tick), tick: latestSave.tick })}</span>
                  {latestSave.name ? <small>{latestSave.name}</small> : null}
                </p>
              ) : (
                <p className="landing-save-meta" data-testid="landing-save-meta">
                  <span>{t('landing.noSave')}</span>
                </p>
              )}
              <button
                type="button"
                className="btn primary landing-btn landing-continue-btn"
                data-testid="landing-continue"
                disabled={!ready || busyNow}
                onClick={continueGame}
              >
                <Icon name="play" size={16} /> {t('landing.continue')}
              </button>
              <p className="landing-hint">{t('landing.continueHint')}</p>
            </section>

            <section className="landing-card">
              <span className="landing-card-label">{t('landing.newLabel')}</span>
              <div className="landing-new-row">
                <label className="field landing-start-date">
                  <span>{t('landing.startDate')}</span>
                  <select
                    data-testid="landing-start-date"
                    value={selectedStart.date}
                    onChange={(e) => setStartDate(e.target.value)}
                  >
                    {startOptions.map((o) => (
                      <option key={o.date} value={o.date}>{date(dayOffsetFromEpoch(o.date))}</option>
                    ))}
                  </select>
                </label>
                <label className="field landing-seed">
                  <span>{t('controls.seed')}</span>
                  <input
                    type="number"
                    inputMode="numeric"
                    min={0}
                    value={seed}
                    data-testid="landing-seed"
                    onChange={(e) => setSeed(e.target.value)}
                  />
                </label>
                <button
                  type="button"
                  className="btn landing-btn"
                  data-testid="landing-new-game"
                  disabled={!ready || busyNow || !selected}
                  onClick={startNew}
                >
                  <Icon name="refresh" size={15} /> {t('landing.newGame')}
                </button>
              </div>
              <p className="landing-hint">{t('landing.seedHint', { seed: parsedSeed })}</p>
              <p className="landing-hint" data-testid="landing-start-date-hint">{t('landing.startDateHint')}</p>
            </section>

            <section className="landing-card landing-help-card">
              <span className="landing-card-label">{t('landing.learnLabel')}</span>
              <div className="landing-help-actions">
                <button type="button" className="btn small" data-testid="landing-guide" onClick={() => { sound.play('click'); uiStore.openGuide('overview'); }}>
                  <Icon name="info" size={14} /> {t('landing.guide')}
                </button>
                <button type="button" className="btn small" data-testid="landing-walkthrough" onClick={() => { sound.play('click'); uiStore.openWalkthrough(); }}>
                  <Icon name="compassNorth" size={14} /> {t('landing.walkthrough')}
                </button>
              </div>
              <p className="landing-hint">{t('landing.learnHint')}</p>
            </section>

            <section className="landing-card landing-sound">
              <span className="landing-card-label">{t('audio.settings')}</span>
              <SoundSettings testPrefix="landing-audio" />
            </section>

            {proj?.campaign && (
              <p className="landing-foot muted small" data-testid="landing-pack-foot">
                {t('landing.packFoot', {
                  pack: proj.campaign.packId ?? '—',
                  latest: selectedStart.latestHistoricalDate || (proj.campaign.latestHistoricalDate ?? '—'),
                })}
              </p>
            )}
          </aside>

          {/* Center column: map + country list */}
          <section className="landing-col landing-col-center">
            <WorldPicker
              world={world}
              selectedTag={tag}
              selectedSlot={selected?.slot ?? 0}
              query={q}
              onSelect={(nextTag, nextSlot) => selectByTag(nextTag, nextSlot)}
            />
            <div className="landing-country-head">
              <label className="field landing-search">
                <span>{t('landing.searchLabel')}</span>
                <input
                  type="search"
                  value={query}
                  data-testid="landing-country-search"
                  placeholder={t('landing.searchPlaceholder')}
                  onChange={(e) => setQuery(e.target.value)}
                />
              </label>
              <span className="muted small">{t('landing.playableCount', { count: countries.length })}</span>
            </div>
            <div className="landing-country-list" role="listbox" aria-label={t('landing.countryList')} data-testid="landing-country-list">
              {visibleCountries.map((c) => {
                const active = c.slot === selected?.slot;
                return (
                  <button
                    key={c.tag}
                    type="button"
                    role="option"
                    aria-selected={active}
                    className={`landing-country-item ${active ? 'active' : ''}`}
                    data-testid={`landing-country-${c.tag}`}
                    data-selected={active ? 'true' : 'false'}
                    onClick={() => selectByTag(c.tag, c.slot)}
                  >
                    <Flag tag={c.tag} size={20} />
                    <span className="landing-country-item-main">
                      <strong>{t(`country.${c.tag}`)}</strong>
                      <small>{c.tag} · {t(`powerRank.${c.powerRankKey}`)}</small>
                    </span>
                    <span className="landing-country-item-diff">{t(`landing.difficulty.${difficultyKey(c.powerRank)}`)}</span>
                  </button>
                );
              })}
              {visibleCountries.length === 0 && <p className="muted small">{t('landing.noMatches')}</p>}
            </div>
          </section>

          {/* Right column: selected power dossier */}
          <aside className="landing-col landing-col-right" data-testid="landing-country-detail" data-tag={tag}>
            {selected ? (
              <>
                <div className="landing-dossier-head">
                  <Flag tag={tag} size={34} />
                  <div className="landing-dossier-title">
                    <span className="mono">{tag} · {t('landing.playablePower')}</span>
                    <h2>{t(`country.${tag}`)}</h2>
                    <p>
                      {meta?.government?.partyKey ? `${t(meta.government.partyKey)} · ` : ''}
                      {t(`politics.sub.${selected.subideologyKey}`)} · {t(`politics.group.${selected.ideologyGroupKey}`)} · {t(`powerRank.${selected.powerRankKey}`)}
                    </p>
                  </div>
                </div>

                <div className="landing-leader-row">
                  <div className="landing-leader-portrait">
                    {leader ? <Portrait character={leader} size={72} eager /> : <Flag tag={tag} size={34} />}
                  </div>
                  <div className="landing-leader-meta">
                    <span className="landing-card-label">{t('landing.leaderLabel')}</span>
                    <strong>{leader?.name ?? t('common.none')}</strong>
                    <small>{leader?.title ?? '—'}</small>
                  </div>
                  <span className={`landing-diff-badge diff-${difficultyKey(selected.powerRank)}`} data-testid="landing-difficulty">
                    {t('landing.difficultyLabel')}: {t(`landing.difficulty.${difficultyKey(selected.powerRank)}`)}
                  </span>
                </div>

                <p className="landing-desc">{t(`landing.desc.${tag}`)}</p>

                {meta?.parties && meta.parties.length > 0 && (
                  <div className="landing-parties" data-testid="landing-parties">
                    {meta.parties.map((party) => (
                      <span key={party.nameKey} className={`landing-party-pill role-${party.role}`} title={t(`politics.partyRole.${party.role}`)}>
                        <b>{t(`politics.partyRole.${party.role}`)}</b> {t(party.nameKey)}
                      </span>
                    ))}
                  </div>
                )}

                {hasHistory && (
                  <div className="landing-history" data-testid="landing-history">
                    <span className="landing-card-label">{t('ind.title')}</span>
                    <div className="landing-history-grid">
                      <div><small>{t('ind.gdpPc')}</small><b>${num(wb.gdp_per_capita_usd)}</b></div>
                      <div><small>{t('ind.unemployment')}</small><b>{pct(wb.unemployment_bps)}</b></div>
                      <div><small>{t('ind.inflation')}</small><b>{pct(wb.inflation_annual_bps)}</b></div>
                      <div><small>{t('ind.militarySpend')}</small><b>{pct(wb.military_spend_bps_gdp)}</b></div>
                      <div><small>{t('ind.armedForces')}</small><b>{num(wb.armed_forces_personnel)}</b></div>
                      <div><small>{t('ind.lifeExpectancy')}</small><b>{num(wb.life_expectancy_centi_years / 100, 1)}</b></div>
                      <div><small>{t('ind.electricityAccess')}</small><b>{pct(wb.electricity_access_bps)}</b></div>
                      <div><small>{t('ind.internet')}</small><b>{pct(wb.internet_users_bps)}</b></div>
                    </div>
                    <p className="landing-hint">{t('ind.source')}</p>
                  </div>
                )}

                <div className="landing-stat-grid">
                  <div data-testid="landing-stat-gdp"><small>{t('economy.gdp')}</small><b>{money(Math.round(selected.gdpMicro / 10_000), true)}</b></div>
                  <div><small>{t('hud.treasury')}</small><b>{money(selected.treasury, true)}</b></div>
                  <div><small>{t('hud.debt')}</small><b>{money(selected.debt, true)}</b></div>
                  <div><small>{t('hud.debtRatio')}</small><b>{pct(selected.debtRatioBps)}</b></div>
                  <div><small>{t('hud.stability')}</small><b>{pct(selected.stabilityBps)}</b></div>
                  <div><small>{t('hud.warSupport')}</small><b>{pct(selected.warSupportBps)}</b></div>
                  <div><small>{t('hud.inflation')}</small><b>{pct(selected.inflationAnnualBps)}</b></div>
                  <div><small>{t('hud.policyRate')}</small><b>{pct(selected.policyRateBps)}</b></div>
                </div>

                <div className="landing-military-grid">
                  <div>
                    <span className="landing-card-label">{t('landing.armedForces')}</span>
                    <div className="landing-mini-stats">
                      <span><b>{num(formations.length)}</b><small>{t('landing.formations')}</small></span>
                      <span><b>{num(groundUnits.length)}</b><small>{t('landing.groundDivisions')}</small></span>
                      <span><b>{num(units.length)}</b><small>{t('landing.mapUnits')}</small></span>
                      <span><b>{avgReadiness === null ? '—' : pct(avgReadiness * 100)}</b><small>{t('landing.readiness')}</small></span>
                    </div>
                  </div>
                  <div>
                    <span className="landing-card-label">{t('landing.industryLabel')}</span>
                    <div className="landing-mini-stats">
                      <span><b>{num(industrial?.capacity ?? 0)}</b><small>{t('landing.capacity')}</small></span>
                      <span><b>{num(industrial?.factoryCount ?? 0)}</b><small>{t('landing.factories')}</small></span>
                      <span><b>{num(systems?.designs.length ?? 0)}</b><small>{t('landing.designs')}</small></span>
                      <span><b>{num(meta?.start?.population ?? 0)}</b><small>{t('landing.population')}</small></span>
                    </div>
                  </div>
                </div>

                {formations.length > 0 && (
                  <div className="landing-oob" data-testid="landing-oob">
                    <span className="landing-card-label">{t('landing.oobLabel')}</span>
                    <ul className="landing-oob-list">
                      {formations.map((f) => (
                        <li key={f.id} data-testid={`landing-oob-${f.id}`}>{f.customName || t(f.nameKey ?? f.id)}</li>
                      ))}
                    </ul>
                  </div>
                )}

                <div className="landing-data-status">
                  <div className="landing-data-head">
                    <span className="landing-card-label">{t('landing.dataLabel')}</span>
                    {meta?.sources && meta.sources.length > 0 && (
                      <button type="button" className="link-btn" data-testid="landing-sources-toggle" onClick={() => setShowSources((v) => !v)}>
                        {t(showSources ? 'landing.hideSources' : 'landing.showSources', { count: meta.sources.length })}
                      </button>
                    )}
                  </div>
                  <div className="landing-data-chips">
                    {DATA_FIELDS.map((field) => {
                      const st = dataStatus(meta, field);
                      return (
                        <span key={field} className={`data-chip status-${st}`} title={t(`landing.dataField.${field}`)} data-testid={`landing-data-${field}`} data-status={st}>
                          {t(`landing.dataField.${field}`)}: {t(`landing.dataStatus.${st}`)}
                        </span>
                      );
                    })}
                  </div>
                  {showSources && meta?.sources && (
                    <ul className="landing-sources" data-testid="landing-sources">
                      {meta.sources.map((src, idx) => (
                        <li key={idx}>
                          <span className={`badge ${src.status === 'verified' ? 'ok' : src.status === 'projected' ? 'partial' : ''}`}>{t(`landing.dataStatus.${src.status}`)}</span>
                          <span>{src.ref}</span>
                        </li>
                      ))}
                    </ul>
                  )}
                  {!meta && <p className="landing-hint">{t('landing.noCountryPack')}</p>}
                </div>

                <button
                  type="button"
                  className="btn primary landing-start-btn"
                  data-testid="landing-start-campaign"
                  disabled={!ready || busyNow}
                  onClick={startNew}
                >
                  <Icon name="play" size={16} /> {busy === 'new' ? t('landing.starting') : t('landing.startAs', { country: t(`country.${tag}`) })}
                </button>
                <p className="landing-hint landing-cta-hint">{t('landing.startHint', { seed: parsedSeed })}</p>
              </>
            ) : (
              <p className="muted">{t('landing.waitingData')}</p>
            )}
          </aside>
        </div>
      </div>
    </div>
  );
}
