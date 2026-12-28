// Simulation-owned intelligence agency controls & report archive, plus dated event dispatches.
// Reports show confidence, age and reliability only — the hidden true values never reach the UI.

import { useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { Icon } from './icons';
import { Flag } from './Flag';
import { useSystems } from './useSystems';

export function IntelAgencyBlock() {
  const { t, money, date, pct } = useI18n();
  const { store } = useCampaign();
  const { camp, view, tag } = useSystems();
  const [target, setTarget] = useState<Record<string, string>>({});
  const [reportTarget, setReportTarget] = useState('all');
  const [reportConfidence, setReportConfidence] = useState('0');
  const [reportAge, setReportAge] = useState('all');
  if (!camp?.loaded || !view) return <div className="dock-empty" data-testid="intel-systems">{t('sys.unavailable')}</div>;
  const cat = camp.catalog!;
  const now = camp.tick ?? 0;
  const agency = view.agencyId ? camp.intel?.[view.agencyId] : undefined;
  if (!agency) return <div className="dock-empty" data-testid="intel-systems">{t('intel.noAgency')}</div>;
  const agencyDef = cat.agencies.find((a) => a.id === agency.id);
  const others = cat.countries.filter((c) => c.tag !== tag).map((c) => c.tag);
  const pickTarget = (missionId: string) => target[missionId] ?? others[0] ?? '';
  const run = (op: string, args: Record<string, unknown>) => store.systemCommand(op, args);
  const idleAgent = agency.agents.find((a) => a.status === 'idle');
  const domainKey = (d: string) => `intel.domain.${d}`;
  const missionName = (id: string) => t(cat.missions.find((m) => m.id === id)?.nameKey ?? id);
  const missionHistory = [...agency.missions].reverse();
  const reportTargets = [...new Set(agency.reports.map((r) => r.targetTag))].sort();
  const minConfidence = Number(reportConfidence) || 0;
  const maxAge = reportAge === 'all' ? null : Number(reportAge);
  const filteredReports = agency.reports.filter((r) => (
    (reportTarget === 'all' || r.targetTag === reportTarget)
    && r.confidence >= minConfidence
    && (maxAge === null || r.ageDays <= maxAge)
  ));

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
        <div className="agency-upgrade" data-testid="intel-upgrade" data-level={agency.upgradeLevel} data-bonus={agency.upgradeBonusBps}>
          <span className="small"><b>{t('intel.upgradeLevel', { level: agency.upgradeLevel, bonus: pct(agency.upgradeBonusBps, 0) })}</b></span>
          {agency.upgradeEndsTick !== null ? (
            <span className="badge partial" data-testid="intel-upgrade-progress">{t('intel.upgradeInProgress', { days: Math.max(0, agency.upgradeEndsTick - now) })}</span>
          ) : agency.nextUpgradeCostCents !== null ? (
            <button type="button" className="btn small" data-testid="intel-upgrade-agency" disabled={view.budgetCents < agency.nextUpgradeCostCents}
              onClick={() => void run('upgrade_agency', { tag })}>
              <Icon name="refresh" size={12} /> {t('intel.upgradeAction', { cost: money(agency.nextUpgradeCostCents, true), days: agency.nextUpgradeDays ?? 0 })}
            </button>
          ) : (
            <span className="badge ok" data-testid="intel-upgrade-max">{t('intel.upgradeMax')}</span>
          )}
        </div>
        <p className="muted small">{t('intel.upgradeHint')}</p>
        <div className="row-between agents-head">
          <strong className="small">{t('intel.agents', { count: agency.agents.length })}</strong>
          <button type="button" className="btn small" data-testid="intel-recruit" onClick={() => void run('recruit_agent', { tag })}><Icon name="politics" size={12} /> {t('intel.recruit')}</button>
        </div>
        <div className="agent-list small" data-testid="intel-agents">
          {agency.agents.length === 0 && <span className="muted">{t('intel.noAgents')}</span>}
          {agency.agents.map((a) => (
            <span key={a.id} className="agent-row">
              <span className={`agent-chip status-${a.status}`} data-testid={`agent-${a.id}`} data-double={a.doubleAgent ? 'true' : 'false'}>
                {t('intel.agentCode', { code: a.code })} · {t('intel.skill', { value: a.skill })} · {t(`intel.agent.status.${a.status}`)}{a.doubleAgent ? ` · ${t('intel.doubleBadge')}` : ''}
              </span>
              {a.status === 'compromised' && (
                <button type="button" className="btn small" data-testid={`intel-double-${a.id}`} disabled={view.budgetCents < 100000000}
                  title={t('intel.turnDoubleHint', { cost: money(100000000, true) })}
                  onClick={() => void run('turn_double_agent', { tag, agent: a.id })}>{t('intel.turnDouble')}</button>
              )}
            </span>
          ))}
        </div>
        <div className="network-list small">
          {Object.entries(agency.networks).sort(([a], [b]) => a.localeCompare(b)).map(([tg, v]) => (
            <span key={tg} className="eq-pill"><Flag tag={tg} size={12} /> {t('intel.network', { tag: tg, value: v })}</span>
          ))}
          {Object.entries(agency.moles).sort(([a], [b]) => a.localeCompare(b)).map(([tg, v]) => (
            <span key={`mole-${tg}`} className="eq-pill mole-pill" data-testid={`mole-${tg}`}><Icon name="eyeOff" size={11} /> {t('intel.moleCount', { tag: tg, count: v })}</span>
          ))}
          {Object.keys(agency.networks).length === 0 && Object.keys(agency.moles).length === 0 && <span className="muted">{t('intel.noNetworks')}</span>}
        </div>
      </section>

      <section className="panel">
        <div className="panel-head"><h2>{t('intel.missions')}</h2><span className="muted small">{t('intel.missionsHint')}</span></div>
        <div className="sys-list">
          {cat.missions.map((m) => {
            const needsTarget = m.domain !== 'counterintel';
            return (
              <div key={m.id} className="sys-row mission-row" data-testid={`mission-row-${m.id}`} data-domain={m.domain}>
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
            {missionHistory.slice(0, 8).map((m) => {
              const total = Math.max(1, m.endTick - m.startTick);
              const elapsed = Math.max(0, Math.min(total, now - m.startTick));
              const progress = Math.round((elapsed * 100) / total);
              return (
                <li key={m.id} className={`task-${m.status}`} data-testid={`intel-task-${m.id}`}>
                  <span className="mono muted">{date(m.startTick)}→{date(m.endTick)}</span> {missionName(m.missionId)}
                  {m.targetTag !== tag ? ` → ${m.targetTag}` : ''} · <b>{t(`intel.task.status.${m.status}`)}</b>
                  {m.outcome ? ` · ${t(`intel.outcome.${m.outcome}`)}` : ''}
                  {m.status === 'active' && (
                    <>
                      <span className="mission-progress" data-testid={`intel-mission-progress-${m.id}`} data-progress={progress}><i style={{ width: `${progress}%` }} /></span>
                      <span className="mono muted">{t('intel.missionRemaining', { days: Math.max(0, m.endTick - now) })}</span>
                    </>
                  )}
                </li>
              );
            })}
          </ul>
        )}
        {agency.agents.length > 0 && (
          <div className="agent-history" data-testid="intel-agent-history">
            <h3 className="small">{t('intel.agentHistory')}</h3>
            {agency.agents.map((a) => {
              const history = missionHistory.filter((m) => m.agentId === a.id).slice(0, 3);
              return (
                <div key={a.id} className="agent-history-row" data-testid={`agent-history-${a.id}`}>
                  <strong>{t('intel.agentCode', { code: a.code })}{a.doubleAgent ? ` · ${t('intel.doubleBadge')}` : ''}</strong>
                  <span className="muted">{history.length > 0 ? history.map((m) => t('intel.agentHistoryItem', {
                    mission: missionName(m.missionId),
                    outcome: m.outcome ? t(`intel.outcome.${m.outcome}`) : t(`intel.task.status.${m.status}`),
                  })).join(' · ') : t('intel.noAgentHistory')}</span>
                </div>
              );
            })}
          </div>
        )}
      </section>

      <section className="panel">
        <div className="panel-head"><h2>{t('intel.reports')}</h2><span className="muted small">{t('intel.reportsHint')}</span></div>
        <div className="report-filters" role="group" aria-label={t('intel.reportFilters')}>
          <label className="field inline small"><span>{t('intel.filterTarget')}</span>
            <select data-testid="report-filter-target" value={reportTarget} onChange={(e) => setReportTarget(e.target.value)}>
              <option value="all">{t('intel.allTargets')}</option>
              {reportTargets.map((tg) => <option key={tg} value={tg}>{t(`country.${tg}`)}</option>)}
            </select>
          </label>
          <label className="field inline small"><span>{t('intel.filterConfidence')}</span>
            <select data-testid="report-filter-confidence" value={reportConfidence} onChange={(e) => setReportConfidence(e.target.value)}>
              <option value="0">{t('intel.anyConfidence')}</option>
              <option value="40">{t('intel.confidenceAtLeast', { value: 40 })}</option>
              <option value="60">{t('intel.confidenceAtLeast', { value: 60 })}</option>
              <option value="80">{t('intel.confidenceAtLeast', { value: 80 })}</option>
            </select>
          </label>
          <label className="field inline small"><span>{t('intel.filterAge')}</span>
            <select data-testid="report-filter-age" value={reportAge} onChange={(e) => setReportAge(e.target.value)}>
              <option value="all">{t('intel.anyAge')}</option>
              <option value="7">{t('intel.ageWithin', { days: 7 })}</option>
              <option value="30">{t('intel.ageWithin', { days: 30 })}</option>
              <option value="90">{t('intel.ageWithin', { days: 90 })}</option>
            </select>
          </label>
        </div>
        <p className="muted small" data-testid="intel-report-count">{t('intel.reportCount', { count: filteredReports.length, total: agency.reports.length })}</p>
        {agency.reports.length === 0 && <p className="muted small" data-testid="intel-no-reports">{t('intel.noReports')}</p>}
        {agency.reports.length > 0 && filteredReports.length === 0 && <p className="muted small" data-testid="intel-no-filtered-reports">{t('intel.noFilteredReports')}</p>}
        <div className="sys-list report-archive">
          {filteredReports.map((r) => (
            <div key={r.id} className="sys-card report-card" data-testid={`report-${r.id}`} data-domain={r.domain} data-target={r.targetTag} data-confidence={r.confidence} data-age={r.ageDays}>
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
