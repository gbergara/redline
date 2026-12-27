import { useI18n } from '../i18n';
import type { MirrorState } from '../sim/mirror';
import { entryText } from './newsText';

export function WorldTimeline({ state }: { state: MirrorState }) {
  const { t, date } = useI18n();
  const entries = [...state.timeline].reverse().slice(0, 40);
  return (
    <section className="panel world-timeline" data-testid="world-timeline">
      <div className="panel-head">
        <h2>{t('news.timeline')}</h2>
      </div>
      {entries.length === 0 ? (
        <p className="muted small">{t('news.timeline.empty')}</p>
      ) : (
        <ol className="plain-list timeline-list">
          {entries.map((entry) => (
            <li key={entry.id} data-testid="timeline-entry">
              {t('news.timeline.entry', { date: date(entry.tick), text: entryText(entry, t) })}
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}
