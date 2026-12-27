import { useI18n } from '../i18n';
import type { MirrorState } from '../sim/mirror';

export function RejectionBanner({ state, panel }: { state: MirrorState; panel: string }) {
  const { t } = useI18n();
  if (!state.lastRejection) return null;
  const code = state.lastRejection.code;
  return (
    <p className="rejection" role="alert" data-testid={`rejection-${panel}`}>
      {t('news.rejected', { label: t(code) })}
    </p>
  );
}
