// Contextual field-manual button used in major screen headers: opens the searchable guide on the
// matching chapter without leaving the current campaign state.
import { useI18n } from '../i18n';
import { uiStore } from './uiState';
import { sound } from '../audio/sound';

export function HelpButton(props: { chapter: string; testId?: string }) {
  const { t } = useI18n();
  return (
    <button
      type="button"
      className="help-btn"
      data-testid={props.testId ?? `help-${props.chapter}`}
      aria-label={t('help.open')}
      title={t('help.open')}
      onClick={(e) => { e.stopPropagation(); sound.play('click'); uiStore.openGuide(props.chapter); }}
    >
      ?
    </button>
  );
}
