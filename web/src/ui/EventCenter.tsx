// Illustrated event system: notification toasts, cinematic event modal, choices, history hooks.

import { useEffect, useMemo } from 'react';
import { useI18n } from '../i18n';
import { useCampaign } from '../campaign/CampaignContext';
import { useUi, uiStore } from './uiState';
import { getCharacter } from '../campaign/roster';
import { Portrait } from './Portrait';
import { Flag } from './Flag';
import { Icon } from './icons';
import type { CampaignEvent, EventKind } from '../campaign/types';
import { sound } from '../audio/sound';

function kindIcon(kind: EventKind): 'crisis' | 'politics' | 'diplomacy' | 'war' | 'globe' | 'info' {
  switch (kind) {
    case 'decision': return 'crisis';
    case 'national': return 'politics';
    case 'diplomatic': return 'diplomacy';
    case 'military': return 'war';
    case 'global': return 'globe';
    default: return 'info';
  }
}

export function eventTitle(ev: CampaignEvent, t: (k: string, v?: Record<string, string | number>) => string): string {
  const country = ev.tag ? t(`country.${ev.tag}`) : ev.countryTag ? t(`country.${ev.countryTag}`) : '';
  return t(ev.titleKey, { ...(ev.vars ?? {}), country, tick: ev.tick });
}

export function eventBody(ev: CampaignEvent, t: (k: string, v?: Record<string, string | number>) => string): string {
  const country = ev.countryTag ? t(`country.${ev.countryTag}`) : ev.tag ? t(`country.${ev.tag}`) : '';
  if (ev.source === 'sim' && ev.newsKey) {
    if (ev.newsKey === 'news.un.passed' || ev.newsKey === 'news.un.failed' || ev.newsKey.startsWith('news.un.')) {
      return t(ev.newsKey, { label: t(ev.labelKey ?? 'common.none'), country });
    }
    if (ev.newsKey === 'news.occupied') {
      return t(ev.newsKey, { state: ev.vars?.state ?? '', country });
    }
    return t(ev.newsKey, { label: t(ev.labelKey ?? 'reject.unknown'), country });
  }
  const character = getCharacter(ev.characterId);
  return t(ev.bodyKey, { ...(ev.vars ?? {}), country, name: character?.name ?? '', role: character ? t(`role.${character.role}`) : '' });
}

