// Regional and industrial baseline workspace: five major regions per playable power with
// estimated population, GDP share, industry/energy/resource profile and infrastructure counts.

import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { activeCountry } from '../campaign/logic';
import { Flag } from './Flag';
import { Icon } from './icons';
import { roleCharacter } from '../campaign/roster';
import { sound } from '../audio/sound';

const COMPARE_INDICATORS = [
  'gdp_per_capita_usd', 'life_expectancy_centi_years', 'unemployment_bps', 'inflation_annual_bps',
  'military_spend_bps_gdp', 'armed_forces_personnel', 'trade_openness_bps_gdp', 'electricity_access_bps',
  'energy_use_kg_oe_pc', 'electricity_use_kwh_pc', 'urban_population_bps', 'internet_users_bps',
] as const;
const BPS_KEYS = new Set(['unemployment_bps','inflation_annual_bps','military_spend_bps_gdp','trade_openness_bps_gdp','electricity_access_bps','urban_population_bps','internet_users_bps']);
const IND_LABEL: Record<string, string> = {
  gdp_per_capita_usd: 'ind.gdpPc', life_expectancy_centi_years: 'ind.lifeExpectancy', unemployment_bps: 'ind.unemployment',
  inflation_annual_bps: 'ind.inflation', military_spend_bps_gdp: 'ind.militarySpend', armed_forces_personnel: 'ind.armedForces',
  trade_openness_bps_gdp: 'ind.tradeOpenness', electricity_access_bps: 'ind.electricityAccess', energy_use_kg_oe_pc: 'ind.energyUse',
  electricity_use_kwh_pc: 'ind.electricityUse', urban_population_bps: 'ind.urban', internet_users_bps: 'ind.internet',
};
type TrendMap = Record<string, Record<string, Array<[number, number]>>>;

function Sparkline(props: { series: Array<[number, number]> | undefined; width?: number; height?: number; color?: string; label: string }) {
  const { series, width = 62, height = 18, color = '#e6b45f', label } = props;
  if (!series || series.length < 2) return <span className="compare-spark-empty">—</span>;
  const x0 = 1990;
  const x1 = 2000;
  const ys = series.map(([, v]) => v);
  const min = Math.min(...ys);
  const max = Math.max(...ys);
  const span = max - min || 1;
  const pts = series.map(([year, v]) => {
    const x = ((year - x0) / (x1 - x0)) * (width - 4) + 2;
    const y = height - 3 - ((v - min) / span) * (height - 6);
    return [Number(x.toFixed(2)), Number(y.toFixed(2))];
  });
  const last = pts[pts.length - 1];
  const rising = series[series.length - 1][1] >= series[0][1];
  return (
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={label}>
      <polyline points={pts.map((p) => p.join(',')).join(' ')} fill="none" stroke={color} strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" opacity="0.92" />
      <circle cx={last[0]} cy={last[1]} r="2" fill={rising ? '#73d7aa' : '#e25c66'} />
    </svg>
  );
}

