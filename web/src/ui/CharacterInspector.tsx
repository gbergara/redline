// Character inspector: portrait, biography, traits, competencies, current office and colleagues.

import { useEffect } from 'react';
import { useI18n } from '../i18n';
import { useUi, uiStore, type UiState } from './uiState';
import { getCharacter, charactersOf, TRAIT_DEFS, roleTitleKey } from '../campaign/roster';
import { traitEffectLines } from '../campaign/logic';
import { useCampaign } from '../campaign/CampaignContext';
import { Portrait } from './Portrait';
import { Flag } from './Flag';
import { Icon } from './icons';
import type { CampaignSnapshot, Character } from '../campaign/types';

export function statPct(v: number): number {
  return Math.round((v / 10) * 100);
}

export function CharacterCardMini(props: { c: Character; onClick?: () => void; size?: number; showRole?: boolean }) {
  const { t } = useI18n();
  const { c, onClick, size = 48, showRole = true } = props;
  return (
    <button type="button" className="char-mini" onClick={onClick ?? (() => uiStore.openCharacter(c.id))} data-testid={`char-mini-${c.id}`}>
      <Portrait character={c} size={size} eager={size >= 96} />
      <span className="char-mini-body">
        <strong>{c.name}</strong>
        {showRole && <span>{t(roleTitleKey(c.role))}</span>}
      </span>
    </button>
  );
}

export function TraitChips(props: { c: Character; state: CampaignSnapshot['state']; compact?: boolean }) {
  const { t } = useI18n();
  const lines = traitEffectLines(props.c, props.state);
  if (props.compact) {
    return (
      <span className="trait-chips compact">
        {props.c.traits.map((tr) => {
          const def = TRAIT_DEFS[tr];
          if (!def) return null;
          return (
            <span key={tr} className="trait-chip" title={`${t(def.labelKey)} — ${t(def.descKey)}`}>
              <Icon name={def.icon} size={11} />
            </span>
          );
        })}
      </span>
    );
  }
  return (
    <div className="trait-chips">
      {lines.map((l) => {
        const def = TRAIT_DEFS[l.trait];
        if (!def) return null;
        return (
          <span key={l.trait} className="trait-chip" title={t(def.descKey)}>
            <Icon name={def.icon} size={12} />
            <span>{t(def.labelKey)}</span>
            {l.value && <b>{l.value}</b>}
          </span>
        );
      })}
    </div>
  );
}

function StatBar(props: { labelKey: string; value: number }) {
  const { t } = useI18n();
  return (
    <div className="dossier-stat">
      <span className="dossier-stat-label">{t(props.labelKey)}</span>
      <span className="dossier-stat-track"><i style={{ width: `${statPct(props.value)}%` }} /></span>
      <b>{props.value}</b>
    </div>
  );
}

export function CharacterInspectorOverlay(props: { ui?: UiState }) {
  const { t } = useI18n();
  const live = useUi();
  const ui = props.ui ?? live;
  const { snap } = useCampaign();
  const character = getCharacter(ui.inspectedCharacterId);
  useEffect(() => {
    if (!character) return undefined;
    const onKey = (ev: KeyboardEvent) => { if (ev.key === 'Escape') uiStore.openCharacter(null); };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [character]);
  if (!character) return null;
  const tag = character.tag;
  const appt = snap.state.appointments[tag] ?? {};
  const officeKey = Object.entries(appt).find(([, id]) => id === character.id)?.[0];
  const colleagues = charactersOf(tag).filter((c) => c.id !== character.id);
  return (
    <div className="dossier-backdrop" role="presentation" onClick={() => uiStore.openCharacter(null)}>
      <aside className="dossier" role="dialog" aria-modal="true" aria-label={character.name} data-testid="character-inspector" onClick={(ev) => ev.stopPropagation()}>
        <header className="dossier-head">
          <div className="dossier-title">
            <span className="dossier-eyebrow">{t('dossier.eyebrow')}</span>
            <h2>{character.name}</h2>
            <p className="dossier-role">{character.title} · <Flag tag={tag} size={15} /> {character.country}</p>
          </div>
          <button type="button" className="btn small" data-testid="character-inspector-close" onClick={() => uiStore.openCharacter(null)} aria-label={t('common.close')}>
            <Icon name="close" size={14} />
          </button>
        </header>
        <div className="dossier-body">
          <div className="dossier-portrait-col">
            <Portrait character={character} size={232} eager />
            <div className="dossier-facts">
              <div><span>{t('dossier.age')}</span><b>{t('dossier.years', { age: character.age })}</b></div>
              <div><span>{t('dossier.role')}</span><b>{officeKey ? t(`role.${officeKey}`) : t(roleTitleKey(character.role))}</b></div>
              <div><span>{t('dossier.nationality')}</span><b>{character.demonym}</b></div>
              <div><span>{t('dossier.office')}</span><b>{character.title}</b></div>
            </div>
            <TraitChips c={character} state={snap.state} />
          </div>
          <div className="dossier-main-col">
            <section>
              <h3>{t('dossier.profile')}</h3>
              <p className="dossier-bio">{character.appearance}</p>
              <p className="dossier-bio">{character.personality}</p>
            </section>
            <section>
              <h3>{t('dossier.competencies')}</h3>
              <div className="dossier-stats">
                <StatBar labelKey="stat.econ" value={character.stats.econ} />
                <StatBar labelKey="stat.diplo" value={character.stats.diplo} />
                <StatBar labelKey="stat.mil" value={character.stats.mil} />
                <StatBar labelKey="stat.intel" value={character.stats.intel} />
                <StatBar labelKey="stat.admin" value={character.stats.admin} />
              </div>
            </section>
            <section>
              <h3>{t('dossier.traits')}</h3>
              <ul className="dossier-traits">
                {character.traits.map((tr) => {
                  const def = TRAIT_DEFS[tr];
                  if (!def) return null;
                  return (
                    <li key={tr}>
                      <Icon name={def.icon} size={13} />
                      <span><b>{t(def.labelKey)}</b> — {t(def.descKey)}</span>
                    </li>
                  );
                })}
              </ul>
              {character.role === 'general' && (
                <p className="dossier-note">{t('dossier.generalNote')}</p>
              )}
              {(character.role === 'finance' || character.role === 'foreign' || character.role === 'defence') && (
                <p className="dossier-note">{t('dossier.ministerNote')}</p>
              )}
            </section>
            <section>
              <h3>{t('dossier.workingRelations')}</h3>
              <div className="dossier-colleagues">
                {colleagues.map((c) => (
                  <CharacterCardMini key={c.id} c={c} size={48} onClick={() => uiStore.openCharacter(c.id)} />
                ))}
              </div>
            </section>
            <section>
              <h3>{t('dossier.career')}</h3>
              <ol className="dossier-career">
                <li>{t('career.current', { title: character.title, country: character.country })}</li>
                <li>{t(`career.${character.role}`, { age: Math.max(28, character.age - 6), country: character.country })}</li>
                <li>{t('career.early', { age: Math.max(24, character.age - 14), country: character.country })}</li>
              </ol>
            </section>
          </div>
        </div>
        <footer className="dossier-foot">
          <span className="muted small">{t('dossier.footer')}</span>
        </footer>
      </aside>
    </div>
  );
}
