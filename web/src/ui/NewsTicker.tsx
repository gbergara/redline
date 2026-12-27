import { useI18n } from '../i18n';
import type { MirrorState } from '../sim/mirror';
import { entryText } from './newsText';

export function NewsTicker({ state }: { state: MirrorState }) {
  const { t } = useI18n();
  const entries = [...state.news].reverse().slice(0, 30);
  return (
    <section className="panel news-panel" data-testid="news-ticker">
      <div className="panel-head">
        <h2>{t('news.title')}</h2>
        {state.news.length > 0 && (
          <span className="muted small">{t('news.max', { count: entries.length })}</span>
        )}
      </div>
      {entries.length === 0 ? (
        <p className="muted small">{t('news.empty')}</p>
      ) : (
        <ol className="news-list">
          {entries.map((entry) => (
            <li
              key={entry.id}
              data-testid="news-entry"
              data-key={entry.key}
              className={`news-item news-${entry.key.replace(/\./g, '-')}`}
            >
              <span className="news-tick">{t('news.tick', { tick: entry.tick })}</span>{' '}
              <span className="news-text">{entryText(entry, t)}</span>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}
