import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from 'react';
import en from './loc/en.json';
import es from './loc/es.json';

export type Locale = 'en' | 'es' | 'en-XA';

/** Deterministic pseudo-locale (same rule as redline-tools i18n build): double vowels outside
 * `{placeholders}`. Generated at runtime from the English catalogue so the shell never bundles
 * the 126 KB en-XA.json file; the checked-in file remains for parity tests and Rust tooling. */
function pseudoLocalize(msg: string): string {
  let out = '';
  let depth = 0;
  for (const ch of msg) {
    if (ch === '{') { depth += 1; out += ch; }
    else if (ch === '}') { depth = Math.max(0, depth - 1); out += ch; }
    else if (depth === 0 && 'aeiouAEIOU'.includes(ch)) out += ch + ch;
    else out += ch;
  }
  return out;
}
const enCatalog = en as Record<string, string>;
const enXACatalog: Record<string, string> = {};
for (const [k, v] of Object.entries(enCatalog)) enXACatalog[k] = pseudoLocalize(v);

const CATALOGS: Record<Locale, Record<string, string>> = {
  en: enCatalog,
  es: es as Record<string, string>,
  'en-XA': enXACatalog,
};

const INTL_LOCALE: Record<Locale, string> = {
  en: 'en-US',
  es: 'es-ES',
  'en-XA': 'en-US',
};

const PLURAL_RULES: Record<Locale, Intl.PluralRules> = {
  en: new Intl.PluralRules('en-US'),
  es: new Intl.PluralRules('es-ES'),
  'en-XA': new Intl.PluralRules('en-US'),
};

/** Find the matching closing brace for the opening brace at `open`. */
function matchingBrace(text: string, open: number): number {
  let depth = 0;
  for (let i = open; i < text.length; i += 1) {
    if (text[i] === '{') depth += 1;
    else if (text[i] === '}') {
      depth -= 1;
      if (depth === 0) return i;
    }
  }
  return -1;
}

/** Split on top-level commas (braces may nest). */
function splitTop(inner: string): string[] {
  const out: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < inner.length; i += 1) {
    if (inner[i] === '{') depth += 1;
    else if (inner[i] === '}') depth -= 1;
    else if (inner[i] === ',' && depth === 0) {
      out.push(inner.slice(start, i));
      start = i + 1;
    }
  }
  out.push(inner.slice(start));
  return out;
}

function parsePluralCategories(text: string): Array<{ name: string; block: string }> {
  const out: Array<{ name: string; block: string }> = [];
  let i = 0;
  while (i < text.length) {
    while (i < text.length && /\s/.test(text[i])) i += 1;
    if (i >= text.length) break;
    const m = /^[A-Za-z0-9_=]+/.exec(text.slice(i));
    if (!m) break;
    const name = m[0];
    i += name.length;
    while (i < text.length && /\s/.test(text[i])) i += 1;
    if (text[i] !== '{') break;
    const end = matchingBrace(text, i);
    if (end < 0) break;
    out.push({ name, block: text.slice(i + 1, end) });
    i = end + 1;
  }
  return out;
}

function formatMessage(
  catalog: Record<string, string>,
  locale: Locale,
  key: string,
  vars: Record<string, string | number> | undefined,
  pound: string | null,
): string {
  const raw = catalog[key];
  if (raw === undefined) return key;
  let out = '';
  let i = 0;
  while (i < raw.length) {
    const ch = raw[i];
    if (ch === '}') {
      i += 1;
      continue;
    }
    if (ch !== '{') {
      out += ch === '#' && pound !== null ? pound : ch;
      i += 1;
      continue;
    }
    const end = matchingBrace(raw, i);
    if (end < 0) {
      out += raw.slice(i);
      break;
    }
    const inner = raw.slice(i + 1, end);
    const parts = splitTop(inner);
    const name = parts[0].trim();
    const kind = parts[1]?.trim();
    const value = vars ? vars[name] : undefined;
    if (kind !== undefined && kind.startsWith('plural')) {
      const cats = parsePluralCategories(parts.slice(2).join(',').trim());
      const n = Number(value ?? 0);
      const want = PLURAL_RULES[locale].select(n);
      const chosen = cats.find((c) => c.name === want) ?? cats.find((c) => c.name === 'other');
      const formatted = new Intl.NumberFormat(INTL_LOCALE[locale]).format(n);
      if (chosen) out += formatBlock(chosen.block, vars, formatted);
    } else if (kind !== undefined) {
      const n = Number(value ?? 0);
      if (kind.trim() === 'number') {
        out += new Intl.NumberFormat(INTL_LOCALE[locale]).format(n);
      } else {
        out += String(value ?? '');
      }
    } else {
      if (value === undefined) out += `{${name}}`;
      else if (typeof value === 'number') {
        out += new Intl.NumberFormat(INTL_LOCALE[locale]).format(value);
      } else {
        out += String(value);
      }
    }
    i = end + 1;
  }
  return out;
}