/** Original editorial-style vector illustration for each event family. */
export function EventIllustration(props: { kind: EventKind }) {
  const k = props.kind;
  const tones: Record<string, [string, string, string]> = {
    decision: ['#3a1116', '#14090b', '#e04652'],
    national: ['#2c2414', '#0f0e0b', '#d9a24c'],
    diplomatic: ['#12262d', '#0a1116', '#4fb3a6'],
    military: ['#2a1b16', '#0f0c0b', '#e0704a'],
    global: ['#1a2033', '#0b0e16', '#d7b26c'],
    info: ['#1c242b', '#0c1116', '#d7b26c'],
  };
  const [c1, c2, accent] = tones[k] ?? tones.info;
  const id = `evg-${k}`;
  return (
    <svg className="event-illustration" viewBox="0 0 320 96" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor={c1} />
          <stop offset="100%" stopColor={c2} />
        </linearGradient>
        <radialGradient id={`${id}-glow`} cx="70%" cy="30%" r="70%">
          <stop offset="0%" stopColor={accent} stopOpacity="0.38" />
          <stop offset="100%" stopColor={accent} stopOpacity="0" />
        </radialGradient>
      </defs>
      <rect width="320" height="96" fill={`url(#${id})`} />
      <rect width="320" height="96" fill={`url(#${id}-glow)`} />
      {/* fine cartographic grid */}
      {Array.from({ length: 8 }).map((_, i) => (
        <line key={`v${i}`} x1={i * 46} y1="0" x2={i * 46 + 18} y2="96" stroke="rgba(240,230,210,0.07)" strokeWidth="1" />
      ))}
      {Array.from({ length: 4 }).map((_, i) => (
        <line key={`h${i}`} x1="0" y1={18 + i * 22} x2="320" y2={18 + i * 22} stroke="rgba(240,230,210,0.06)" strokeWidth="1" />
      ))}
      {k === 'decision' || k === 'national' ? (
        <>
          {/* skyline + falling/rising trend line */}
          <path d="M0 96 L0 72 L18 72 L18 60 L32 60 L32 76 L50 76 L50 56 L64 56 L64 70 L82 70 L82 48 L96 48 L96 68 L118 68 L118 74 L150 74 L150 96 Z" fill="rgba(8,10,13,0.55)" />
          <path d="M150 78 L172 66 L192 70 L214 52 L236 58 L258 40 L282 46 L304 28 L320 32" fill="none" stroke={accent} strokeWidth="2" />
          <path d="M258 40 L258 16 M252 22 H264" stroke="rgba(240,230,210,0.35)" strokeWidth="1" />
          <circle cx="282" cy="46" r="3" fill={accent} />
        </>
      ) : null}
      {k === 'diplomatic' ? (
        <>
          <circle cx="238" cy="50" r="34" fill="none" stroke="rgba(240,230,210,0.18)" strokeWidth="1" />
          <ellipse cx="238" cy="50" rx="16" ry="34" fill="none" stroke="rgba(240,230,210,0.14)" strokeWidth="1" />
          <line x1="204" y1="50" x2="272" y2="50" stroke="rgba(240,230,210,0.16)" strokeWidth="1" />
          <line x1="238" y1="16" x2="238" y2="84" stroke="rgba(240,230,210,0.12)" strokeWidth="1" />
          <path d="M40 64 Q100 20 188 48" fill="none" stroke={accent} strokeWidth="1.6" strokeDasharray="4 4" />
          <rect x="34" y="48" width="28" height="18" fill="rgba(10,15,20,0.8)" stroke={accent} strokeWidth="1" />
          <rect x="196" y="38" width="28" height="18" fill="rgba(10,15,20,0.8)" stroke={accent} strokeWidth="1" />
          <path d="M60 40 L88 26 L96 32 L68 46 Z" fill="rgba(240,230,210,0.22)" />
        </>
      ) : null}
      {k === 'military' ? (
        <>
          {[26, 40, 54, 68].map((r, i) => (
            <circle key={r} cx="238" cy="52" r={r} fill="none" stroke={i % 2 ? 'rgba(224,112,74,0.24)' : 'rgba(240,230,210,0.12)'} strokeWidth="1" />
          ))}
          <path d="M238 52 L238 12" stroke={accent} strokeWidth="1.4" />
          <path d="M238 52 L292 70" stroke={accent} strokeWidth="1.4" opacity="0.7" />
          <path d="M22 78 L70 46 L96 58 L128 34 L156 46" fill="none" stroke="rgba(240,230,210,0.4)" strokeWidth="1.6" />
          <path d="M128 34 L136 40 M128 34 L131 45 M128 34 L137 30" stroke={accent} strokeWidth="1.4" fill="none" />
          {[0, 1, 2].map((i) => (<rect key={i} x={30 + i * 22} y={70} width="14" height="8" fill="rgba(10,14,18,0.8)" stroke={accent} strokeWidth="1" />))}
        </>
      ) : null}
      {k === 'global' ? (
        <>
          {[18, 36, 54].map((r) => (<circle key={r} cx="160" cy="48" r={r} fill="none" stroke="rgba(215,178,108,0.28)" strokeWidth="1" />))}
          <circle cx="160" cy="48" r="6" fill={accent} />
          <path d="M160 48 L236 22" stroke={accent} strokeWidth="1.2" />
          <path d="M160 48 L84 74" stroke="rgba(240,230,210,0.35)" strokeWidth="1.2" />
        </>
      ) : null}
      {k === 'info' ? (
        <>
          <rect x="26" y="20" width="112" height="62" fill="rgba(8,11,15,0.55)" stroke="rgba(240,230,210,0.25)" strokeWidth="1" />
          {[32, 42, 52, 62].map((y, i) => (<line key={y} x1="36" y1={y} x2={i === 0 ? 88 : i % 2 ? 108 : 124} y2={y} stroke={i === 0 ? accent : 'rgba(240,230,210,0.3)'} strokeWidth={i === 0 ? 2 : 1.2} />))}
          <rect x="174" y="26" width="118" height="46" fill="rgba(8,11,15,0.4)" stroke="rgba(240,230,210,0.18)" strokeWidth="1" />
          <path d="M186 58 L206 42 L222 50 L244 34 L266 40 L280 32" fill="none" stroke={accent} strokeWidth="1.6" />
        </>
      ) : null}
      <rect x="0.5" y="0.5" width="319" height="95" fill="none" stroke="rgba(240,230,210,0.14)" />
    </svg>
  );
}

export function EventToasts() {
  const { t, date } = useI18n();
  const { store, snap } = useCampaign();
  const activeTag = snap.state.activeTag;
  const toasts = useMemo(
    () => [...snap.state.events].reverse().filter((e) => !e.read && (!e.tag || e.tag === activeTag)).slice(0, 3),
    [snap.state.events, activeTag],
  );
  if (toasts.length === 0) return null;
  return (
    <div className="event-toasts" data-testid="event-toasts" aria-live="polite">
      {toasts.map((ev) => {
        const ch = getCharacter(ev.characterId);
        return (
          <button
            key={ev.id}
            type="button"
            className={`event-toast kind-${ev.kind}`}
            data-testid={`event-toast-${ev.id}`}
            onClick={() => { sound.play('event'); store.markEventRead(ev.id); uiStore.openEvent(ev.id); }}
          >
            <Portrait character={ch} size={42} />
            <span className="event-toast-body">
              <span className="event-toast-meta"><Icon name={kindIcon(ev.kind)} size={11} /> {t(`event.kind.${ev.kind}`)} · {date(ev.tick)}</span>
              <strong>{eventTitle(ev, t)}</strong>
              {ev.kind === 'decision' && <small>{t('event.requiresDecision')}</small>}
            </span>
            <Icon name="chevronRight" size={14} />
          </button>
        );
      })}
    </div>
  );
}

