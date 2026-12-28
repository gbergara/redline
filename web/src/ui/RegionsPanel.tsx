// Regional and industrial baseline workspace: five major regions per playable power with
// estimated population, GDP share, industry/energy/resource profile and infrastructure counts.

import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { activeCountry } from '../campaign/logic';
import { Flag } from './Flag';
import { Icon } from './icons';

export function RegionsPanel() {
  const { t, num, pct } = useI18n();
  const { snap } = useCampaign();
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
  const maxGdp = Math.max(1, ...regions.map((r) => r.gdpShareBps));

  const tags = (keys: string[]) => keys.map((k) => (
    <span key={k} className="region-tag">{t(`region.tag.${k}`)}</span>
  ));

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
              </article>
            ))}
          </div>
          <p className="regions-note"><Icon name="info" size={12} /> {t('regions.note')}</p>
        </>
      )}
    </div>
  );
}