function formatBlock(
  block: string,
  vars: Record<string, string | number> | undefined,
  pound: string,
): string {
  // Plural blocks contain literals, `#`, and simple `{placeholders}`.
  let out = '';
  let i = 0;
  while (i < block.length) {
    const ch = block[i];
    if (ch === '{') {
      const end = matchingBrace(block, i);
      if (end < 0) {
        out += block.slice(i);
        break;
      }
      const name = block.slice(i + 1, end).trim();
      const value = vars ? vars[name] : undefined;
      out += value === undefined ? `{${name}}` : String(value);
      i = end + 1;
    } else if (ch === '#') {
      out += pound;
      i += 1;
    } else {
      out += ch;
      i += 1;
    }
  }
  return out;
}

function readStoredLocale(): Locale {
  try {
    const stored = localStorage.getItem('redline.locale');
    if (stored === 'en' || stored === 'es' || stored === 'en-XA') return stored;
  } catch {
    // storage unavailable: default locale
  }
  return 'en';
}

export interface I18n {
  locale: Locale;
  setLocale: (locale: Locale) => void;
  t: (key: string, vars?: Record<string, string | number>) => string;
  intlLocale: string;
  num: (value: number, fractionDigits?: number) => string;
  pct: (bps: number, fractionDigits?: number) => string;
  money: (cents: number, compact?: boolean) => string;
  date: (tickDays: number) => string;
}

const I18nContext = createContext<I18n | null>(null);

export function I18nProvider({ children }: { children: ReactNode }) {
  const [locale, setLocaleState] = useState<Locale>(readStoredLocale);
  const setLocale = useCallback((next: Locale) => {
    setLocaleState(next);
    try {
      localStorage.setItem('redline.locale', next);
    } catch {
      // best-effort preference
    }
  }, []);

  const value = useMemo<I18n>(() => {
    const catalog = CATALOGS[locale];
    const intlLocale = INTL_LOCALE[locale];
    const numFmt = new Intl.NumberFormat(intlLocale);
    const pctFormat = (bps: number, fractionDigits = 1) =>
      new Intl.NumberFormat(intlLocale, {
        style: 'percent',
        maximumFractionDigits: fractionDigits,
        minimumFractionDigits: 0,
      }).format(bps / 10_000);
    const moneyFormat = (cents: number, compact = false) =>
      new Intl.NumberFormat(intlLocale, {
        style: 'currency',
        currency: 'USD',
        notation: compact ? 'compact' : 'standard',
        maximumFractionDigits: compact ? 2 : 0,
      }).format(cents / 100);
    const dateFmt = new Intl.DateTimeFormat(intlLocale, {
      timeZone: 'UTC',
      year: 'numeric',
      month: 'short',
      day: 'numeric',
    });
    return {
      locale,
      setLocale,
      intlLocale,
      t: (key, vars) => formatMessage(catalog, locale, key, vars, null),
      num: (v, fractionDigits) =>
        fractionDigits === undefined
          ? numFmt.format(v)
          : new Intl.NumberFormat(intlLocale, { maximumFractionDigits: fractionDigits }).format(v),
      pct: pctFormat,
      money: moneyFormat,
      // Tick 0 is 2000-01-01 UTC. Calendar math uses UTC day numbers, never local time.
      date: (tickDays) => dateFmt.format(new Date(Date.UTC(2000, 0, 1) + tickDays * 86_400_000)),
    };
  }, [locale, setLocale]);

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18n {
  const ctx = useContext(I18nContext);
  if (!ctx) throw new Error('useI18n must be used inside I18nProvider');
  return ctx;
}
