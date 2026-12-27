// Original procedural audio identity synthesised with the Web Audio API (no external assets):
// restrained UI clicks, radio acknowledgements, paper/document rustle, distinct alert chimes and
// an optional low ambient drone. Separate interface / effects / ambience buses feed a master
// gain; routine cues are rate-limited and a cap on simultaneous voices prevents pile-ups at high
// game speed. Every cue has a visual equivalent in the UI (notices, toasts, event bell, battle
// markers), so muting never removes information.

export type SoundName = 'click' | 'select' | 'order' | 'alert' | 'paper' | 'event' | 'battle';
export type SoundChannel = 'ui' | 'effects' | 'ambience';

const CHANNEL_OF: Record<SoundName, SoundChannel> = {
  click: 'ui', select: 'ui', paper: 'ui',
  order: 'effects', alert: 'effects', event: 'effects', battle: 'effects',
};

export interface SoundConfig {
  muted: boolean;
  /** master 0..1 */
  volume: number;
  /** bus levels 0..1 */
  ui: number;
  effects: number;
  ambience: number;
  music: boolean;
}

const MAX_VOICES = 5;
const MIN_GAP_MS = 28;

class SoundEngine {
  private ctx: AudioContext | null = null;
  private master: GainNode | null = null;
  private buses: Record<SoundChannel, GainNode> | null = null;
  private musicGain: GainNode | null = null;
  private musicNodes: Array<OscillatorNode | AudioBufferSourceNode> = [];
  private cfg: SoundConfig = { muted: false, volume: 0.55, ui: 0.7, effects: 0.8, ambience: 0.6, music: false };
  private armed = false;
  private lastPlay: Partial<Record<SoundName, number>> = {};
  private voices: number[] = [];

  constructor() {
    if (typeof window === 'undefined') return;
    const arm = () => {
      this.armed = true;
      this.ensure();
      window.removeEventListener('pointerdown', arm);
      window.removeEventListener('keydown', arm);
    };
    window.addEventListener('pointerdown', arm, { passive: true });
    window.addEventListener('keydown', arm, { passive: true });
  }

  /** Automated browsers (navigator.webdriver) run silent: no AudioContext, no cues, no drone. */
  private automated(): boolean {
    return typeof navigator !== 'undefined' && (navigator as Navigator & { webdriver?: boolean }).webdriver === true;
  }

  configure(cfg: Partial<SoundConfig>): void {
    const prevMusic = this.cfg.music;
    this.cfg = { ...this.cfg, ...cfg };
    if (this.automated()) return;
    this.applyGains();
    if (this.cfg.music !== prevMusic) {
      if (this.cfg.music) this.startMusic();
      else this.stopMusic();
    }
  }

  private applyGains(): void {
    if (!this.ctx) return;
    const t = this.ctx.currentTime;
    this.master?.gain.setTargetAtTime(this.cfg.muted ? 0 : this.cfg.volume, t, 0.04);
    if (this.buses) {
      this.buses.ui.gain.setTargetAtTime(this.cfg.ui, t, 0.04);
      this.buses.effects.gain.setTargetAtTime(this.cfg.effects, t, 0.04);
      this.buses.ambience.gain.setTargetAtTime(this.cfg.ambience, t, 0.04);
    }
  }

  private ensure(): AudioContext | null {
    if (this.ctx) {
      if (this.ctx.state === 'suspended') void this.ctx.resume().catch(() => undefined);
      return this.ctx;
    }
    try {
      const Ctor = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
      if (!Ctor) return null;
      this.ctx = new Ctor();
      this.master = this.ctx.createGain();
      this.master.gain.value = this.cfg.muted ? 0 : this.cfg.volume;
      this.master.connect(this.ctx.destination);
      this.buses = {
        ui: this.ctx.createGain(), effects: this.ctx.createGain(), ambience: this.ctx.createGain(),
      };
      this.buses.ui.gain.value = this.cfg.ui;
      this.buses.effects.gain.value = this.cfg.effects;
      this.buses.ambience.gain.value = this.cfg.ambience;
      this.buses.ui.connect(this.master);
      this.buses.effects.connect(this.master);
      this.buses.ambience.connect(this.master);
      return this.ctx;
    } catch {
      return null;
    }
  }

