import { useSyncExternalStore } from 'react';

// Small UI-state store shared by the map-first workspace: dock sections, inspected character and
// country, battle inspector, active event modal, map camera focus requests and sound settings.

export type LeftSection = 'government' | 'diplomacy' | 'economy' | 'construction' | 'intelligence';

export interface UiPreferences {
  leftOpen: boolean;
  rightOpen: boolean;
  soundMuted: boolean;
  musicOn: boolean;
  soundVolume: number;
  mapFirst: boolean;
}

export interface UiState {
  leftSection: LeftSection;
  inspectedCharacterId: string | null;
  inspectedCountryTag: string | null;
  battleOpen: boolean;
  eventId: string | null;
  focusRequest: { x: number; y: number; zoom?: number; token: number } | null;
  leftOpen: boolean;
  rightOpen: boolean;
  soundMuted: boolean;
  musicOn: boolean;
  soundVolume: number;
  tabHint: string | null;
  inspectedArmyId: string | null;
}

const PREFS_KEY = 'redline.ui.prefs.v1';

function loadPrefs(): Pick<UiState, 'leftOpen' | 'rightOpen' | 'soundMuted' | 'musicOn' | 'soundVolume'> {
  try {
    const raw = window.localStorage.getItem(PREFS_KEY);
    if (raw) {
      const p = JSON.parse(raw) as Partial<UiState>;
      return {
        leftOpen: p.leftOpen ?? true,
        rightOpen: p.rightOpen ?? true,
        soundMuted: p.soundMuted ?? false,
        musicOn: p.musicOn ?? false,
        soundVolume: typeof p.soundVolume === 'number' ? Math.max(0, Math.min(1, p.soundVolume)) : 0.55,
      };
    }
  } catch { /* ignore */ }
  return { leftOpen: true, rightOpen: true, soundMuted: false, musicOn: false, soundVolume: 0.55 };
}

class UiStore {
  private state: UiState = {
    leftSection: 'government',
    inspectedCharacterId: null,
    inspectedCountryTag: null,
    battleOpen: false,
    eventId: null,
    focusRequest: null,
    tabHint: null,
    inspectedArmyId: null,
    ...loadPrefs(),
  };
  private listeners = new Set<() => void>();
  private focusToken = 1;

  subscribe = (fn: () => void): (() => void) => { this.listeners.add(fn); return () => { this.listeners.delete(fn); }; };
  getSnapshot = (): UiState => this.state;

  private set(patch: Partial<UiState>, persistPrefs = false): void {
    this.state = { ...this.state, ...patch };
    if (persistPrefs) {
      try {
        window.localStorage.setItem(PREFS_KEY, JSON.stringify({
          leftOpen: this.state.leftOpen, rightOpen: this.state.rightOpen,
          soundMuted: this.state.soundMuted, musicOn: this.state.musicOn, soundVolume: this.state.soundVolume,
        }));
      } catch { /* ignore */ }
    }
    for (const l of this.listeners) l();
  }

  setLeftSection(section: LeftSection): void { this.set({ leftSection: section, leftOpen: true }); }
  openCharacter(id: string | null): void { this.set({ inspectedCharacterId: id }); }
  openCountry(tag: string): void { this.set({ inspectedCountryTag: tag, leftSection: 'diplomacy', leftOpen: true }); }
  openBattle(open: boolean): void { this.set({ battleOpen: open }); }
  openEvent(id: string | null): void { this.set({ eventId: id }); }
  openArmy(armyId: string | null): void { this.set({ inspectedArmyId: armyId }); }
  toggleLeft(): void { this.set({ leftOpen: !this.state.leftOpen }, true); }
  toggleRight(): void { this.set({ rightOpen: !this.state.rightOpen }, true); }
  setLeftOpen(open: boolean): void { this.set({ leftOpen: open }, true); }
  setRightOpen(open: boolean): void { this.set({ rightOpen: open }, true); }
  setSoundMuted(muted: boolean): void { this.set({ soundMuted: muted }, true); }
  setMusicOn(on: boolean): void { this.set({ musicOn: on }, true); }
  setSoundVolume(v: number): void { this.set({ soundVolume: Math.max(0, Math.min(1, v)) }, true); }
  setTabHint(hint: string | null): void { this.set({ tabHint: hint }); }
  focusMap(x: number, y: number, zoom?: number): void {
    this.focusToken += 1;
    this.set({ focusRequest: { x, y, zoom, token: this.focusToken } });
  }
}

export const uiStore = new UiStore();

export function useUi(): UiState {
  return useSyncExternalStore(uiStore.subscribe, uiStore.getSnapshot);
}
