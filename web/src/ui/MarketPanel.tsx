// Equipment market (simulation-owned): offers with reserved stock and export rules, contracts
// with escrow payments and shipment timelines, cancellation and the systems ledger.

import { useState } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import type { ContractView, OfferView } from '../campaign/systems/types';
import { Icon } from './icons';
import { Flag } from './Flag';
import { useSystems } from './useSystems';
import { HelpButton } from './HelpButton';

function contractTone(status: string): string {
  switch (status) {
    case 'completed': return 'ok';
    case 'active': return 'partial';
    case 'interrupted': return 'warn';
    default: return 'broken';
  }
}

export function MarketPanel() {
  const { t, money, date, num, pct } = useI18n();
  const { store } = useCampaign();
  const { camp, view, tag } = useSystems();
  const [dest, setDest] = useState<Record<string, string>>({});
  const [qty, setQty] = useState<Record<string, number>>({});
  const [insured, setInsured] = useState<Record<string, boolean>>({});
  const [exportDesign, setExportDesign] = useState('');
  const [exportBuyer, setExportBuyer] = useState('');
  const [exportPrice, setExportPrice] = useState('');
  const [exportQty, setExportQty] = useState('20');
  if (!camp?.loaded || !view) return <div className="dock-empty" data-testid="market-panel">{t('sys.unavailable')}</div>;
  const cat = camp.catalog!;
  const equipment = cat.equipment;
  const run = (op: string, args: Record<string, unknown>) => store.systemCommand(op, args);
  const offers = view.offers.slice().sort((a, b) => a.id.localeCompare(b.id));
  const contracts = view.contracts.slice().sort((a, b) => b.createdTick - a.createdTick || b.id.localeCompare(a.id));
  const exportableDesigns = view.designs.filter((d) => d.exportable && d.status !== 'retired').slice().sort((a, b) => a.id.localeCompare(b.id));
  const selectedExportDesign = exportableDesigns.find((d) => d.id === exportDesign) ?? exportableDesigns[0];
  const buyerOptions = cat.countries.filter((c) => c.tag !== tag);
  const selectedBuyer = buyerOptions.some((c) => c.tag === exportBuyer)
    ? exportBuyer
    : (buyerOptions.find((c) => c.tag === 'RUS')?.tag ?? buyerOptions[0]?.tag ?? '');
  const derivedCostCents = selectedExportDesign?.stats.costCents ?? 0;
  const defaultPriceUsd = Math.max(1, Math.round((derivedCostCents * 1.25) / 100));
  const priceUsd = exportPrice.trim() === '' ? String(defaultPriceUsd) : exportPrice;
  const priceCents = Math.max(0, Math.round(Number(priceUsd) * 100));
  const exportQtyNum = Math.max(1, Math.min(100, Math.trunc(Number(exportQty) || 20)));
  const buyerBudgetCents = camp.countries?.[selectedBuyer]?.budgetCents ?? 0;
  const exportEmbargoed = view.embargoes.includes(selectedBuyer);
  const exportAffordRisk = priceCents > buyerBudgetCents;
  const exportRiskKey = exportEmbargoed ? 'market.exportRiskEmbargo' : exportAffordRisk ? 'market.exportRiskAfford' : 'market.exportRiskOk';
  const exportListings = view.designExports ?? [];
  const defaultDest = (o: OfferView): string => {
    if (dest[o.id]) return dest[o.id];
    const f = view.formations.find((x) => x.readiness.categories.some((c) => c.category === o.category && c.short > 0));
    return f?.id ?? '';
  };
  const defaultQty = (o: OfferView, formationId: string): number => {
    const f = view.formations.find((x) => x.id === formationId);
    const short = f?.readiness.categories.find((c) => c.category === o.category)?.short ?? 0;
    const q = qty[o.id] ?? Math.max(1, Math.min(o.sellable, short > 0 ? short : o.sellable));
    return Math.max(0, Math.min(o.sellable, q));
  };
  return (
    <div className="market-panel" data-testid="market-panel">
      <section className="panel">
        <div className="panel-head"><h2><Icon name="globe" size={15} /> {t('market.title')}</h2><span className="badge ok"><Flag tag={tag} size={13} /> {t('market.buyer', { tag })}</span><HelpButton chapter="market" /></div>
        <p className="muted small">{t('market.intro')}</p>
        <div className="sys-list">
          {offers.map((o) => {
            const model = equipment[o.model];
            const formationId = defaultDest(o);
            const buyQty = defaultQty(o, formationId);
            const total = buyQty * o.unitPriceCents;
            const risk = o.riskBps ?? 0;
            const insuredOn = risk > 0 && (insured[o.id] ?? true);
            const insuranceCents = insuredOn ? Math.round((total * (o.insuranceRateBps ?? 0)) / 10000) : 0;
            const payable = total + insuranceCents;
            const blocked = o.embargoed || !!o.atWar || o.sellable <= 0;
            return (
              <div key={o.id} className="sys-card offer-card" data-testid={`offer-card-${o.id}`}>
                <div className="row-between">
                  <strong>{t(model?.nameKey ?? o.model)} <span className="mono muted small">{t(o.category)}</span></strong>
                  <span className="badge"><Flag tag={o.seller} size={13} /> {t(`country.${o.seller}`)}</span>
                </div>
                <p className="small muted">{o.designExport && <span className="badge partial" data-testid={`offer-design-${o.id}`}>{t('market.designExport')}</span>} {t(o.nameKey)} · {t('market.offerLine', { seller: o.seller, condition: t(`market.condition.${o.condition}`), price: money(o.unitPriceCents, true), lead: o.leadDays, lot: o.lotSize, interval: o.lotIntervalDays })}</p>
                <div className="design-preview small" data-testid={`offer-stock-${o.id}`}>
                  <span className="eq-pill">{t('market.sellable')} <b>{o.sellable}</b></span>
                  {!o.designExport && <span className="eq-pill">{t('market.onHand')} <b>{o.stockOnHand}</b></span>}
                  {o.designExport && <span className="eq-pill">{t('market.designExport')} <b>{o.buyerTag ? t(`country.${o.buyerTag}`) : '—'}</b></span>}
                  <span className="eq-pill">{t('market.offerCap')} <b>{o.remaining}/{o.quantity}</b></span>
                  {o.embargoed && <span className="badge broken">{t('market.embargoed')}</span>}
                  {o.atWar && <span className="badge broken" data-testid={`offer-atwar-${o.id}`}>{t('market.atWar')}</span>}
                </div>
                <div className="design-preview small" data-testid={`offer-risk-${o.id}`}>
                  <span className="eq-pill">{t('market.routePill', { distance: num(o.distanceKm ?? 0), days: o.routeDays ?? 0 })}</span>
                  <span className="eq-pill">{t('market.capacityPill', { seller: o.seller, used: o.sellerUsed ?? 0, cap: o.sellerCapacity ?? 1, buyer: tag, buyerUsed: o.buyerUsed ?? 0, buyerCap: o.buyerCapacity ?? 1 })}</span>
                  {(o.transportWaitDays ?? 0) > 0 && <span className="eq-pill short">{t('market.waitPill', { days: o.transportWaitDays ?? 0 })}</span>}
                  <span className={`eq-pill ${risk > 0 ? 'short' : ''}`}>{t('market.riskPill', { risk: pct(risk), premium: pct(o.insuranceRateBps ?? 0), cost: money(o.insuranceEstimateCents ?? 0, true) })}</span>
                </div>
                <div className="market-buy">
                  <label className="field inline small"><span>{t('market.destination')}</span>
                    <select data-testid={`offer-dest-${o.id}`} value={formationId} onChange={(e) => setDest({ ...dest, [o.id]: e.target.value })}>
                      <option value="">{t('market.toStockpile')}</option>
                      {view.formations.map((f) => <option key={f.id} value={f.id}>{f.customName || t(f.nameKey ?? f.id)}</option>)}
                    </select>
                  </label>
                  <label className="field inline small"><span>{t('market.qty')}</span>
                    <input type="number" min={1} max={Math.max(1, o.sellable)} value={buyQty} data-testid={`offer-qty-${o.id}`} onChange={(e) => setQty({ ...qty, [o.id]: Math.max(1, Math.trunc(Number(e.target.value) || 1)) })} />
                  </label>
                  {risk > 0 && (
                    <label className="field inline small"><span>{t('market.insure')}</span>
                      <input type="checkbox" data-testid={`offer-insure-${o.id}`} checked={insuredOn} onChange={(e) => setInsured({ ...insured, [o.id]: e.target.checked })} />
                    </label>
                  )}
                  <button type="button" className="btn small primary" data-testid={`offer-buy-${o.id}`} disabled={blocked || buyQty <= 0 || view.budgetCents < payable}
                    title={o.embargoed ? t('market.embargoed') : o.atWar ? t('market.atWar') : !o.affordable ? t('market.cannotAfford') : ''}
                    onClick={() => void run('sign_contract', { buyer: tag, offer: o.id, qty: buyQty, destination: formationId || null, insured: insuredOn })}>
                    {t('market.buy', { qty: buyQty, total: money(payable, true) })}
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </section>

      <section className="panel" data-testid="design-exports-section">
        <div className="panel-head"><h2><Icon name="radar" size={15} /> {t('market.exportTitle')}</h2><span className="muted small">{t('market.exportIntro')}</span></div>
        {exportableDesigns.length === 0 ? (
          <p className="muted small" data-testid="design-export-empty">{t('market.exportNone')}</p>
        ) : selectedExportDesign && (
          <div className="sys-card design-export-card" data-testid="design-export-form">
            <div className="market-buy">
              <label className="field inline small"><span>{t('market.exportDesign')}</span>
                <select data-testid="design-export-design" value={selectedExportDesign.id} onChange={(e) => setExportDesign(e.target.value)}>
                  {exportableDesigns.map((d) => <option key={d.id} value={d.id}>{d.label} r{d.rev}</option>)}
                </select>
              </label>
              <label className="field inline small"><span>{t('market.exportBuyer')}</span>
                <select data-testid="design-export-buyer" value={selectedBuyer} onChange={(e) => setExportBuyer(e.target.value)}>
                  {buyerOptions.map((c) => <option key={c.tag} value={c.tag}>{c.tag} — {t(c.nameKey)}</option>)}
                </select>
              </label>
            </div>
            <div className="market-buy">
              <label className="field inline small"><span>{t('market.exportPrice')}</span>
                <input type="number" min={1} step={1000} value={priceUsd} data-testid="design-export-price" onChange={(e) => setExportPrice(e.target.value)} />
              </label>
              <label className="field inline small"><span>{t('market.exportQty')}</span>
                <input type="number" min={1} max={100} value={exportQty} data-testid="design-export-qty" onChange={(e) => setExportQty(e.target.value)} />
              </label>
              <button type="button" className="btn small primary" data-testid="design-export-list" disabled={!selectedBuyer || priceCents <= 0}
                onClick={() => void run('list_design_offer', { tag, design: selectedExportDesign.id, buyer: selectedBuyer, priceCents, quantity: exportQtyNum })}>
                {t('market.exportList')}
              </button>
            </div>
            <div className="design-preview small" data-testid="design-export-hints">
              <span className="eq-pill">{t('market.exportHintCost', { cost: money(derivedCostCents, true) })}</span>
              <span className="eq-pill">{t('market.exportHintBudget', { buyer: selectedBuyer, budget: money(buyerBudgetCents, true) })}</span>
              <span className={`eq-pill ${exportEmbargoed || exportAffordRisk ? 'short' : ''}`} data-testid="design-export-risk" data-risk={exportEmbargoed ? 'embargo' : exportAffordRisk ? 'afford' : 'ok'}>
                {t(exportRiskKey, { buyer: selectedBuyer })}
              </span>
            </div>
          </div>
        )}
        {exportListings.length > 0 && (
          <div className="sys-list" data-testid="design-listings">
            {(exportListings ?? []).map((o) => (
              <div key={o.id} className="sys-card offer-card" data-testid={`design-listing-${o.id}`}>
                <div className="row-between">
                  <strong>{t(equipment[o.model]?.nameKey ?? o.model)} <span className="muted small">→ {o.buyerTag ? t(`country.${o.buyerTag}`) : '—'}</span></strong>
                  <span className="badge ok">{t('market.exportListings')}</span>
                </div>
                <p className="small muted">{t('market.exportListingLine', { buyer: o.buyerTag ?? '—', price: money(o.unitPriceCents, true), remaining: o.remaining, quantity: o.quantity })}</p>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="panel">
        <div className="panel-head"><h2>{t('market.contracts')}</h2><span className="muted small">{t('market.contractsNote')}</span></div>
        {contracts.length === 0 && <p className="muted small" data-testid="contracts-empty">{t('market.noContracts')}</p>}
        <div className="sys-list">
          {contracts.map((c) => <ContractCard key={c.id} c={c} tag={tag} equipment={equipment} run={run} />)}
        </div>
      </section>

      <section className="panel">
        <div className="panel-head"><h2>{t('market.ledger')}</h2><span className="muted small">{t('market.budgetLine', { budget: money(view.budgetCents, true), income: money(view.incomePerDay, true) })}</span></div>
        <ul className="market-log small" data-testid="market-log">
          {(camp.log ?? []).slice(0, 12).map((l, i) => (
            <li key={`${l.tick}-${l.key}-${i}`}>
              <span className="mono muted">{date(l.tick)}</span> {l.tag ? `[${l.tag}] ` : ''}
              {t(`sys.log.${l.key}`, l.vars ?? {})}
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}

function ContractCard(props: { c: ContractView; tag: string; equipment: Record<string, { nameKey: string }>; run: (op: string, args: Record<string, unknown>) => Promise<{ ok: boolean; code?: string }> }) {
  const { t, money, date, num, pct } = useI18n();
  const { c, tag, equipment, run } = props;
  const isBuyer = c.buyerTag === tag;
  const delivered = c.shipments.filter((s) => s.status === 'delivered').reduce((n, s) => n + s.qty, 0);
  return (
    <div className="sys-card contract-card" data-testid={`contract-card-${c.id}`} data-status={c.status}>
      <div className="row-between">
        <strong>{t(equipment[c.modelId]?.nameKey ?? c.modelId)} <span className="mono muted small">×{c.qty}</span></strong>
        <span className={`badge ${contractTone(c.status)}`} data-testid={`contract-status-${c.id}`}>{t(`market.contract.status.${c.status}`)}</span>
      </div>
      <div className="small muted">
        {t('market.contractParties', { seller: c.sellerTag, buyer: c.buyerTag, total: money(c.totalCents, true), unit: money(c.unitPriceCents, true) })}
      </div>
      <div className="design-preview small">
        <span className="eq-pill">{t('market.paid')} <b>{money(c.paidCents, true)}</b></span>
        <span className="eq-pill">{t('market.refunded')} <b>{money(c.refundedCents, true)}</b></span>
        <span className="eq-pill">{t('market.sellerReceived')} <b>{money(c.sellerReceivedCents, true)}</b></span>
        <span className="eq-pill">{t('market.reserved')} <b>{c.reservedQty}</b></span>
        <span className="eq-pill">{t('market.delivered')} <b>{delivered}/{c.qty}</b></span>
      </div>
      <div className="design-preview small" data-testid={`contract-risk-${c.id}`}>
        <span className="eq-pill">{t('market.contractRoute', { distance: num(c.distanceKm ?? 0), days: c.routeDays ?? 0 })}</span>
        {(c.transportDelayDays ?? 0) > 0 && <span className="eq-pill short">{t('market.contractDelay', { days: c.transportDelayDays ?? 0 })}</span>}
        <span className={`eq-pill ${(c.riskBps ?? 0) > 0 ? 'short' : ''}`}>{t('market.contractRisk', { risk: pct(c.riskBps ?? 0) })}</span>
        <span className="eq-pill">{c.insured ? t('market.contractInsured', { cost: money(c.insuranceCents ?? 0, true) }) : t('market.contractUninsured')}</span>
        {(c.lostQty ?? 0) > 0 && <span className="eq-pill short">{t('market.contractLost', { qty: c.lostQty ?? 0 })}</span>}
      </div>
      <ol className="shipment-list small" data-testid={`contract-shipments-${c.id}`}>
        {c.shipments.map((s) => (
          <li key={s.index} className={s.status}>
            <span className="mono">{t('market.shipment', { n: s.index + 1 })}</span> · {s.qty} × · {date(s.dueTick)}
            <span className={`badge ${s.status === 'delivered' ? 'ok' : s.status === 'pending' ? 'partial' : 'broken'}`}>{t(`market.shipment.status.${s.status}`)}</span>
          </li>
        ))}
      </ol>
      {c.status === 'active' && isBuyer && (
        <div className="button-row">
          <button type="button" className="btn small" data-testid={`contract-cancel-${c.id}`} onClick={() => void run('cancel_contract', { tag, contract: c.id })}>{t('market.cancel')}</button>
          <button type="button" className="btn small ghost" data-testid={`contract-interrupt-${c.id}`} title={t('market.interruptHint')} onClick={() => void run('interrupt_contract', { tag, contract: c.id })}>{t('market.interrupt')}</button>
        </div>
      )}
    </div>
  );
}
