import { useSyncExternalStore } from 'react';
import type { MilSection } from './military/common';

// Small UI-state store shared by the map-first workspace: dock sections, inspected character and
// country, battle inspector, active event modal, map camera focus requests, guide/walkthrough
// overlays, sound settings and the landing screen. View state only — never authoritative game
// state: campaign systems live in the simulation worker and are read from its projection.

export type LeftSection = 'government' | 'diplomacy' | 'economy' | 'construction' | 'force' | 'designers' | 'market' | 'intelligence';

export interface UiState {
  leftSection: LeftSection;
  inspectedCharacterId: string | null;
  inspectedCountryTag: string | null;
  battleOpen: boolean;
  eventId: string | null;
  focusRequest: { x: number; y: number; zoom?: number; immediate?: boolean; token: number } | null;
  leftOpen: boolean;
  rightOpen: boolean;
  soundMuted: boolean;
  musicOn: boolean;
  /** master volume 0..1 */
  soundVolume: number;
  /** remembered non-zero master volume, restored when unmuting */
  prevVolume: number;
  uiVolume: number;
  effectsVolume: number;
  ambienceVolume: number;
  soundPanelOpen: boolean;
  landingOpen: boolean;
  guideOpen: boolean;
  guideChapter: string;
  guideQuery: string;
  walkOpen: boolean;
  tabHint: string | null;
  inspectedArmyId: string | null;
  inspectedFormationId: string | null;
  militaryOpen: boolean;
  militarySection: MilSection;
  nationalOpen: boolean;
  nationalSection: 'economy' | 'politics' | 'regions' | 'strategic';
  uiScale: number;
}

const PREFS_KEY = 'redline.ui.prefs.v1';
const clamp01 = (v: number): number => Math.max(0, Math.min(1, Number.isFinite(v) ? v : 0));