export function RegionsPanel(props: { onSelectSlot?: (slot: number) => void } = {}) {
  const { t, num, pct } = useI18n();
  const { snap } = useCampaign();
  const [indicator, setIndicator] = useState<string>('gdp_per_capita_usd');
  const [trends, setTrends] = useState<TrendMap | null>(null);
  useEffect(() => {
    let alive = true;
    const url = new URL(`${import.meta.env.BASE_URL || './'}campaign/trends/worldbank-1990-2000.json`, document.baseURI).href;
    void fetch(url).then((r) => (r.ok ? r.json() : null)).then((doc: { countries?: TrendMap } | null) => {
      if (alive && doc?.countries) setTrends(doc.countries);
    }).catch(() => undefined);
    return () => { alive = false; };
  }, []);
  const proj = snap.projection;
  if (!proj) return <div className="dock-empty">{t('app.loading')}</div>;
  const tag = snap.state.activeTag;
  const country = activeCountry(snap.state, proj);
  const meta = proj.campaign?.catalog?.countries?.find((c) => c.tag === tag);
  const regions = meta?.regions ?? [];
  const totalPop = regions.reduce((s, r) => s + r.population, 0);
  const totalGdp = regions.reduce((s, r) => s + r.gdpShareBps, 0);
  const totalPorts = regions.reduce((s, r) => s + r.ports, 0);
  const totalAirports = regions.reduce((s, r) => s + r.airports, 0);
  const totalRail = regions.reduce((s, r) => s + r.railKm, 0);
  const totalHubs = regions.reduce((s, r) => s + r.supplyHubs, 0);
  const totalArmyBases = regions.reduce((s, r) => s + r.armyBases, 0);
  const totalAirBases = regions.reduce((s, r) => s + r.airBases, 0);
  const totalNavalBases = regions.reduce((s, r) => s + r.navalBases, 0);
  const maxGdp = Math.max(1, ...regions.map((r) => r.gdpShareBps));
  const activeSeries = trends?.[tag]?.[indicator];

  const tags = (keys: string[]) => keys.map((k) => (
    <span key={k} className="region-tag">{t(`region.tag.${k}`)}</span>
  ));
  const fmtTrend = (key: string, val: number) => {
    if (key === 'gdp_per_capita_usd') return `$${num(val)}`;
    if (key === 'life_expectancy_centi_years') return num(val / 100, 1);
    if (BPS_KEYS.has(key)) return pct(val);
    return num(val);
  };

  return (
    <div className="regions-panel" data-testid="regions-panel">
      <div className="regions-head">
        <Flag tag={tag} size={22} />
        <div>
          <div className="landing-eyebrow">{t('regions.coverage')}</div>
          <h3>{t('regions.title')}</h3>
          <p className="muted small">{t('regions.subtitle', { country: t(`country.${tag}`) })} · {country.tag}</p>
        </div>
      </div>

      {regions.length === 0 ? (
        <p className="muted small">{t('landing.noCountryPack')}</p>
      ) : (
        <>
          <div className="regions-summary">
            <div><small>{t('regions.summary.regions')}</small><b>{regions.length}</b></div>
            <div><small>{t('regions.summary.population')}</small><b>{num(totalPop)}</b></div>
            <div><small>{t('regions.summary.gdp')}</small><b>{pct(totalGdp)}</b></div>
            <div><small>{t('regions.summary.ports')}</small><b>{num(totalPorts)}</b></div>
            <div><small>{t('regions.summary.airports')}</small><b>{num(totalAirports)}</b></div>
            <div><small>{t('regions.summary.rail')}</small><b>{num(totalRail)}</b></div>
            <div><small>{t('regions.summary.hubs')}</small><b>{num(totalHubs)}</b></div>
            <div><small>{t('regions.armyBases')}</small><b>{num(totalArmyBases)}</b></div>
            <div><small>{t('regions.airBases')}</small><b>{num(totalAirBases)}</b></div>
            <div><small>{t('regions.navalBases')}</small><b>{num(totalNavalBases)}</b></div>
          </div>

          <div className="regions-grid">
            {regions.map((r) => (
              <article key={r.nameKey} className="region-card" data-testid={`region-card-${r.nameKey}`}>
                <header className="region-card-head">
                  <div>
                    <span className="region-type">{t(r.typeKey)}</span>
                    <h4>{t(r.nameKey)}</h4>
                  </div>
                  <span className="region-share">{pct(r.gdpShareBps)}</span>
                </header>
                <div className="region-gdp-bar"><i style={{ width: `${Math.max(3, (r.gdpShareBps / maxGdp) * 100)}%` }} /></div>
                <div className="region-stats">
                  <span><small>{t('regions.population')}</small><b>{num(r.population)}</b></span>
                  <span><small>{t('regions.gdpShare')}</small><b>{pct(r.gdpShareBps)}</b></span>
                  <span><small>{t('regions.ports')}</small><b>{num(r.ports)}</b></span>
                  <span><small>{t('regions.airports')}</small><b>{num(r.airports)}</b></span>
                  <span><small>{t('regions.rail')}</small><b>{num(r.railKm)}</b></span>
                  <span><small>{t('regions.hubs')}</small><b>{num(r.supplyHubs)}</b></span>
                  <span><small>{t('regions.armyBases')}</small><b>{num(r.armyBases)}</b></span>
                  <span><small>{t('regions.airBases')}</small><b>{num(r.airBases)}</b></span>
                  <span><small>{t('regions.navalBases')}</small><b>{num(r.navalBases)}</b></span>
                </div>
                <div className="region-tag-row">
                  <small>{t('regions.industry')}</small><div>{tags(r.industry)}</div>
                </div>
                <div className="region-tag-row">
                  <small>{t('regions.energy')}</small><div>{tags(r.energy)}</div>
                </div>
                <div className="region-tag-row">
                  <small>{t('regions.resources')}</small><div>{tags(r.resources)}</div>
                </div>
                <div className="region-tag-row">
                  <small>{t('regions.agriculture')}</small><div>{tags(r.agriculture)}</div>
                </div>
              </article>
            ))}
          </div>
          <p className="regions-note"><Icon name="info" size={12} /> {t('regions.note')}</p>

          <section className="regions-compare" data-testid="regions-compare">
            <div className="regions-compare-head">
              <div>
                <span className="landing-eyebrow">{t('regions.compareEyebrow')}</span>
                <h4>{t('regions.compareTitle')}</h4>
                <p className="muted small">{t('regions.compareHint')}</p>
              </div>
              <div className="regions-compare-legend" data-testid="compare-active-label">{t(IND_LABEL[indicator])}</div>
            </div>
            {activeSeries && activeSeries.length >= 2 && (
              <div className="regions-trend-main" data-testid="compare-active-trend">
                <span className="regions-trend-label">
                  <small>{t('regions.trend1990')}</small>
                  <b>{fmtTrend(indicator, activeSeries[0][1])}</b>
                </span>
                <Sparkline series={activeSeries} width={220} height={38} color="#ffd68a" label={t('regions.trendAria')} />
                <span className="regions-trend-label right">
                  <small>{t('regions.trend2000')}</small>
                  <b>{fmtTrend(indicator, activeSeries[activeSeries.length - 1][1])}</b>
                </span>
              </div>
            )}
            <div className="regions-compare-tabs" role="tablist" aria-label={t('regions.compareTitle')}>
              {COMPARE_INDICATORS.map((key) => (
                <button key={key} type="button" role="tab" aria-selected={indicator === key}
                  className={`regions-compare-tab ${indicator === key ? 'active' : ''}`} data-testid={`compare-ind-${key}`}
                  onClick={() => setIndicator(key)}>{t(IND_LABEL[key])}</button>
              ))}
            </div>
            {(() => {
              const entries = proj.countries.map((c) => {
                const im = proj.campaign?.catalog?.countries?.find((m) => m.tag === c.tag);
                const val = im?.indicators?.[indicator] ?? 0;
                return { c, im, val, leader: roleCharacter(c.tag, 'leader') };
              }).sort((a, b) => b.val - a.val);
              const maxAbs = Math.max(1, ...entries.map((e) => Math.abs(e.val)));
              const fmtVal = (key: string, val: number) => {
                if (key === 'gdp_per_capita_usd') return `$${num(val)}`;
                if (key === 'life_expectancy_centi_years') return num(val / 100, 1);
                if (BPS_KEYS.has(key)) return pct(val);
                return num(val);
              };
              return (
                <div className="regions-compare-list" role="table" aria-label={t('regions.compareTitle')}>
                  {entries.map((e, idx) => (
                    <button key={e.c.tag} type="button" role="row" className={`regions-compare-row ${e.c.tag === tag ? 'active' : ''}`}
                      data-testid={`compare-row-${e.c.tag}`} title={t('regions.compareClick')}
                      onClick={() => { sound.play('select'); props.onSelectSlot?.(e.c.slot); }}>
                      <span className="compare-rank">{idx + 1}</span>
                      <Flag tag={e.c.tag} size={17} />
                      <span className="compare-name">
                        <b>{t(`country.${e.c.tag}`)}</b>
                        <small>{e.leader ? `${e.leader.name} · ${t(`politics.partyRole.${e.im?.parties?.[0]?.role ?? 'ruling'}`)} ${e.im?.government?.partyKey ? t(e.im.government.partyKey) : ''}` : e.c.tag}</small>
                      </span>
                      <span className="compare-bar"><i style={{ width: `${Math.max(1, (Math.abs(e.val) / maxAbs) * 100)}%` }} className={e.val < 0 ? 'negative' : ''} /></span>
                      <span className="compare-value">{fmtVal(indicator, e.val)}</span>
                      <span className="compare-spark" data-testid={`compare-spark-${e.c.tag}`} title={`${t('regions.trend1990')}–${t('regions.trend2000')}`}>
                        <Sparkline series={trends?.[e.c.tag]?.[indicator]} label={t('regions.trendAria')} />
                      </span>
                    </button>
                  ))}
                </div>
              );
            })()}
            <p className="regions-note"><Icon name="info" size={12} /> {t('regions.compareSource')}</p>
          </section>
        </>
      )}
    </div>
  );
}