export function EventCenter() {
  const { t, date } = useI18n();
  const { store, snap } = useCampaign();
  const ui = useUi();
  const events = snap.state.events;
  const modalEvent = ui.eventId ? events.find((e) => e.id === ui.eventId) ?? null : null;

  useEffect(() => {
    if (ui.eventId) sound.play('event');
    if (!ui.eventId) return undefined;
    const onKey = (ev: KeyboardEvent) => { if (ev.key === 'Escape') uiStore.openEvent(null); };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [ui.eventId]);

  const character = modalEvent ? getCharacter(modalEvent.characterId) : null;
  const modalTag = modalEvent?.tag ?? modalEvent?.countryTag ?? null;

  const locate = (ev: CampaignEvent) => {
    uiStore.openEvent(null);
    if (ev.tag || ev.countryTag) uiStore.openCountry(ev.tag ?? ev.countryTag ?? '');
    if (ev.x !== undefined && ev.y !== undefined) uiStore.focusMap(ev.x, ev.y, 3.6);
    else if (ev.characterId) uiStore.openCharacter(ev.characterId);
  };

  return (
    <>
      {modalEvent && (
        <div className="event-backdrop" role="presentation" onClick={() => uiStore.openEvent(null)}>
          <article className={`event-modal kind-${modalEvent.kind}`} role="dialog" aria-modal="true" aria-label={eventTitle(modalEvent, t)} data-testid="event-modal" data-event={modalEvent.id} onClick={(ev) => ev.stopPropagation()}>
            <div className="event-hero">
              <EventIllustration kind={modalEvent.kind} />
              <div className="event-hero-meta">
                <span className="event-kind"><Icon name={kindIcon(modalEvent.kind)} size={13} /> {t(`event.kind.${modalEvent.kind}`)}</span>
                <span>{date(modalEvent.tick)}</span>
                {modalTag && <span className="event-country"><Flag tag={modalTag} size={14} /> {t(`country.${modalTag}`)}</span>}
              </div>
              <button type="button" className="event-close" data-testid="event-close" aria-label={t('common.close')} onClick={() => uiStore.openEvent(null)}><Icon name="close" size={16} /></button>
            </div>
            <div className="event-content">
              <div className="event-headline">
                <span className="event-eyebrow">{t('event.dispatch')}</span>
                <h2>{eventTitle(modalEvent, t)}</h2>
              </div>
              <div className="event-body-row">
                {character && (
                  <button type="button" className="event-portrait" onClick={() => { uiStore.openEvent(null); uiStore.openCharacter(character.id); }}>
                    <Portrait character={character} size={96} eager />
                    <span><strong>{character.name}</strong><small>{t(`role.${character.role}`)}</small></span>
                  </button>
                )}
                <p className="event-text">{eventBody(modalEvent, t)}</p>
              </div>
              {modalEvent.resolvedChoice ? (
                <div className="event-resolved" data-testid="event-resolved">
                  <Icon name="check" size={14} />
                  <span>{t('event.resolvedAs', { choice: t(modalEvent.choices?.find((c) => c.id === modalEvent.resolvedChoice)?.labelKey ?? 'event.choice.acknowledge') })}</span>
                </div>
              ) : (
                <div className="event-choices" data-testid="event-choices">
                  {(modalEvent.choices ?? [{ id: 'acknowledge', labelKey: 'event.choice.acknowledge' }]).map((choice) => (
                    <button
                      key={choice.id}
                      type="button"
                      className={`event-choice ${choice.id === 'acknowledge' ? 'neutral' : ''}`}
                      data-testid={`event-choice-${choice.id}`}
                      onClick={() => { sound.play('paper'); store.resolveEvent(modalEvent.id, choice.id); }}
                    >
                      <span className="event-choice-label">{t(choice.labelKey)}</span>
                      {choice.effectKey && <small>{t(choice.effectKey)}</small>}
                      <Icon name="arrowRight" size={14} />
                    </button>
                  ))}
                </div>
              )}
              <div className="event-actions">
                <button type="button" className="btn small" data-testid="event-locate" onClick={() => locate(modalEvent)}>
                  <Icon name="mapPin" size={13} /> {t('event.locate')}
                </button>
                <button type="button" className="btn small primary" data-testid="event-dismiss" onClick={() => uiStore.openEvent(null)}>
                  {t('event.close')}
                </button>
              </div>
            </div>
          </article>
        </div>
      )}
    </>
  );
}
