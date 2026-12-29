#!/usr/bin/env node
// i18n parity check for the web workspace (Phase 0 scaffolding).
//
// Mirrors `cargo run -p redline-tools -- i18n check` so `npm run test --workspace web` works
// without Cargo: identical key sets, placeholder and ICU plural-category parity, non-empty
// values, and en-XA equal to the deterministic pseudo-locale of en (vowels doubled outside
// `{placeholders}`).

import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const here = dirname(fileURLToPath(import.meta.url));
const locDir = join(here, '..', 'src', 'i18n', 'loc');

function load(name) {
  const path = join(locDir, name);
  let raw;
  try {
    raw = readFileSync(path, 'utf8');
  } catch {
    return { error: `${name}: cannot read ${path}` };
  }
  let obj;
  try {
    obj = JSON.parse(raw);
  } catch (e) {
    return { error: `${name}: invalid JSON: ${e.message}` };
  }
  if (obj === null || typeof obj !== 'object' || Array.isArray(obj)) {
    return { error: `${name}: top level must be an object` };
  }
  for (const [k, v] of Object.entries(obj)) {
    if (typeof v !== 'string') return { error: `${name}: key ${JSON.stringify(k)} is not a string` };
  }
  return { catalog: obj };
}

function matchingBrace(s, open) {
  let depth = 0;
  for (let i = open; i < s.length; i += 1) {
    if (s[i] === '{') depth += 1;
    else if (s[i] === '}') {
      depth -= 1;
      if (depth === 0) return i;
    }
  }
  return -1;
}

function parsePluralCategories(text) {
  const cats = [];
  let i = 0;
  while (i < text.length) {
    while (i < text.length && /\s/.test(text[i])) i += 1;
    if (i >= text.length) break;
    const m = /^[A-Za-z0-9_=]+/.exec(text.slice(i));
    if (!m) throw new Error('expected plural category name');
    const cat = m[0];
    i += cat.length;
    while (i < text.length && /\s/.test(text[i])) i += 1;
    if (text[i] !== '{') throw new Error(`plural category ${cat} has no block`);
    const end = matchingBrace(text, i);
    if (end < 0) throw new Error(`plural category ${cat} block is not closed`);
    cats.push(cat);
    i = end + 1;
  }
  if (cats.length === 0) throw new Error('plural placeholder has no categories');
  return cats.sort();
}

// Returns { placeholderName: sortedCategories[] } for a message.
function shape(message) {
  const out = {};
  let i = 0;
  while (i < message.length) {
    const ch = message[i];
    if (ch === '}') throw new Error('unmatched closing brace');
    if (ch !== '{') {
      i += 1;
      continue;
    }
    const end = matchingBrace(message, i);
    if (end < 0) throw new Error('unclosed placeholder');
    const inner = message.slice(i + 1, end);
    const comma = inner.indexOf(',');
    let name = (comma < 0 ? inner : inner.slice(0, comma)).trim();
    let categories = [];
    if (comma >= 0) {
      const rest = inner.slice(comma + 1).trimStart();
      if (rest.startsWith('plural')) {
        const after = rest.slice('plural'.length).trimStart();
        if (!after.startsWith(',')) throw new Error('plural placeholder without categories');
        categories = parsePluralCategories(after.slice(1));
      } else {
        const kind = rest.split(',')[0].trim();
        name = `${name}:${kind}`;
      }
    }
    if (!name) throw new Error('empty placeholder name');
    if (Object.hasOwn(out, name)) throw new Error(`duplicate placeholder {${name}}`);
    out[name] = categories;
    i = end + 1;
  }
  return out;
}

function sameShape(a, b) {
  const ka = Object.keys(a).sort();
  const kb = Object.keys(b).sort();
  if (ka.length !== kb.length) return false;
  for (let i = 0; i < ka.length; i += 1) {
    if (ka[i] !== kb[i]) return false;
    if (JSON.stringify(a[ka[i]]) !== JSON.stringify(b[kb[i]])) return false;
  }
  return true;
}

function pseudoLocalize(message) {
  let out = '';
  let depth = 0;
  for (const ch of message) {
    if (ch === '{') {
      depth += 1;
      out += ch;
    } else if (ch === '}') {
      depth = Math.max(0, depth - 1);
      out += ch;
    } else if (depth === 0 && /[aeiouAEIOU]/.test(ch)) {
      out += ch + ch;
    } else {
      out += ch;
    }
  }
  return out;
}

const errors = [];
const en = load('en.json');
const es = load('es.json');
const xa = load('en-XA.json');

for (const r of [en, es, xa]) if (r.error) errors.push(r.error);

if (!errors.length) {
  const base = en.catalog;
  if (Object.keys(base).length === 0) errors.push('en.json: catalogue is empty');
  for (const [name, other] of [['es', es.catalog], ['en-XA', xa.catalog]]) {
    for (const [k, v] of Object.entries(base)) {
      if (!Object.hasOwn(other, k)) {
        errors.push(`${name}: missing key ${JSON.stringify(k)}`);
        continue;
      }
      const o = other[k];
      if (o.trim() === '') errors.push(`${name}: key ${JSON.stringify(k)} is empty`);
      if (o !== o.trim()) errors.push(`${name}: key ${JSON.stringify(k)} has leading/trailing whitespace`);
      let bs;
      let os;
      try {
        bs = shape(v);
      } catch (e) {
        errors.push(`en: key ${JSON.stringify(k)}: ${e.message}`);
        continue;
      }
      try {
        os = shape(o);
      } catch (e) {
        errors.push(`${name}: key ${JSON.stringify(k)}: ${e.message}`);
        continue;
      }
      if (name === 'es' && !sameShape(bs, os)) {
        errors.push(`${name}: key ${JSON.stringify(k)} placeholder mismatch`);
      }
    }
    for (const k of Object.keys(other)) {
      if (!Object.hasOwn(base, k)) errors.push(`${name}: extra key ${JSON.stringify(k)}`);
    }
  }
  for (const [k, v] of Object.entries(base)) {
    const expected = pseudoLocalize(v);
    if (xa.catalog[k] !== undefined && xa.catalog[k] !== expected) {
      errors.push(`en-XA: key ${JSON.stringify(k)} is stale (expected ${JSON.stringify(expected)})`);
    }
  }
  // Every trait used by a character must have both a name and a description in en/es.
  const rosterDir = join(here, '..', 'src', 'campaign');
  const traits = new Set();
  for (const file of ['roster.json', 'world-leaders.json']) {
    const data = JSON.parse(readFileSync(join(rosterDir, file), 'utf8'));
    for (const c of data.characters ?? []) for (const tr of c.traits ?? []) traits.add(tr);
  }
  for (const tr of [...traits].sort()) {
    for (const key of [`trait.${tr}`, `trait.${tr}.desc`]) {
      if (!Object.hasOwn(base, key)) errors.push(`roster trait ${JSON.stringify(tr)} missing en key ${JSON.stringify(key)}`);
      if (!Object.hasOwn(es.catalog, key)) errors.push(`roster trait ${JSON.stringify(tr)} missing es key ${JSON.stringify(key)}`);
    }
  }
}

if (errors.length) {
  for (const e of errors) console.error(`i18n: ${e}`);
  process.exit(1);
}
console.log(
  `i18n check ok: en=${Object.keys(en.catalog).length}, es=${Object.keys(es.catalog).length}, en-XA=${Object.keys(xa.catalog).length} keys`,
);
