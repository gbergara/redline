// Simulation-owned intelligence agency controls & report archive, plus dated event dispatches.
// Reports show confidence, age and reliability only — the hidden true values never reach the UI.

import { useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { Icon } from './icons';
import { Flag } from './Flag';
import { useSystems } from './useSystems';

export function IntelAgencyBlock() {
  const { t, money, date } = useI18n();
  const { store } = useCampaign();
  const { camp, view, tag } = useSystems();
  const [target, setTarget] = useState<Record<string, string>>({});
  if (!camp?.loaded || !view) return <div className="dock-empty" data-testid="intel-systems">{t('sys.unavailable')}</div>;
  const cat = camp.catalog!;
  const agency = view.agencyId ? camp.intel?.[view.agencyId] : undefined;
  if (!agency) return <div className="dock-empty" data-testid="intel-systems">{t('intel.noAgency')}</div>;
  const agencyDef = cat.agencies.find((a) => a.id === agency.id);
  const others = cat.countries.filter((c) => c.tag !== tag).map((c) => c.tag);
  const pickTarget = (missionId: string) => target[missionId] ?? others[0] ?? '';
  const run = (op: string, args: Record<string, unknown>) => store.systemCommand(op, args);
  const idleAgent = agency.agents.find((a) => a.status === 'idle');
  const domainKey = (d: string) => `intel.domain.${d}`;
  return (
    <div className="intel-systems" data-testid="intel-systems">
      <section className="panel">
        <div className="panel-head"><h2><Icon name="eye" size={15} /> {t('intel.agency')}</h2><span className="badge ok">{t(agencyDef?.nameKey ?? agency.id)} · {t('intel.security', { value: agency.security })}</span></div>
        <p className="muted small">{t('intel.fundingHint')}</p>
        <div className="funding-row" role="group" aria-label={t('intel.funding')}>
          {cat.funding.map((f) => (
            <button key={f.level} type="button" className={`chip ${agency.fundingLevel === f.level ? 'active' : ''}`} data-testid={`intel-funding-${f.level}`} aria-pressed={agency.fundingLevel === f.level}
              title={t('intel.fundingCost', { cost: money(f.dailyCostCents, true), bonus: f.successBonusBps / 100 })}
              onClick={() => void run('set_funding', { tag, level: f.level })}>
              {t('intel.fundingLevel', { level: f.level })} · {money(f.dailyCostCents, true)}/{t('time.day')}
            </button>
          ))}
        </div>
        <div className="row-between agents-head">
          <strong className="small">{t('intel.agents', { count: agency.agents.length })}</strong>
          <button type="button" className="btn small" data-testid="intel-recruit" onClick={() => void run('recruit_agent', { tag })}><Icon name="politics" size={12} /> {t('intel.recruit')}</button>
        </div>
        <div className="agent-list small" data-testid="intel-agents">
          {agency.agents.length === 0 && <span className="muted">{t('intel.noAgents')}</span>}
          {agency.agents.map((a) => (
            <span key={a.id} className={`agent-chip status-${a.status}`} data-testid={`agent-${a.id}`}>
              {t('intel.agentCode', { code: a.code })} · {t('intel.skill', { value: a.skill })} · {t(`intel.agent.status.${a.status}`)}
            </span>
          ))}
        </div>
        <div className="network-list small">
          {Object.entries(agency.networks).sort(([a], [b]) => a.localeCompare(b)).map(([tg, v]) => (
            <span key={tg} className="eq-pill"><Flag tag={tg} size={12} /> {t('intel.network', { tag: tg, value: v })}</span>
          ))}
          {Object.keys(agency.networks).length === 0 && <span className="muted">{t('intel.noNetworks')}</span>}
        </div>
      </section>

      <section className="panel">
        <div className="panel-head"><h2>{t('intel.missions')}</h2><span className="muted small">{t('intel.missionsHint')}</span></div>
        <div className="sys-list">
          {cat.missions.map((m) => {
            const needsTarget = m.domain !== 'counterintel';
            return (
              <div key={m.id} className="sys-row mission-row" data-testid={`mission-row-${m.id}`}>
                <div className="sys-row-main">
                  <strong>{t(m.nameKey)} <span className="muted small">· {t(domainKey(m.domain))}</span></strong>
                  <span className="muted small">{t(m.descriptionKey)}</span>
                  <span className="muted small mono">{t('intel.missionLine', { days: m.durationDays, cost: money(m.costCents, true), exposure: Math.round(m.exposureBps / 100) })}</span>
                </div>
                <div className="mission-controls">
                  {needsTarget && (
                    <select aria-label={t('intel.target')} data-testid={`mission-target-${m.id}`} value={pickTarget(m.id)} onChange={(e) => setTarget({ ...target, [m.id]: e.target.value })}>
                      {others.map((c) => <option key={c} value={c}>{t(`country.${c}`)}</option>)}
                    </select>
                  )}
                  <button type="button" className="btn small" data-testid={`mission-start-${m.id}`} disabled={!idleAgent || view.budgetCents < m.costCents}
                    title={!idleAgent ? t('intel.noIdleAgent') : ''}
                    onClick={() => void run('start_mission', { tag, mission: m.id, agent: idleAgent?.id, target: needsTarget ? pickTarget(m.id) : undefined })}>
                    {t('intel.launch')}
                  </button>
                </div>
              </div>
            );
          })}
        </div>
        {agency.missions.length > 0 && (
          <ul className="mission-log small" data-testid="intel-task-log">
            {agency.missions.slice(-6).reverse().map((m) => (
              <li key={m.id} className={`task-${m.status}`}>
                <span className="mono muted">{date(m.startTick)}→{date(m.endTick)}</span> {t(cat.missions.find((x) => x.id === m.missionId)?.nameKey ?? m.missionId)}
                {m.targetTag !== tag ? ` → ${m.targetTag}` : ''} · <b>{t(`intel.task.status.${m.status}`)}</b>{m.outcome ? ` · ${t(`intel.outcome.${m.outcome}`)}` : ''}
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="panel">
        <div className="panel-head"><h2>{t('intel.reports')}</h2><span className="muted small">{t('intel.reportsHint')}</span></div>
        {agency.reports.length === 0 && <p className="muted small" data-testid="intel-no-reports">{t('intel.noReports')}</p>}
        <div className="sys-list">
          {agency.reports.slice(0, 8).map((r) => (
            <div key={r.id} className="sys-card report-card" data-testid={`report-${r.id}`} data-domain={r.domain} data-target={r.targetTag}>
              <div className="row-between">
                <strong><Flag tag={r.targetTag} size={13} /> {t(`intel.domain.${r.domain}`)} · {t('intel.reportEstimate', { low: r.low, high: r.high })}</strong>
                <span className={`badge ${r.reliability >= 55 ? 'ok' : r.reliability >= 30 ? 'warn' : 'broken'}`} data-testid={`report-reliability-${r.id}`}>{t('intel.reliability', { value: r.reliability })}</span>
              </div>
              <div className="small muted">
                {t('intel.reportMeta', { date: date(r.tick), age: r.ageDays, confidence: r.confidence })}
                {r.reliability < r.confidence ? ` · ${t('intel.reportStale', { drop: r.confidence - r.reliability })}` : ''}
              </div>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
