import { useI18n } from '../i18n';
import type { MirrorState } from '../sim/mirror';
import { entryText } from './newsText';

export function CrisisDeskModal(props: {
  state: MirrorState;
  open: boolean;
  onClose: () => void;
}) {
  const { state, open, onClose } = props;
  const { t } = useI18n();
  if (!open) return null;
  const entries = state.news
    .filter((e) => e.key.startsWith('news.crisis'))
    .slice(-8)
    .reverse();
  return (
    <div className="modal-backdrop" role="presentation" onClick={onClose}>
      <div
        className="modal crisis-desk"
        role="dialog"
        aria-modal="true"
        aria-label={t('news.crisisDesk')}
        data-testid="crisis-desk-modal"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="panel-head">
          <h2>{t('news.crisisDesk.title', { tick: state.tick })}</h2>
          <button
            type="button"
            className="btn small"
            data-testid="crisis-desk-close"
            onClick={onClose}
          >
            {t('news.crisisDesk.close')}
          </button>
        </div>
        {entries.length === 0 ? (
          <p className="muted" data-testid="crisis-desk-empty">
            {t('news.crisisDesk.empty')}
          </p>
        ) : (
          <ul className="plain-list crisis-list">
            {entries.map((entry) => (
              <li key={entry.id} className="news-item">
                <span className="news-tick">{t('news.tick', { tick: entry.tick })}</span>{' '}
                {entryText(entry, t)}
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
