import { useI18n } from '../i18n';
import type { MirrorState } from '../sim/mirror';
import { entryText } from './newsText';

const ROUTINE_KEYS = new Set(['news.advanced', 'news.cleared', 'news.restored']);

export function WeeklyBrief({ state }: { state: MirrorState }) {
  const { t } = useI18n();
  const week = Math.floor(state.tick / 7) + 1;
  const notable = state.news
    .filter((e) => !ROUTINE_KEYS.has(e.key) && e.tick > state.tick - 7 && e.tick <= state.tick)
    .reverse();
  return (
    <section className="panel weekly-brief" data-testid="weekly-brief">
      <div className="panel-head">
        <h2>{t('news.weeklyBrief')}</h2>
        <span className="muted small">{t('brief.week', { week })}</span>
      </div>
      <p className="muted small" data-testid="weekly-brief-count">
        {t('news.weeklyBrief.count', { count: notable.length })}
      </p>
      {notable.length === 0 ? (
        <p className="muted small">{t('news.weeklyBrief.empty')}</p>
      ) : (
        <ul className="plain-list">
          {notable.map((entry) => (
            <li key={entry.id} className="news-item">
              {entryText(entry, t)}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