  private bus(channel: SoundChannel): GainNode | null {
    return this.buses ? this.buses[channel] : null;
  }

  private canPlay(name: SoundName): boolean {
    if (this.automated() || this.cfg.muted || this.cfg.volume <= 0 || !this.armed) return false;
    const ch = CHANNEL_OF[name];
    if (ch === 'ui' && this.cfg.ui <= 0) return false;
    if (ch === 'effects' && this.cfg.effects <= 0) return false;
    const now = typeof performance !== 'undefined' ? performance.now() : Date.now();
    const last = this.lastPlay[name] ?? -1e9;
    if (now - last < MIN_GAP_MS) return false;
    // Urgent alerts always get through (subject to a small safety gap); routine cues respect the cap.
    this.voices = this.voices.filter((t) => now - t < 900);
    if (this.voices.length >= MAX_VOICES && name !== 'alert' && name !== 'event') return false;
    this.lastPlay[name] = now;
    this.voices.push(now);
    return true;
  }

  private tone(freq: number, dur: number, gainPeak: number, type: OscillatorType = 'sine', slideTo?: number, delay = 0, channel: SoundChannel = 'ui'): void {
    const ctx = this.ensure();
    const out = this.bus(channel);
    if (!ctx || !out) return;
    const t0 = ctx.currentTime + delay;
    const osc = ctx.createOscillator();
    const g = ctx.createGain();
    osc.type = type;
    osc.frequency.setValueAtTime(freq, t0);
    if (slideTo) osc.frequency.exponentialRampToValueAtTime(slideTo, t0 + dur);
    g.gain.setValueAtTime(0.0001, t0);
    g.gain.exponentialRampToValueAtTime(Math.max(0.0002, gainPeak), t0 + 0.008);
    g.gain.exponentialRampToValueAtTime(0.0001, t0 + dur);
    osc.connect(g); g.connect(out);
    osc.start(t0); osc.stop(t0 + dur + 0.02);
  }

  private noise(dur: number, gainPeak: number, hp = 800, lp = 4000, delay = 0, channel: SoundChannel = 'ui'): void {
    const ctx = this.ensure();
    const out = this.bus(channel);
    if (!ctx || !out) return;
    const t0 = ctx.currentTime + delay;
    const len = Math.max(1, Math.floor(ctx.sampleRate * dur));
    const buf = ctx.createBuffer(1, len, ctx.sampleRate);
    const data = buf.getChannelData(0);
    let seed = 1337;
    for (let i = 0; i < len; i += 1) {
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
      data[i] = (seed / 2147483648 - 1) * (1 - i / len);
    }
    const src = ctx.createBufferSource();
    src.buffer = buf;
    const hpF = ctx.createBiquadFilter(); hpF.type = 'highpass'; hpF.frequency.value = hp;
    const lpF = ctx.createBiquadFilter(); lpF.type = 'lowpass'; lpF.frequency.value = lp;
    const g = ctx.createGain();
    g.gain.setValueAtTime(0.0001, t0);
    g.gain.exponentialRampToValueAtTime(Math.max(0.0002, gainPeak), t0 + 0.01);
    g.gain.exponentialRampToValueAtTime(0.0001, t0 + dur);
    src.connect(hpF); hpF.connect(lpF); lpF.connect(g); g.connect(out);
    src.start(t0); src.stop(t0 + dur + 0.02);
  }

