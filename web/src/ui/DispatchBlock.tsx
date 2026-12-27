// Pending dated dispatches for the government dock (events & choices resolved by the simulation).

import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { Icon } from './icons';
import { useSystems } from './useSystems';

/** Dated events waiting for a decision in the government dock. */
export function EventDispatchBlock() {
  const { t } = useI18n();
  const { store } = useCampaign();
  const { camp, tag } = useSystems();
  if (!camp?.loaded) return null;
  const eligible = (camp.events?.eligible?.[tag] ?? []).filter((id) => !(camp.events?.resolved ?? {})[id]);
  if (eligible.length === 0) return null;
  return (
    <section className="panel dispatch-panel" data-testid="dispatch-panel">
      <div className="panel-head"><h2><Icon name="crisis" size={15} /> {t('dispatch.title')}</h2><span className="badge warn">{eligible.length}</span></div>
      {eligible.map((id) => {
        const ev = camp.catalog?.events.find((e) => e.id === id);
        if (!ev) return null;
        return (
          <div key={id} className="sys-card dispatch-card" data-testid={`dispatch-${id}`}>
            <strong>{t(ev.nameKey)}</strong>
            <p className="small muted">{t(ev.bodyKey)}</p>
            <div className="button-row">
              {ev.choices.map((ch) => (
                <button key={ch.id} type="button" className="btn small" data-testid={`dispatch-${id}-${ch.id}`} onClick={() => void store.systemCommand('resolve_event', { tag, event: id, choice: ch.id })}>
                  {t(ch.labelKey)}
                </button>
              ))}
            </div>
          </div>
        );
      })}
    </section>
  );
}
