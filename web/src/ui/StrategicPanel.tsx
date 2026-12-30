// Strategic layer panel (issue #19): layered SAM air defence, conventional missile inventory
// and production, recon-satellite launch projects, and deterministic conventional strikes.
// Reads the authoritative campaign projection; every action is a worker command.

import { useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { HelpButton } from './HelpButton';

export function StrategicPanel() {
  const { t, money, pct, num, date } = useI18n();
  const { store, snap } = useCampaign();
  const [busy, setBusy] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<{ ok: boolean; text: string } | null>(null);
  const [target, setTarget] = useState('');
  const [weapon, setWeapon] = useState('missile.short_range');
  const [qty, setQty] = useState(2);

  const proj = snap.projection;
  const tag = snap.state.activeTag;
  const systems = proj?.campaign?.countries?.[tag];
  const view = systems?.strategic;
  const cat = proj?.campaign?.catalog?.strategic;
  if (!proj || !view || !cat) return <div className="dock-empty">{t('app.loading')}</div>;

  const targets = proj.countries.filter((c) => c.tag !== tag).map((c) => c.tag).sort();
  const targetTag = targets.includes(target) ? target : (targets[0] ?? '');
  const targetView = targetTag ? proj.campaign?.countries?.[targetTag]?.strategic : null;
  const weaponId = cat.missiles.some((m) => m.id === weapon) ? weapon : (cat.missiles[0]?.id ?? '');
  const weaponName = (id: string) => {
    const m = cat.missiles.find((x) => x.id === id);
    return m ? t(m.nameKey) : id;
  };
  const adName = (id: string) => {
    const a = cat.airDefence.find((x) => x.id === id);
    return a ? t(a.nameKey) : id;
  };
  const satName = (id: string) => {
    const s = cat.satellites.find((x) => x.id === id);
    return s ? t(s.nameKey) : id;
  };
  const strikeChance = targetView?.interception.find((i) => i.missile === weaponId)?.chanceBps ?? 0;
  const activeLaunch = view.launches.find((l) => l.status === 'active') ?? null;
  const maxQty = Math.max(1, Math.min(50, view.missiles[weaponId] ?? 0));
  const strikeQty = Math.max(1, Math.min(qty, maxQty));

  const run = async (key: string, op: string, args: Record<string, unknown>, okKey: string) => {
    if (busy) return;
    setBusy(key);
    setFeedback(null);
    const ack = await store.systemCommand(op, args);
    setBusy(null);
    if (ack.ok) {
      store.notify(okKey, 'good');
      setFeedback({ ok: true, text: t(okKey) });
    } else {
      setFeedback({ ok: false, text: t('sys.error', { code: ack.code ?? 'reject.unknown' }) });
    }
  };

  return (
    <div className="strategic-panel" data-testid="strategic-panel" data-tag={tag}>
      <div className="panel-head">
        <h2>{t('strategic.title')}</h2>
        <span className="muted small" data-testid="strategic-country">{tag} · {t(`country.${tag}`)}</span>
        <HelpButton chapter="strategic" testId="help-strategic" />
      </div>
      {feedback && (
        <div className={`strategic-feedback ${feedback.ok ? 'ok' : 'bad'}`} role="status" data-testid="strategic-feedback">
          {feedback.text}
        </div>
      )}
      <div className="strategic-stats">
        <div data-testid="strategic-stat-satellites"><small>{t('strategic.satellitesActive')}</small><b>{num(view.satelliteCount)}</b></div>
        <div data-testid="strategic-stat-recon"><small>{t('strategic.reconBonus')}</small><b>{pct(view.reconBonusBps)}</b></div>
        <div data-testid="strategic-stat-network"><small>{t('strategic.networkBonus')}</small><b>{pct(view.networkBonusBps)}</b></div>
        <div data-testid="strategic-stat-visibility"><small>{t('strategic.visibilityBonus')}</small><b>{pct(view.visibilityBonusBps)}</b></div>
      </div>

      <section className="strategic-section" data-testid="strategic-section-defence">
        <div className="gov-section-head">
          <h3>{t('strategic.section.airDefence')}</h3>
        </div>
        <div className="strategic-card-grid">
          {cat.airDefence.map((ad) => {
            const owned = view.airDefence[ad.id] ?? 0;
            return (
              <article key={ad.id} className="strategic-card" data-testid={`strategic-ad-${ad.id}`}>
                <div className="strategic-card-head">
                  <strong>{t(ad.nameKey)}</strong>
                  <span className="badge" data-testid={`strategic-ad-count-${ad.id}`}>{t('strategic.owned', { count: owned })}</span>
                </div>
                <dl className="strategic-facts">
                  <div><dt>{t('design.stat.range')}</dt><dd>{num(ad.rangeKm)} km</dd></div>
                  <div><dt>{t('strategic.interception')}</dt><dd>{pct(ad.interceptionBps)}</dd></div>
                  <div><dt>{t('design.cost')}</dt><dd>{money(ad.costCents, true)}</dd></div>
                  <div><dt>{t('strategic.time')}</dt><dd>{t('construction.days', { days: ad.buildDays })}</dd></div>
                </dl>
                <button
                  type="button"
                  className="btn small"
                  data-testid={`strategic-ad-order-${ad.id}`}
                  disabled={busy !== null}
                  onClick={() => void run(`ad-${ad.id}`, 'order_air_defence', { tag, battery: ad.id, qty: 1 }, 'common.done')}
                >
                  {t('strategic.order')}
                </button>
              </article>
            );
          })}
        </div>
      </section>

      <section className="strategic-section" data-testid="strategic-section-missiles">
        <div className="gov-section-head">
          <h3>{t('strategic.section.missiles')}</h3>
        </div>
        <div className="strategic-card-grid">
          {cat.missiles.map((m) => {
            const owned = view.missiles[m.id] ?? 0;
            return (
              <article key={m.id} className="strategic-card" data-testid={`strategic-missile-${m.id}`}>
                <div className="strategic-card-head">
                  <strong>{t(m.nameKey)}</strong>
                  <span className="badge" data-testid={`strategic-missile-count-${m.id}`}>{t('strategic.owned', { count: owned })}</span>
                </div>
                <dl className="strategic-facts">
                  <div><dt>{t('design.stat.range')}</dt><dd>{num(m.rangeKm)} km</dd></div>
                  <div><dt>{t('strategic.damage')}</dt><dd>{pct(m.damageBps)}</dd></div>
                  <div><dt>{t('strategic.evasion')}</dt><dd>{pct(m.evasionBps)}</dd></div>
                  <div><dt>{t('strategic.launchWindow')}</dt><dd>{t('construction.days', { days: m.launchWindowDays })}</dd></div>
                  <div><dt>{t('design.cost')}</dt><dd>{money(m.costCents, true)}</dd></div>
                  <div><dt>{t('strategic.time')}</dt><dd>{t('construction.days', { days: m.buildDays })}</dd></div>
                </dl>
                <button
                  type="button"
                  className="btn small"
                  data-testid={`strategic-missile-order-${m.id}`}
                  disabled={busy !== null}
                  onClick={() => void run(`missile-${m.id}`, 'order_missile', { tag, missile: m.id, qty: 1 }, 'common.done')}
                >
                  {t('strategic.order')}
                </button>
              </article>
            );
          })}
        </div>
        {view.orders.length > 0 ? (
          <ul className="strategic-list" data-testid="strategic-orders">
            {view.orders.map((o) => (
              <li key={o.id} data-testid={`strategic-order-${o.id}`}>
                <span>{t('strategic.orderLine', {
                  item: o.kind === 'air_defence' ? adName(o.itemId) : weaponName(o.itemId),
                  qty: o.qty,
                  date: date(o.dueTick),
                })}</span>
              </li>
            ))}
          </ul>
        ) : <p className="muted small" data-testid="strategic-no-orders">{t('common.none')}</p>}
      </section>

      <section className="strategic-section" data-testid="strategic-section-satellites">
        <div className="gov-section-head">
          <h3>{t('strategic.section.satellites')}</h3>
        </div>
        <div className="strategic-card-grid">
          {cat.satellites.map((sat) => {
            const owned = view.satellites[sat.id] ?? 0;
            return (
              <article key={sat.id} className="strategic-card" data-testid={`strategic-satellite-${sat.id}`}>
                <div className="strategic-card-head">
                  <strong>{t(sat.nameKey)}</strong>
                  <span className="badge" data-testid={`strategic-satellite-count-${sat.id}`}>{t('strategic.owned', { count: `${owned}/${sat.maxActive}` })}</span>
                </div>
                <dl className="strategic-facts">
                  <div><dt>{t('strategic.reconBonus')}</dt><dd>{pct(sat.reconBonusBps)}</dd></div>
                  <div><dt>{t('strategic.networkBonus')}</dt><dd>{pct(sat.networkBonusBps)}</dd></div>
                  <div><dt>{t('strategic.visibilityBonus')}</dt><dd>{pct(sat.visibilityBonusBps)}</dd></div>
                  <div><dt>{t('design.cost')}</dt><dd>{money(sat.launchCostCents, true)}</dd></div>
                  <div><dt>{t('strategic.time')}</dt><dd>{t('construction.days', { days: sat.launchDays })}</dd></div>
                </dl>
                <button
                  type="button"
                  className="btn small"
                  data-testid={`strategic-satellite-launch-${sat.id}`}
                  disabled={busy !== null}
                  onClick={() => void run(`sat-${sat.id}`, 'launch_satellite', { tag, program: sat.id }, 'common.done')}
                >
                  {t('intel.launch')}
                </button>
              </article>
            );
          })}
        </div>
        {activeLaunch ? (
          <p className="muted small" data-testid="strategic-launch-active">
            {t('strategic.launchInProgressLine', { program: satName(activeLaunch.programId), date: date(activeLaunch.dueTick) })}
          </p>
        ) : <p className="muted small" data-testid="strategic-no-launches">{t('common.none')}</p>}
      </section>

      <section className="strategic-section" data-testid="strategic-section-strikes">
        <div className="gov-section-head">
          <h3>{t('strategic.section.strikes')}</h3>
        </div>
        <div className="strategic-strike-form">
          <label className="field">
            <span>{t('intel.target')}</span>
            <select data-testid="strategic-target" value={targetTag} onChange={(e) => setTarget(e.target.value)}>
              {targets.map((tt) => <option key={tt} value={tt}>{tt} · {t(`country.${tt}`)}</option>)}
            </select>
          </label>
          <label className="field">
            <span>{t('design.slot.weapons')}</span>
            <select data-testid="strategic-weapon" value={weaponId} onChange={(e) => setWeapon(e.target.value)}>
              {cat.missiles.map((m) => <option key={m.id} value={m.id}>{t(m.nameKey)}</option>)}
            </select>
          </label>
          <label className="field strategic-qty">
            <span>{t('market.qty')}</span>
            <input
              type="number"
              min={1}
              max={maxQty}
              value={strikeQty}
              data-testid="strategic-strike-qty"
              onChange={(e) => setQty(Math.max(1, Math.min(maxQty, Number.parseInt(e.target.value, 10) || 1)))}
            />
          </label>
          <button
            type="button"
            className="btn small primary"
            data-testid="strategic-strike-launch"
            disabled={busy !== null || !targetTag || !weaponId || (view.missiles[weaponId] ?? 0) < 1}
            onClick={() => void run('strike', 'launch_missile', { tag, target: targetTag, missile: weaponId, qty: strikeQty }, 'common.done')}
          >
            {t('strategic.launchStrike')}
          </button>
        </div>
        <p className="muted small" data-testid="strategic-strike-chance">
          {t('strategic.strikeChance', {
            target: targetTag,
            weapon: weaponName(weaponId),
            chance: pct(strikeChance),
          })}
        </p>
        {view.strikes.length > 0 ? (
          <ul className="strategic-list" data-testid="strategic-strikes">
            {view.strikes.map((s) => (
              <li key={s.id} data-testid={`strategic-strike-${s.id}`}>
                <span>
                  {t('strategic.strikeLine', {
                    date: date(s.tick),
                    attacker: s.attacker,
                    target: s.target,
                    weapon: weaponName(s.weaponId),
                    qty: s.qty,
                    intercepted: s.intercepted,
                    hits: s.hits,
                    shock: pct(Math.abs(s.stabilityDeltaBps)),
                  })}
                </span>
              </li>
            ))}
          </ul>
        ) : <p className="muted small" data-testid="strategic-no-strikes">{t('common.none')}</p>}
      </section>
    </div>
  );
}