  play(name: SoundName): void {
    if (!this.canPlay(name)) return;
    const ch = CHANNEL_OF[name];
    switch (name) {
      case 'click':
        this.tone(980, 0.035, 0.025, 'triangle', 620, 0, ch);
        break;
      case 'select':
        this.tone(620, 0.06, 0.03, 'triangle', 880, 0, ch);
        this.tone(1240, 0.05, 0.015, 'sine', 1240, 0.04, ch);
        break;
      case 'order':
        this.noise(0.09, 0.05, 700, 2600, 0, ch);
        this.tone(760, 0.08, 0.04, 'square', 760, 0.07, ch);
        this.tone(1020, 0.07, 0.035, 'square', 1020, 0.16, ch);
        break;
      case 'alert':
        this.tone(660, 0.16, 0.05, 'triangle', 660, 0, ch);
        this.tone(520, 0.18, 0.05, 'triangle', 520, 0.19, ch);
        this.tone(660, 0.2, 0.045, 'triangle', 660, 0.39, ch);
        break;
      case 'paper':
        this.noise(0.16, 0.035, 1800, 7000, 0, ch);
        break;
      case 'event':
        this.tone(392, 0.22, 0.045, 'sine', undefined, 0, ch);
        this.tone(588, 0.24, 0.035, 'sine', 588, 0.12, ch);
        this.noise(0.1, 0.02, 1500, 5000, 0.02, ch);
        break;
      case 'battle':
        this.noise(0.5, 0.07, 60, 260, 0, ch);
        this.noise(0.22, 0.04, 400, 1800, 0.1, ch);
        break;
      default:
        break;
    }
  }

  private startMusic(): void {
    const ctx = this.ensure();
    const amb = this.bus('ambience');
    if (!ctx || !amb || this.musicNodes.length > 0) return;
    this.musicGain = ctx.createGain();
    this.musicGain.gain.value = 0;
    this.musicGain.gain.setTargetAtTime(0.09, ctx.currentTime, 2.5);
    this.musicGain.connect(amb);
    const freqs = [55, 55.35, 82.41, 110.2, 164.6];
    for (const f of freqs) {
      const osc = ctx.createOscillator();
      osc.type = f > 120 ? 'triangle' : 'sine';
      osc.frequency.value = f;
      const g = ctx.createGain();
      g.gain.value = f > 120 ? 0.06 : 0.14;
      const lfo = ctx.createOscillator();
      lfo.frequency.value = 0.03 + (f % 7) * 0.011;
      const lfoGain = ctx.createGain();
      lfoGain.gain.value = f > 120 ? 0.035 : 0.05;
      lfo.connect(lfoGain); lfoGain.connect(g.gain);
      osc.connect(g); g.connect(this.musicGain);
      osc.start(); lfo.start();
      this.musicNodes.push(osc, lfo);
    }
    const len = ctx.sampleRate * 4;
    const buf = ctx.createBuffer(1, len, ctx.sampleRate);
    const data = buf.getChannelData(0);
    let s = 99;
    for (let i = 0; i < len; i += 1) {
      s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
      data[i] = s / 2147483648 - 1;
    }
    const src = ctx.createBufferSource();
    src.buffer = buf; src.loop = true;
    const lp = ctx.createBiquadFilter(); lp.type = 'lowpass'; lp.frequency.value = 420;
    const wg = ctx.createGain(); wg.gain.value = 0.12;
    src.connect(lp); lp.connect(wg); wg.connect(this.musicGain);
    src.start();
    this.musicNodes.push(src);
  }

  private stopMusic(): void {
    const ctx = this.ctx;
    if (!ctx || !this.musicGain) return;
    try { this.musicGain.gain.setTargetAtTime(0, ctx.currentTime, 0.6); } catch { /* ignore */ }
    const nodes = this.musicNodes;
    this.musicNodes = [];
    const gain = this.musicGain;
    this.musicGain = null;
    window.setTimeout(() => {
      for (const n of nodes) { try { n.stop(); } catch { /* ignore */ } try { n.disconnect(); } catch { /* ignore */ } }
      try { gain.disconnect(); } catch { /* ignore */ }
    }, 1400);
  }
}

export const sound = new SoundEngine();