function loadPrefs(): Partial<UiState> {
  try {
    const raw = window.localStorage.getItem(PREFS_KEY);
    if (raw) {
      const p = JSON.parse(raw) as Partial<UiState>;
      const soundVolume = typeof p.soundVolume === 'number' ? clamp01(p.soundVolume) : 0.55;
      return {
        leftOpen: p.leftOpen ?? true,
        rightOpen: p.rightOpen ?? true,
        soundMuted: p.soundMuted ?? false,
        musicOn: p.musicOn ?? false,
        soundVolume,
        prevVolume: typeof p.prevVolume === 'number' && p.prevVolume > 0 ? clamp01(p.prevVolume) : soundVolume > 0 ? soundVolume : 0.55,
        uiVolume: typeof p.uiVolume === 'number' ? clamp01(p.uiVolume) : 0.7,
        effectsVolume: typeof p.effectsVolume === 'number' ? clamp01(p.effectsVolume) : 0.8,
        ambienceVolume: typeof p.ambienceVolume === 'number' ? clamp01(p.ambienceVolume) : 0.6,
        uiScale: typeof p.uiScale === 'number' ? Math.max(80, Math.min(150, p.uiScale)) : 100,
      };
    }
  } catch { /* storage unavailable */ }
  return {};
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
    inspectedFormationId: null,
    leftOpen: true,
    rightOpen: true,
    soundMuted: false,
    musicOn: false,
    soundVolume: 0.55,
    prevVolume: 0.55,
    uiVolume: 0.7,
    effectsVolume: 0.8,
    ambienceVolume: 0.6,
    soundPanelOpen: false,
    landingOpen: true,
    guideOpen: false,
    guideChapter: 'overview',
    guideQuery: '',
    walkOpen: false,
    militaryOpen: false,
    militarySection: 'overview',
    nationalOpen: false,
    nationalSection: 'economy',
    uiScale: 100,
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
          prevVolume: this.state.prevVolume, uiVolume: this.state.uiVolume, effectsVolume: this.state.effectsVolume,
          ambienceVolume: this.state.ambienceVolume, uiScale: this.state.uiScale,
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
  inspectFormation(id: string | null): void { this.set({ inspectedFormationId: id }); }
  toggleLeft(): void { this.set({ leftOpen: !this.state.leftOpen }, true); }
  toggleRight(): void { this.set({ rightOpen: !this.state.rightOpen }, true); }
  setLeftOpen(open: boolean): void { this.set({ leftOpen: open }, true); }
  setRightOpen(open: boolean): void { this.set({ rightOpen: open }, true); }

  // ---- sound settings ---------------------------------------------------------------------
  /** Mute or unmute; unmuting restores the remembered non-zero volume when the slider is at 0. */
  setSoundMuted(muted: boolean): void {
    if (muted) {
      this.set({ soundMuted: true, prevVolume: this.state.soundVolume > 0 ? this.state.soundVolume : this.state.prevVolume }, true);
    } else {
      const restored = this.state.soundVolume > 0 ? this.state.soundVolume : (this.state.prevVolume > 0 ? this.state.prevVolume : 0.55);
      this.set({ soundMuted: false, soundVolume: restored }, true);
    }
  }
  setMusicOn(on: boolean): void { this.set({ musicOn: on }, true); }
  setSoundVolume(v: number): void {
    const nv = clamp01(v);
    this.set({ soundVolume: nv, prevVolume: nv > 0 ? nv : this.state.prevVolume }, true);
  }
  setUiVolume(v: number): void { this.set({ uiVolume: clamp01(v) }, true); }
  setEffectsVolume(v: number): void { this.set({ effectsVolume: clamp01(v) }, true); }
  setAmbienceVolume(v: number): void { this.set({ ambienceVolume: clamp01(v) }, true); }
  toggleSoundPanel(open?: boolean): void { this.set({ soundPanelOpen: open ?? !this.state.soundPanelOpen }); }

  // ---- landing / guide / walkthrough overlays ----------------------------------------------
  dismissLanding(): void { this.set({ landingOpen: false }); }
  openLanding(): void { this.set({ landingOpen: true }); }
  openGuide(chapter?: string): void { this.set({ guideOpen: true, guideChapter: chapter ?? this.state.guideChapter }); }
  closeGuide(): void { this.set({ guideOpen: false }); }
  setGuideChapter(chapter: string): void { this.set({ guideChapter: chapter }); }
  setGuideQuery(query: string): void { this.set({ guideQuery: query }); }
  private returnToLanding = false;
  openWalkthrough(): void { this.returnToLanding = this.state.landingOpen; this.set({ walkOpen: true, guideOpen: false, landingOpen: false }); }
  closeWalkthrough(): void {
    this.set({ walkOpen: false, landingOpen: this.returnToLanding ? true : this.state.landingOpen });
    this.returnToLanding = false;
  }
  setTabHint(hint: string | null): void { this.set({ tabHint: hint }); }
  openMilitary(section?: MilSection): void { this.set({ militaryOpen: true, militarySection: section ?? this.state.militarySection }); }
  closeMilitary(): void { this.set({ militaryOpen: false }); }
  setMilitarySection(section: MilSection): void { this.set({ militarySection: section }); }
  openNational(section?: 'economy' | 'politics' | 'regions' | 'strategic'): void { this.set({ nationalOpen: true, nationalSection: section ?? this.state.nationalSection }); }
  closeNational(): void { this.set({ nationalOpen: false }); }
  setNationalSection(section: 'economy' | 'politics' | 'regions' | 'strategic'): void { this.set({ nationalSection: section }); }
  setUiScale(scale: number): void { this.set({ uiScale: Math.max(80, Math.min(150, Math.round(scale))) }, true); }
  focusMap(x: number, y: number, zoom?: number, immediate = false): void {
    this.focusToken += 1;
    this.set({ focusRequest: { x, y, zoom, immediate, token: this.focusToken } });
  }
}

export const uiStore = new UiStore();

export function useUi(): UiState {
  return useSyncExternalStore(uiStore.subscribe, uiStore.getSnapshot);
}
