// Accessible, pinnable explanation tooltip for values whose meaning, formula and improvement path
// matter. Hover/focus reveals; click pins until clicked again, Escape or an outside press.
import { useEffect, useRef, useState } from 'react';
import { useI18n } from '../i18n';
import { Icon } from './icons';

export function InfoTip(props: { title: string; body: string; formula?: string; improve?: string; testId?: string; placement?: 'top' | 'bottom' }) {
  const { t } = useI18n();
  const [hover, setHover] = useState(false);
  const [pinned, setPinned] = useState(false);
  const wrapRef = useRef<HTMLSpanElement | null>(null);
  const open = hover || pinned;
  useEffect(() => {
    if (!pinned) return undefined;
    const onDown = (ev: PointerEvent) => {
      if (wrapRef.current && ev.target instanceof Node && !wrapRef.current.contains(ev.target)) setPinned(false);
    };
    const onKey = (ev: KeyboardEvent) => { if (ev.key === 'Escape') { setPinned(false); ev.stopPropagation(); } };
    window.addEventListener('pointerdown', onDown);
    window.addEventListener('keydown', onKey, true);
    return () => { window.removeEventListener('pointerdown', onDown); window.removeEventListener('keydown', onKey, true); };
  }, [pinned]);
  return (
    <span ref={wrapRef} className={`infotip ${open ? 'open' : ''}`} onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}>
      <button
        type="button"
        className="infotip-trigger"
        aria-label={`${t('tip.about')}: ${props.title}`}
        aria-expanded={open}
        data-testid={props.testId}
        onClick={(e) => { e.stopPropagation(); setPinned((v) => !v); }}
        onFocus={() => setHover(true)}
        onBlur={() => setHover(false)}
      >
        <Icon name="info" size={11} />
      </button>
      {open && (
        <span className={`infotip-panel placement-${props.placement ?? 'top'}`} role="tooltip">
          <strong className="infotip-title">{props.title}</strong>
          <span className="infotip-body">{props.body}</span>
          {props.formula && <span className="infotip-formula"><b>{t('tip.formula')}</b> {props.formula}</span>}
          {props.improve && <span className="infotip-improve"><b>{t('tip.improve')}</b> {props.improve}</span>}
          <span className="infotip-pin">{pinned ? t('tip.pinned') : t('tip.pinHint')}</span>
        </span>
      )}
    </span>
  );
}
