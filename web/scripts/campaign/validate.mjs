#!/usr/bin/env node
// Campaign data validator: loads the YAML pack from web/public/campaign (or --root DIR), checks
// schemas, references, dates, quantities and module compatibility, and prints actionable errors
// with file paths. Exits non-zero on any error.
//
// Usage:
//   node web/scripts/campaign/validate.mjs [--root DIR] [--coverage] [--json] [--selftest]

import { readFile, readdir, mkdtemp, writeFile, mkdir, rm } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve, relative, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parse } from 'yaml';

const here = dirname(fileURLToPath(import.meta.url));
const webRoot = resolve(here, '..', '..');
export const DEFAULT_ROOT = join(webRoot, 'public', 'campaign');
const ROSTER_PATH = join(webRoot, 'src', 'campaign', 'roster.json');

const DATE_RE = /^\d{4}-\d{2}-\d{2}$/;
const STATUSES = new Set(['verified', 'estimated', 'disputed', 'projected', 'example']);
const BRANCHES = new Set(['land', 'air', 'naval', 'infantry']);
const DOMAINS = new Set(['economy', 'military', 'diplomacy', 'network', 'counterintel', 'infiltration', 'sabotage', 'propaganda', 'passive']);
const PERCENT_KEYS = new Set(['cost_pct', 'upkeep_pct', 'build_pct']);
const CATEGORY_STATS = {
  'equipment.fighter': ['speed', 'range', 'detection', 'payload', 'maintenance'],
  'equipment.helicopter': ['speed', 'range', 'detection', 'payload', 'maintenance', 'lift'],
  'equipment.mbt': ['firepower', 'protection', 'mobility', 'reliability', 'supply_demand'],
  'equipment.frigate': ['displacement', 'speed', 'endurance', 'survivability', 'firepower', 'detection', 'aviation'],
};

export function isValidDate(s) {
  if (typeof s !== 'string' || !DATE_RE.test(s)) return false;
  const d = new Date(`${s}T00:00:00Z`);
  return !Number.isNaN(d.getTime()) && d.toISOString().slice(0, 10) === s;
}
const isInt = (v) => typeof v === 'number' && Number.isInteger(v);
const isNum = (v) => typeof v === 'number' && Number.isFinite(v);

export async function loadPack(root = DEFAULT_ROOT) {
  const errors = [];
  const rel = (p) => relative(root, p) || p;
  const manifestPath = join(root, 'manifest.yaml');
  let manifest;
  try {
    manifest = parse(await readFile(manifestPath, 'utf8'));
  } catch (err) {
    return { errors: [`manifest.yaml: cannot read or parse manifest: ${err.message}`] };
  }
  if (!manifest || manifest.schema_version !== 1) errors.push('manifest.yaml: schema_version must be 1');
  if (!Array.isArray(manifest?.load_order) || manifest.load_order.length === 0) {
    return { errors: [...errors, 'manifest.yaml: load_order must be a non-empty list of YAML files'] };
  }
  if (!isValidDate(manifest.start_date)) errors.push('manifest.yaml: start_date must be a valid YYYY-MM-DD date');
  if (!isValidDate(manifest.latest_historical_date)) errors.push('manifest.yaml: latest_historical_date must be a valid YYYY-MM-DD date');
  const files = [];
  for (const entry of manifest.load_order) {
    const path = join(root, entry);
    if (!existsSync(path)) {
      errors.push(`${entry}: listed in manifest.load_order but the file does not exist`);
      continue;
    }
    let data;
    try {
      data = parse(await readFile(path, 'utf8'));
    } catch (err) {
      errors.push(`${entry}: YAML parse error: ${err.message.split('\n')[0]}`);
      continue;
    }
    if (!data || typeof data !== 'object') { errors.push(`${entry}: file must contain a YAML mapping`); continue; }
    if (data.schema_version !== 1) errors.push(`${entry}: schema_version must be 1`);
    if (typeof data.kind !== 'string') errors.push(`${entry}: missing kind`);
    files.push({ entry, data });
  }
  // Warn about YAML files on disk that the manifest never loads.
  const loaded = new Set(manifest.load_order);
  for (const dir of ['equipment', 'designers', 'templates', 'markets', 'intelligence', 'paths', 'events', 'decisions', 'countries', 'research', 'strategic', 'overlays']) {
    const full = join(root, dir);
    if (!existsSync(full)) continue;
    for (const f of await readdir(full)) {
      if (!f.endsWith('.yaml') && !f.endsWith('.yml')) continue;
      const e = `${dir}/${f}`;
      if (!loaded.has(e)) errors.push(`${e}: present on disk but missing from manifest.load_order`);
    }
  }
  return { errors, manifest, files, rel };
}

async function validateFiles(files, manifest, rel, opts = {}) {
  const errors = [];

  // ---- Pass 1: collect ids by kind ---------------------------------------------------------
  const ids = new Map(); // id -> { type, file }
  const report = (entry, msg) => errors.push(`${entry}: ${msg}`);
  const claim = (entry, id, type) => {
    if (typeof id !== 'string' || !/^[a-z0-9_]+(\.[a-z0-9_]+)+$/i.test(id)) {
      report(entry, `invalid id "${id}" for ${type} (expected dotted id like ${type}.example_name)`);
      return false;
    }
    const prev = ids.get(id);
    if (prev) {
      report(entry, `duplicate id "${id}" (${type}); already defined as ${prev.type} in ${prev.file}`);
      return false;
    }
    ids.set(id, { type, file: entry });
    return true;
  };
  const lists = {
    categories: [], models: [], techs: [], modules: [], designers: [], platforms: [], unitTypes: [], templates: [],
    offers: [], agencies: [], missions: [], events: [], decisions: [], paths: [], countries: [], formations: [], funding: [], designerFiles: [],
    airDefence: [], missiles: [], satellites: [], strategicCountries: [],
  };
  for (const { entry, data } of files) {
    switch (data.kind) {
      case 'equipment_categories':
        for (const c of data.categories ?? []) { if (claim(entry, c.id, 'equipment_category')) lists.categories.push({ entry, ...c }); }
        break;
      case 'equipment_models':
        for (const m of data.models ?? []) { if (claim(entry, m.id, 'equipment')) lists.models.push({ entry, ...m }); }
        break;
      case 'techs':
        for (const t of data.techs ?? []) { if (claim(entry, t.id, 'tech')) lists.techs.push({ entry, ...t }); }
        break;
      case 'designer_category':
        lists.designerFiles.push({ entry, data });
        for (const m of data.modules ?? []) { if (claim(entry, m.id, 'module')) lists.modules.push({ entry, ...m, _category: data.category, _slots: data.slots, _file: entry }); }
        for (const d of data.designers ?? []) {
          if (claim(entry, d.id, 'designer')) lists.designers.push({ entry, ...d, _category: data.category });
          for (const p of d.platforms ?? []) { if (claim(entry, p.id, 'platform')) lists.platforms.push({ entry, ...p, _designer: d.id, _category: data.category }); }
        }
        break;
      case 'unit_types':
        for (const u of data.unit_types ?? []) { if (claim(entry, u.id, 'unit')) lists.unitTypes.push({ entry, ...u }); }
        break;
      case 'templates':
        for (const t of data.templates ?? []) { if (claim(entry, t.id, 'template')) lists.templates.push({ entry, ...t }); }
        break;
      case 'market':
        for (const o of data.offers ?? []) { if (claim(entry, o.id, 'offer')) lists.offers.push({ entry, ...o }); }
        break;
      case 'intelligence':
        for (const f of data.funding_levels ?? []) lists.funding.push({ entry, ...f });
        for (const m of data.missions ?? []) { if (claim(entry, m.id, 'mission')) lists.missions.push({ entry, ...m }); }
        for (const a of data.agencies ?? []) { if (claim(entry, a.id, 'agency')) lists.agencies.push({ entry, ...a }); }
        break;
      case 'events':
        for (const e of data.events ?? []) { if (claim(entry, e.id, 'event')) lists.events.push({ entry, ...e }); }
        break;
      case 'decisions':
        for (const d of data.decisions ?? []) { if (claim(entry, d.id, 'decision')) lists.decisions.push({ entry, ...d }); }
        break;
      case 'paths':
        for (const pth of data.paths ?? []) { if (claim(entry, pth.id, 'path')) lists.paths.push({ entry, ...pth }); }
        break;
      case 'country':
        if (claim(entry, data.id, 'country')) lists.countries.push({ entry, ...data });
        for (const f of data.formations ?? []) { if (claim(entry, f.id, 'formation')) lists.formations.push({ entry, ...f, _tag: data.tag }); }
        break;
      case 'strategic':
        for (const ad of data.air_defence ?? []) { if (claim(entry, ad.id, 'air_defence')) lists.airDefence.push({ entry, ...ad }); }
        for (const m of data.missiles ?? []) { if (claim(entry, m.id, 'missile')) lists.missiles.push({ entry, ...m }); }
        for (const sat of data.satellites ?? []) { if (claim(entry, sat.id, 'satellite')) lists.satellites.push({ entry, ...sat }); }
        for (const [tag, force] of Object.entries(data.countries ?? {})) lists.strategicCountries.push({ entry, tag, force });
        break;
      default:
        report(entry, `unknown kind "${data.kind}"`);
    }
  }

  const has = (id, type) => { const e = ids.get(id); return !!e && (!type || e.type === type); };
  const requireRef = (entry, owner, field, id, type) => {
    if (typeof id !== 'string' || !has(id, type)) {
      report(entry, `${owner}: ${field} references unknown ${type ?? 'id'} "${id}"`);
      return false;
    }
    return true;
  };
  const rosterPath = opts.rosterPath ?? ROSTER_PATH;
  let characterIds = new Set();
  try {
    const roster = JSON.parse(await readFile(rosterPath, 'utf8'));
    characterIds = new Set((roster.characters ?? []).map((c) => c.id));
  } catch { errors.push(`${rel(rosterPath)}: cannot read character roster for leader references`); }
  const tags = new Set(lists.countries.map((c) => c.tag));

  // ---- Pass 2: per-kind validation ----------------------------------------------------------
  for (const c of lists.categories) {
    if (!BRANCHES.has(c.branch)) report(c.entry, `${c.id}: branch must be one of ${[...BRANCHES].join(', ')}`);
    if (!c.name_key) report(c.entry, `${c.id}: missing name_key`);
  }
  for (const m of lists.models) {
    const owner = m.id;
    if (!requireRef(m.entry, owner, 'category', m.category, 'equipment_category')) continue;
    if (CATEGORY_STATS[m.category] && !isNum(m.cost_cents)) {}
    if (!isValidDate(m.introduced)) report(m.entry, `${owner}: introduced "${m.introduced}" is not a valid YYYY-MM-DD date`);
    if (m.requires_tech !== undefined) requireRef(m.entry, owner, 'requires_tech', m.requires_tech, 'tech');
    if (!isInt(m.cost_cents) || m.cost_cents < 0) report(m.entry, `${owner}: cost_cents must be a non-negative integer`);
    if (!isInt(m.build_days) || m.build_days < 1) report(m.entry, `${owner}: build_days must be a positive integer`);
    if (!isInt(m.upkeep_cents_per_day) || m.upkeep_cents_per_day < 0) report(m.entry, `${owner}: upkeep_cents_per_day must be a non-negative integer`);
    if (!isInt(m.fuel_litres_per_day) || m.fuel_litres_per_day < 0) report(m.entry, `${owner}: fuel_litres_per_day must be a non-negative integer`);
    if (!m.stats || typeof m.stats !== 'object') report(m.entry, `${owner}: missing stats mapping`);
    else for (const [k, v] of Object.entries(m.stats)) if (!isNum(v) || v < 0) report(m.entry, `${owner}: stats.${k} must be a non-negative number`);
    if (!m.source || !STATUSES.has(m.source.status)) report(m.entry, `${owner}: source.status must be one of ${[...STATUSES].join(', ')}`);
  }
  // Techs
  const techMap = new Map(lists.techs.map((t) => [t.id, t]));
  for (const t of lists.techs) {
    if (!isInt(t.days) || t.days < 1 || t.days > 365) report(t.entry, `${t.id}: days must be an integer 1..365`);
    if (t.year !== undefined && (!isInt(t.year) || t.year < 1900 || t.year > 2200)) report(t.entry, `${t.id}: year must be an integer 1900..2200`);
    if (!t.name_key) report(t.entry, `${t.id}: missing name_key`);
    for (const p of t.prerequisites ?? []) requireRef(t.entry, t.id, 'prerequisites', p, 'tech');
  }
  // prerequisite cycles
  const visit = new Map();
  const stack = [];
  const detectCycle = (id) => {
    if (visit.get(id) === 2) return false;
    if (visit.get(id) === 1) { errors.push(`research/techs.yaml: prerequisite cycle: ${[...stack, id].join(' -> ')}`); return true; }
    visit.set(id, 1); stack.push(id);
    for (const p of techMap.get(id)?.prerequisites ?? []) if (techMap.has(p)) detectCycle(p);
    stack.pop(); visit.set(id, 2); return false;
  };
  for (const t of lists.techs) detectCycle(t.id);
  for (const t of lists.techs) {
    for (const u of t.effects?.unlocks ?? []) {
      if (!has(u)) report(t.entry, `${t.id}: effects.unlocks references unknown id "${u}"`);
    }
  }
  // Modules & designers
  for (const df of lists.designerFiles) {
    const { entry, data } = df;
    if (!CATEGORY_STATS[data.category]) report(entry, `designer category "${data.category}" is not one of ${Object.keys(CATEGORY_STATS).join(', ')}`);
    if (!Array.isArray(data.slots) || data.slots.length === 0) report(entry, 'designer category: slots must be a non-empty list');
  }
  for (const m of lists.modules) {
    const owner = m.id;
    if (!m._slots?.includes(m.slot)) report(m.entry, `${owner}: slot "${m.slot}" is not part of ${m._category} slots [${(m._slots ?? []).join(', ')}]`);
    if (!isInt(m.weight) || m.weight < 1 || m.weight > 4) report(m.entry, `${owner}: weight must be an integer 1..4`);
    if (!isValidDate(m.available_from)) report(m.entry, `${owner}: available_from "${m.available_from}" is not a valid date`);
    if (!m.name_key) report(m.entry, `${owner}: missing name_key`);
    if (m.requires_tech) requireRef(m.entry, owner, 'requires_tech', m.requires_tech, 'tech');
    if (!m.effects || typeof m.effects !== 'object' || Object.keys(m.effects).length === 0) report(m.entry, `${owner}: effects must be a non-empty mapping`);
    else {
      const allowed = new Set([...(CATEGORY_STATS[m._category] ?? []), ...PERCENT_KEYS]);
      for (const [k, v] of Object.entries(m.effects)) {
        if (!allowed.has(k)) report(m.entry, `${owner}: effect "${k}" is not valid for ${m._category} (allowed: ${[...allowed].join(', ')})`);
        if (!isNum(v) || !Number.isInteger(v)) report(m.entry, `${owner}: effect ${k} must be an integer`);
      }
    }
  }
  for (const p of lists.platforms) {
    const owner = p.id;
    if (!requireRef(p.entry, owner, 'base_model', p.base_model, 'equipment')) continue;
    const model = lists.models.find((x) => x.id === p.base_model);
    if (model && model.category !== p._category) report(p.entry, `${owner}: base_model ${p.base_model} is ${model.category}, expected ${p._category}`);
    if (!isInt(p.max_weight) || p.max_weight < 1) report(p.entry, `${owner}: max_weight must be a positive integer`);
    if (!p.base_stats || typeof p.base_stats !== 'object') report(p.entry, `${owner}: missing base_stats`);
    else {
      for (const s of CATEGORY_STATS[p._category] ?? []) if (!isNum(p.base_stats[s])) report(p.entry, `${owner}: base_stats.${s} must be a number`);
      for (const s of ['cost_cents', 'build_days', 'upkeep_cents_per_day']) if (!isInt(p.base_stats?.[s]) || p.base_stats[s] < 0) report(p.entry, `${owner}: base_stats.${s} must be a non-negative integer`);
    }
    if (!Array.isArray(p.allowed_modules) || p.allowed_modules.length === 0) report(p.entry, `${owner}: allowed_modules must be a non-empty list`);
    for (const mid of p.allowed_modules ?? []) {
      const mod = lists.modules.find((x) => x.id === mid);
      if (!mod) { report(p.entry, `${owner}: allowed_modules references unknown module "${mid}"`); continue; }
      if (mod._category !== p._category) report(p.entry, `${owner}: incompatible module "${mid}" (${mod._category}) for ${p._category} platform`);
      if (!p.slots?.includes(mod.slot)) report(p.entry, `${owner}: module "${mid}" slot "${mod.slot}" is not on this platform`);
    }
  }
  for (const d of lists.designers) {
    if (!requireRef(d.entry, d.id, 'category', d._category, 'equipment_category')) continue;
    if (!tags.has(d.country)) report(d.entry, `${d.id}: country "${d.country}" is not covered by any countries/*.yaml file`);
    if (d.requires_tech) requireRef(d.entry, d.id, 'requires_tech', d.requires_tech, 'tech');
    if (!isInt(d.capacity) || d.capacity < 1) report(d.entry, `${d.id}: capacity must be a positive integer`);
    if (!Array.isArray(d.platforms) || d.platforms.length === 0) report(d.entry, `${d.id}: platforms must be a non-empty list`);
  }
  // Unit types
  for (const u of lists.unitTypes) {
    if (!BRANCHES.has(u.branch)) report(u.entry, `${u.id}: branch must be one of ${[...BRANCHES].join(', ')}`);
    if (u.requires_tech !== undefined) requireRef(u.entry, u.id, 'requires_tech', u.requires_tech, 'tech');
    for (const k of ['personnel', 'fuel_litres_per_day', 'supply_tons_per_day', 'training_days', 'base_cost_cents']) {
      if (!isInt(u[k]) || u[k] < 0) report(u.entry, `${u.id}: ${k} must be a non-negative integer`);
    }
    if (!Array.isArray(u.equipment) || u.equipment.length === 0) report(u.entry, `${u.id}: equipment must be a non-empty list`);
    for (const e of u.equipment ?? []) {
      requireRef(u.entry, u.id, 'equipment.category', e.category, 'equipment_category');
      if (!isInt(e.count) || e.count <= 0) report(u.entry, `${u.id}: equipment count for ${e.category} must be a positive integer`);
    }
    if (!u.mobility || !isNum(u.mobility.speed_kmh) || u.mobility.speed_kmh <= 0) report(u.entry, `${u.id}: mobility.speed_kmh must be positive`);
    if (!u.combat || !['attack', 'defense', 'breakthrough'].every((k) => isNum(u.combat[k]))) report(u.entry, `${u.id}: combat must define numeric attack, defense and breakthrough`);
    if (!u.source || !STATUSES.has(u.source.status)) report(u.entry, `${u.id}: source.status must be one of ${[...STATUSES].join(', ')}`);
  }
  // Templates
  for (const t of lists.templates) {
    if (!isValidDate(t.available_from)) report(t.entry, `${t.id}: available_from "${t.available_from}" is not a valid date`);
    if (!t.name_key) report(t.entry, `${t.id}: missing name_key`);
    if (!Array.isArray(t.components) || t.components.length === 0) report(t.entry, `${t.id}: components must be a non-empty list`);
    const requiredCats = new Set();
    for (const c of t.components ?? []) {
      const ut = lists.unitTypes.find((u) => u.id === c.type);
      if (!ut) { report(t.entry, `${t.id}: component references unknown unit type "${c.type}"`); continue; }
      if (!isInt(c.count) || c.count <= 0) report(t.entry, `${t.id}: component ${c.type} count must be a positive integer`);
      for (const e of ut.equipment ?? []) requiredCats.add(e.category);
    }
    const pol = t.equipment_policy;
    if (!pol || !pol.category) report(t.entry, `${t.id}: equipment_policy.category is required`);
    else {
      if (!requireRef(t.entry, t.id, 'equipment_policy.category', pol.category, 'equipment_category')) {}
      else if (requiredCats.size > 0 && !requiredCats.has(pol.category)) {
        report(t.entry, `${t.id}: equipment_policy.category "${pol.category}" is not required by any component (required: ${[...requiredCats].join(', ')})`);
      }
    }
    if (!t.source || !STATUSES.has(t.source.status)) report(t.entry, `${t.id}: source.status must be one of ${[...STATUSES].join(', ')}`);
    if (t.components?.some((c) => !isInt(c.count) || c.count <= 0)) { /* already reported */ }
  }
  // Market offers
  for (const o of lists.offers) {
    if (!tags.has(o.seller)) report(o.entry, `${o.id}: seller "${o.seller}" is not a covered country tag`);
    const model = lists.models.find((m) => m.id === o.model);
    if (!model) report(o.entry, `${o.id}: model references unknown equipment "${o.model}"`);
    else if (model.origin !== o.seller) report(o.entry, `${o.id}: seller ${o.seller} does not operate ${o.model} (origin ${model.origin}) — add an explicit source or pick a domestic model`);
    if (!isInt(o.quantity) || o.quantity <= 0) report(o.entry, `${o.id}: quantity must be a positive integer`);
    if (!isInt(o.unit_price_cents) || o.unit_price_cents <= 0) report(o.entry, `${o.id}: unit_price_cents must be a positive integer`);
    if (!isValidDate(o.available_from)) report(o.entry, `${o.id}: available_from is not a valid date`);
    if (!isInt(o.lead_days) || o.lead_days < 1) report(o.entry, `${o.id}: lead_days must be a positive integer`);
    if (!isInt(o.lot_size) || o.lot_size < 1) report(o.entry, `${o.id}: lot_size must be a positive integer`);
    if (o.lot_size > o.quantity) report(o.entry, `${o.id}: lot_size ${o.lot_size} cannot exceed offer quantity ${o.quantity}`);
    if (!isInt(o.lot_interval_days) || o.lot_interval_days < 0) report(o.entry, `${o.id}: lot_interval_days must be a non-negative integer`);
    if (!o.export || !Array.isArray(o.export.embargoed_to)) report(o.entry, `${o.id}: export.embargoed_to must be a list of country tags`);
    else for (const t of o.export.embargoed_to) if (!tags.has(t)) report(o.entry, `${o.id}: export.embargoed_to references unknown country "${t}"`);
  }
  // Intelligence
  for (const f of lists.funding) {
    if (!isInt(f.level) || f.level < 0) report(f.entry, `funding level ${f.level}: must be a non-negative integer`);
    if (!isInt(f.daily_cost_cents) || f.daily_cost_cents < 0) report(f.entry, `funding level ${f.level}: daily_cost_cents must be non-negative`);
    if (!isInt(f.success_bonus_bps) || f.success_bonus_bps < 0) report(f.entry, `funding level ${f.level}: success_bonus_bps must be non-negative`);
  }
  for (const m of lists.missions) {
    if (!DOMAINS.has(m.domain)) report(m.entry, `${m.id}: domain "${m.domain}" must be one of ${[...DOMAINS].join(', ')}`);
    for (const k of ['duration_days', 'cost_cents', 'exposure_bps', 'skill']) if (!isInt(m[k]) || m[k] < 0) report(m.entry, `${m.id}: ${k} must be a non-negative integer`);
    if (!m.name_key) report(m.entry, `${m.id}: missing name_key`);
  }
  for (const a of lists.agencies) {
    if (!tags.has(a.country)) report(a.entry, `${a.id}: country "${a.country}" is not a covered country`);
    if (!a.name_key) report(a.entry, `${a.id}: missing name_key`);
  }
  // Effects (events & decisions share the effect grammar)
  const EFFECT_TYPES = new Set(['budget_cents', 'modifier', 'flag', 'intel_security', 'research_progress', 'treasury_cents']);
  const checkEffects = (entry, owner, effects) => {
    if (!Array.isArray(effects)) { report(entry, `${owner}: effects must be a list`); return; }
    for (const ef of effects) {
      if (!ef || typeof ef !== 'object' || !EFFECT_TYPES.has(ef.type)) { report(entry, `${owner}: unknown effect type "${ef?.type}" (allowed: ${[...EFFECT_TYPES].join(', ')})`); continue; }
      if (ef.type === 'budget_cents' && !isInt(ef.value)) report(entry, `${owner}: budget_cents effect needs integer value`);
      if (ef.type === 'modifier' && (!['readiness_bonus', 'construction_pct', 'research_pct', 'training_bonus'].includes(ef.key) || !isInt(ef.value))) report(entry, `${owner}: modifier effect needs key in readiness_bonus|construction_pct|research_pct|training_bonus and integer value`);
      if (ef.type === 'flag' && typeof ef.value !== 'string') report(entry, `${owner}: flag effect needs a string value`);
      if ((ef.type === 'intel_security' || ef.type === 'research_progress') && !isInt(ef.value)) report(entry, `${owner}: ${ef.type} effect needs integer value`);
    }
  };
  for (const e of lists.events) {
    if (!e.name_key || !e.body_key) report(e.entry, `${e.id}: name_key and body_key are required`);
    const tr = e.trigger ?? {};
    if (!isValidDate(tr.date_from)) report(e.entry, `${e.id}: trigger.date_from is not a valid date`);
    if (!isValidDate(tr.date_to)) report(e.entry, `${e.id}: trigger.date_to is not a valid date`);
    if (isValidDate(tr.date_from) && isValidDate(tr.date_to) && tr.date_to < tr.date_from) report(e.entry, `${e.id}: trigger.date_to is before date_from (impossible date window)`);
    if (!Array.isArray(tr.countries) || tr.countries.length === 0) report(e.entry, `${e.id}: trigger.countries must be a non-empty list`);
    else for (const t of tr.countries) if (!tags.has(t)) report(e.entry, `${e.id}: trigger country "${t}" is not covered`);
    if (tr.flags_required !== undefined && (!Array.isArray(tr.flags_required) || tr.flags_required.some((f) => typeof f !== 'string'))) report(e.entry, `${e.id}: trigger.flags_required must be a list of flag strings`);
    if (tr.flags_absent !== undefined && (!Array.isArray(tr.flags_absent) || tr.flags_absent.some((f) => typeof f !== 'string'))) report(e.entry, `${e.id}: trigger.flags_absent must be a list of flag strings`);
    for (const c of tr.conditions ?? []) {
      if (!['budget_above', 'has_designer', 'has_tech'].includes(c.type)) report(e.entry, `${e.id}: unknown trigger condition "${c.type}"`);
      if (c.type === 'has_designer') requireRef(e.entry, e.id, 'trigger.condition.designer', c.designer, 'designer');
      if (c.type === 'has_tech') requireRef(e.entry, e.id, 'trigger.condition.tech', c.tech, 'tech');
      if (c.type === 'budget_above' && !isInt(c.value_cents)) report(e.entry, `${e.id}: budget_above needs integer value_cents`);
    }
    if (!Array.isArray(e.choices) || e.choices.length === 0) report(e.entry, `${e.id}: choices must be a non-empty list`);
    const cids = new Set();
    for (const ch of e.choices ?? []) {
      if (cids.has(ch.id)) report(e.entry, `${e.id}: duplicate choice id "${ch.id}"`);
      cids.add(ch.id);
      if (!ch.label_key) report(e.entry, `${e.id}: choice ${ch.id} missing label_key`);
      checkEffects(e.entry, `${e.id}[${ch.id}]`, ch.effects);
    }
  }
  for (const d of lists.decisions) {
    if (!d.name_key || !d.description_key) report(d.entry, `${d.id}: name_key and description_key are required`);
    if (d.countries !== undefined) {
      if (!Array.isArray(d.countries) || d.countries.length === 0) report(d.entry, `${d.id}: countries must be a non-empty list when present`);
      else for (const t of d.countries) if (!tags.has(t)) report(d.entry, `${d.id}: country "${t}" is not covered`);
    }
    if (!isValidDate(d.available_from)) report(d.entry, `${d.id}: available_from is not a valid date`);
    if (!isInt(d.cost_cents) || d.cost_cents < 0) report(d.entry, `${d.id}: cost_cents must be a non-negative integer`);
    if (!isInt(d.cooldown_days) || d.cooldown_days < 0) report(d.entry, `${d.id}: cooldown_days must be a non-negative integer`);
    checkEffects(d.entry, d.id, d.effects);
  }
  // National paths: sequential/branching steps, prerequisites, reachability and acyclicity
  for (const pth of lists.paths) {
    if (!tags.has(pth.country)) report(pth.entry, `${pth.id}: country "${pth.country}" is not covered`);
    if (!pth.name_key) report(pth.entry, `${pth.id}: missing name_key`);
    if (pth.ai_weight !== undefined && (!isInt(pth.ai_weight) || pth.ai_weight < 0)) report(pth.entry, `${pth.id}: ai_weight must be a non-negative integer`);
    if (!pth.source || !STATUSES.has(pth.source.status)) report(pth.entry, `${pth.id}: source.status must be one of ${[...STATUSES].join(', ')}`);
    if (!Array.isArray(pth.steps) || pth.steps.length === 0) { report(pth.entry, `${pth.id}: steps must be a non-empty list`); continue; }
    const stepIds = new Set();
    for (const st of pth.steps) {
      if (!st || typeof st.id !== 'string') { report(pth.entry, `${pth.id}: every step needs an id`); continue; }
      if (stepIds.has(st.id)) report(pth.entry, `${pth.id}: duplicate step id "${st.id}"`);
      stepIds.add(st.id);
      if (!st.name_key) report(pth.entry, `${pth.id}[${st.id}]: missing name_key`);
      if (!isInt(st.duration_days) || st.duration_days < 1 || st.duration_days > 365) report(pth.entry, `${pth.id}[${st.id}]: duration_days must be an integer 1..365`);
      if (!isInt(st.cost_cents) || st.cost_cents < 0) report(pth.entry, `${pth.id}[${st.id}]: cost_cents must be a non-negative integer`);
      if (st.weight !== undefined && (!isInt(st.weight) || st.weight < 0)) report(pth.entry, `${pth.id}[${st.id}]: weight must be a non-negative integer`);
      const pr = st.prerequisites ?? {};
      for (const t of pr.techs ?? []) requireRef(pth.entry, `${pth.id}[${st.id}]`, 'prerequisites.techs', t, 'tech');
      for (const f of [...(pr.flags ?? []), ...(pr.flags_absent ?? [])]) if (typeof f !== 'string' || !f) report(pth.entry, `${pth.id}[${st.id}]: prerequisite flags must be non-empty strings`);
      if (pr.budget_cents !== undefined && (!isInt(pr.budget_cents) || pr.budget_cents < 0)) report(pth.entry, `${pth.id}[${st.id}]: prerequisites.budget_cents must be a non-negative integer`);
      if (pr.available_from !== undefined && !isValidDate(pr.available_from)) report(pth.entry, `${pth.id}[${st.id}]: prerequisites.available_from is not a valid date`);
      if (pr.date_to !== undefined && !isValidDate(pr.date_to)) report(pth.entry, `${pth.id}[${st.id}]: prerequisites.date_to is not a valid date`);
      if (isValidDate(pr.available_from) && isValidDate(pr.date_to) && pr.date_to < pr.available_from) report(pth.entry, `${pth.id}[${st.id}]: prerequisites.date_to is before available_from`);
      checkEffects(pth.entry, `${pth.id}[${st.id}]`, st.effects ?? []);
    }
    for (const st of pth.steps) {
      for (const n of st.next ?? []) if (!stepIds.has(n)) report(pth.entry, `${pth.id}[${st.id}]: next references unknown step "${n}"`);
    }
    const byId = new Map(pth.steps.map((st) => [st.id, st]));
    const reached = new Set();
    const stack = [pth.steps[0].id];
    while (stack.length) {
      const id = stack.pop();
      if (reached.has(id)) continue;
      reached.add(id);
      for (const n of byId.get(id)?.next ?? []) if (stepIds.has(n)) stack.push(n);
    }
    if (reached.size !== pth.steps.length) report(pth.entry, `${pth.id}: unreachable path steps`);
    const visiting = new Set();
    const done = new Set();
    const hasCycle = (id) => {
      if (done.has(id)) return false;
      if (visiting.has(id)) return true;
      visiting.add(id);
      for (const n of byId.get(id)?.next ?? []) if (stepIds.has(n) && hasCycle(n)) return true;
      visiting.delete(id); done.add(id); return false;
    };
    if ([...stepIds].some((id) => hasCycle(id))) report(pth.entry, `${pth.id}: path steps contain a cycle`);
  }
  // Countries & formations
  const seenTags = new Set();
  for (const c of lists.countries) {
    if (!/^[A-Z]{3}$/.test(c.tag ?? '')) report(c.entry, `${c.id}: tag must be three uppercase letters`);
    if (seenTags.has(c.tag)) report(c.entry, `${c.id}: duplicate country tag ${c.tag}`);
    seenTags.add(c.tag);
    if (!c.name_key) report(c.entry, `${c.id}: missing name_key`);
    if (c.start_date && !isValidDate(c.start_date)) report(c.entry, `${c.id}: start_date is not a valid date`);
    if (!isInt(c.research_slots) || c.research_slots < 1 || c.research_slots > 3) report(c.entry, `${c.id}: research_slots must be an integer 1..3`);
    for (const k of ['population', 'gdp_musd', 'budget_cents', 'budget_income_cents_per_day']) {
      if (!isInt(c.start?.[k]) || c.start[k] < 0) report(c.entry, `${c.id}: start.${k} must be a non-negative integer`);
    }
    if (c.government?.leader && !characterIds.has(c.government.leader)) report(c.entry, `${c.id}: government.leader "${c.government.leader}" is not in the character roster`);
    if (c.government?.term_end && !isValidDate(c.government.term_end)) report(c.entry, `${c.id}: government.term_end is not a valid date`);
    if (c.regions !== undefined) {
      if (!Array.isArray(c.regions) || c.regions.length !== 5) report(c.entry, `${c.id}: regions must list five major regions`);
      else {
        const allowedTypes = new Set(['region.type.state','region.type.province','region.type.oblast','region.type.land','region.type.prefecture','region.type.region','region.type.voivodeship']);
        const seenRegions = new Set();
        c.regions.forEach((rg, i) => {
          if (typeof rg.name_key !== 'string' || !rg.name_key) report(c.entry, `${c.id}: regions[${i}].name_key is required`);
          else if (seenRegions.has(rg.name_key)) report(c.entry, `${c.id}: duplicate region ${rg.name_key}`);
          else seenRegions.add(rg.name_key);
          if (!allowedTypes.has(rg.type_key)) report(c.entry, `${c.id}: regions[${i}].type_key is invalid`);
          for (const k of ['population', 'gdp_share_bps', 'ports', 'airports', 'rail_km', 'supply_hubs', 'army_bases', 'air_bases', 'naval_bases']) {
            if (!isInt(rg[k]) || rg[k] < 0) report(c.entry, `${c.id}: regions[${i}].${k} must be a non-negative integer`);
          }
          if (isInt(rg.gdp_share_bps) && rg.gdp_share_bps > 10000) report(c.entry, `${c.id}: regions[${i}].gdp_share_bps must be 0..10000`);
          for (const listKey of ['industry', 'energy', 'resources', 'agriculture']) {
            if (!Array.isArray(rg[listKey]) || rg[listKey].some((t) => typeof t !== 'string' || !t)) report(c.entry, `${c.id}: regions[${i}].${listKey} must be a list of tag strings`);
          }
        });
      }
    }
    if (c.parties !== undefined) {
      if (!Array.isArray(c.parties) || c.parties.length !== 4) report(c.entry, `${c.id}: parties must list four historical parties`);
      else {
        const seenParties = new Set();
        const allowedRoles = new Set(['ruling', 'coalition', 'opposition', 'aligned']);
        c.parties.forEach((party, i) => {
          if (typeof party.name_key !== 'string' || !party.name_key) report(c.entry, `${c.id}: parties[${i}].name_key is required`);
          else if (seenParties.has(party.name_key)) report(c.entry, `${c.id}: duplicate party ${party.name_key}`);
          else seenParties.add(party.name_key);
          if (!allowedRoles.has(party.role)) report(c.entry, `${c.id}: parties[${i}].role must be ruling|coalition|opposition|aligned`);
        });
        if (c.parties[0] && c.government?.party_key && c.parties[0].name_key !== c.government.party_key) {
          report(c.entry, `${c.id}: parties[0] (${c.parties[0].name_key}) must match government.party_key (${c.government.party_key})`);
        }
        const ruling = c.parties.filter((p) => p.role === 'ruling').length;
        if (ruling !== 1) report(c.entry, `${c.id}: exactly one party must have role=ruling (got ${ruling})`);
      }
    }
    if (c.indicators !== undefined) {
      const allowed = new Set(['gdp_per_capita_usd','inflation_annual_bps','unemployment_bps','military_spend_bps_gdp','armed_forces_personnel','trade_openness_bps_gdp','electricity_access_bps','energy_use_kg_oe_pc','urban_population_bps','internet_users_bps','life_expectancy_centi_years','electricity_use_kwh_pc']);
      if (typeof c.indicators !== 'object' || Array.isArray(c.indicators)) report(c.entry, `${c.id}: indicators must be a mapping of integer values`);
      else for (const [k, v] of Object.entries(c.indicators)) {
        if (!allowed.has(k)) report(c.entry, `${c.id}: unknown indicator "${k}"`);
        if (!isInt(v) || (v < 0 && k !== 'inflation_annual_bps')) report(c.entry, `${c.id}: indicator ${k} must be a non-negative integer (inflation may be negative)`);
      }
    }
    for (const t of c.military?.techs ?? []) requireRef(c.entry, c.id, 'military.techs', t, 'tech');
    for (const d of c.designers ?? []) {
      if (!requireRef(c.entry, c.id, 'designers', d, 'designer')) continue;
      const des = lists.designers.find((x) => x.id === d);
      if (des && des.country !== c.tag) report(c.entry, `${c.id}: designer ${d} belongs to ${des.country}, not ${c.tag}`);
    }
    if (c.agency) {
      if (!requireRef(c.entry, c.id, 'agency', c.agency, 'agency')) {}
      else { const ag = lists.agencies.find((a) => a.id === c.agency); if (ag && ag.country !== c.tag) report(c.entry, `${c.id}: agency ${c.agency} belongs to ${ag.country}`); }
    }
    for (const [mid, qty] of Object.entries(c.inventory?.stockpile ?? {})) {
      if (!requireRef(c.entry, c.id, 'inventory.stockpile', mid, 'equipment')) continue;
      if (!isInt(qty) || qty < 0) report(c.entry, `${c.id}: inventory.stockpile.${mid} must be a non-negative integer (got ${qty})`);
    }
    for (const f of c.formations ?? []) {
      if (!requireRef(c.entry, c.id, `formation ${f.id}.template`, f.template, 'template')) continue;
      const tpl = lists.templates.find((t) => t.id === f.template);
      for (const [cat, models] of Object.entries(f.equipment ?? {})) {
        if (!requireRef(c.entry, f.id, 'equipment category', cat, 'equipment_category')) continue;
        if (!models || typeof models !== 'object') { report(c.entry, `${f.id}: equipment.${cat} must map model ids to quantities`); continue; }
        for (const [mid, qty] of Object.entries(models)) {
          const model = lists.models.find((m) => m.id === mid);
          if (!model) { report(c.entry, `${f.id}: equipment references unknown model "${mid}"`); continue; }
          if (model.category !== cat) report(c.entry, `${f.id}: model ${mid} is ${model.category} but placed under ${cat}`);
          if (!isInt(qty) || qty < 0) report(c.entry, `${f.id}: negative or non-integer quantity for ${mid}: ${qty}`);
          if (tpl) {
            const uts = (tpl.components ?? []).map((comp) => lists.unitTypes.find((u) => u.id === comp.type)).filter(Boolean);
            const used = new Set(uts.flatMap((u) => (u.equipment ?? []).map((e) => e.category)));
            if (!used.has(cat)) report(c.entry, `${f.id}: assigned model ${mid} (${cat}) is not required by template ${f.template}`);
          }
        }
      }
      for (const k of ['training', 'supply', 'fuel']) if (f[k] !== undefined && (!isNum(f[k]) || f[k] < 0 || f[k] > 100)) report(c.entry, `${f.id}: ${k} must be 0..100`);
    }
    // seller stock must cover offer quantities? checked below once countries loaded
  }
  // Strategic layer (issue #19): SAM battery definitions link existing equipment.sam models;
  // missile/satellite definitions and per-country starting inventories validate by reference.
  for (const ad of lists.airDefence) {
    if (!ad.name_key) report(ad.entry, `${ad.id}: missing name_key`);
    if (requireRef(ad.entry, ad.id, 'model', ad.model, 'equipment')) {
      const model = lists.models.find((m) => m.id === ad.model);
      if (model && model.category !== 'equipment.sam') report(ad.entry, `${ad.id}: model ${ad.model} must be an equipment.sam battery (got ${model.category})`);
    }
    if (!isInt(ad.range_km) || ad.range_km <= 0) report(ad.entry, `${ad.id}: range_km must be a positive integer`);
    if (!isInt(ad.interception_bps) || ad.interception_bps < 0 || ad.interception_bps > 10000) report(ad.entry, `${ad.id}: interception_bps must be 0..10000`);
    if (!isInt(ad.cost_cents) || ad.cost_cents < 0) report(ad.entry, `${ad.id}: cost_cents must be a non-negative integer`);
    if (!isInt(ad.build_days) || ad.build_days < 1 || ad.build_days > 365) report(ad.entry, `${ad.id}: build_days must be 1..365`);
    if (!ad.source || !STATUSES.has(ad.source.status)) report(ad.entry, `${ad.id}: source.status must be one of ${[...STATUSES].join(', ')}`);
  }
  for (const m of lists.missiles) {
    if (!m.name_key) report(m.entry, `${m.id}: name_key is required`);
    if (!isInt(m.range_km) || m.range_km <= 0) report(m.entry, `${m.id}: range_km must be a positive integer`);
    if (!isInt(m.damage_bps) || m.damage_bps < 0 || m.damage_bps > 10000) report(m.entry, `${m.id}: damage_bps must be 0..10000`);
    if (!isInt(m.evasion_bps) || m.evasion_bps < 0 || m.evasion_bps > 10000) report(m.entry, `${m.id}: evasion_bps must be 0..10000`);
    if (!isInt(m.cost_cents) || m.cost_cents < 0) report(m.entry, `${m.id}: cost_cents must be a non-negative integer`);
    if (!isInt(m.build_days) || m.build_days < 1 || m.build_days > 365) report(m.entry, `${m.id}: build_days must be 1..365`);
    if (!isInt(m.launch_window_days) || m.launch_window_days < 1 || m.launch_window_days > 365) report(m.entry, `${m.id}: launch_window_days must be 1..365`);
    if (!m.source || !STATUSES.has(m.source.status)) report(m.entry, `${m.id}: source.status must be one of ${[...STATUSES].join(', ')}`);
  }
  for (const sat of lists.satellites) {
    if (!sat.name_key) report(sat.entry, `${sat.id}: name_key is required`);
    if (!isInt(sat.launch_cost_cents) || sat.launch_cost_cents < 0) report(sat.entry, `${sat.id}: launch_cost_cents must be a non-negative integer`);
    if (!isInt(sat.launch_days) || sat.launch_days < 1 || sat.launch_days > 365) report(sat.entry, `${sat.id}: launch_days must be 1..365`);
    for (const k of ['recon_bonus_bps', 'network_bonus_bps', 'visibility_bonus_bps']) {
      if (!isInt(sat[k]) || sat[k] < 0 || sat[k] > 10000) report(sat.entry, `${sat.id}: ${k} must be 0..10000`);
    }
    if (!isInt(sat.max_active) || sat.max_active < 1 || sat.max_active > 10) report(sat.entry, `${sat.id}: max_active must be 1..10`);
    if (!sat.source || !STATUSES.has(sat.source.status)) report(sat.entry, `${sat.id}: source.status must be one of ${[...STATUSES].join(', ')}`);
  }
  for (const { entry, tag, force } of lists.strategicCountries) {
    if (!tags.has(tag)) report(entry, `strategic country "${tag}" is not covered by any countries/*.yaml file`);
    for (const [field, type, list] of [
      ['air_defence', 'air_defence', lists.airDefence],
      ['missiles', 'missile', lists.missiles],
      ['satellites', 'satellite', lists.satellites],
    ]) {
      const map = force[field] ?? {};
      if (typeof map !== 'object' || Array.isArray(map)) { report(entry, `strategic ${tag}: ${field} must map ids to quantities`); continue; }
      for (const [id, qty] of Object.entries(map)) {
        if (!list.some((x) => x.id === id)) report(entry, `strategic ${tag}: ${field} references unknown ${type} "${id}"`);
        if (!isInt(qty) || qty < 0) report(entry, `strategic ${tag}: ${field}.${id} must be a non-negative integer`);
      }
    }
  }
  for (const o of lists.offers) {
    const seller = lists.countries.find((c) => c.tag === o.seller);
    if (seller) {
      const onHand = seller.inventory?.stockpile?.[o.model];
      if (!isInt(onHand) || onHand < o.quantity) {
        report(o.entry, `${o.id}: seller ${o.seller} holds ${onHand ?? 0} × ${o.model} in inventory.stockpile, but the offer promises ${o.quantity}`);
      }
    }
  }

  const coverage = opts.coverage ? buildCoverage({ lists, manifest, categories: lists.categories }) : null;
  const counts = Object.fromEntries(['categories', 'models', 'techs', 'modules', 'designers', 'platforms', 'unitTypes', 'templates', 'offers', 'agencies', 'missions', 'events', 'decisions', 'paths', 'countries', 'formations', 'airDefence', 'missiles', 'satellites'].map((k) => [k, lists[k].length]));
  return { errors, coverage, counts, lists, manifest };
}

const COVERAGE_CATEGORIES = ['borders', 'government', 'population', 'gdp', 'indicators', 'regions', 'budget', 'inventory', 'formations', 'equipment_stats', 'designers', 'research', 'intelligence'];

function cloneJson(value) {
  return JSON.parse(JSON.stringify(value));
}

function deepMerge(base, patch) {
  if (patch && typeof patch === 'object' && !Array.isArray(patch) && base && typeof base === 'object' && !Array.isArray(base)) {
    for (const [k, v] of Object.entries(patch)) {
      if (v && typeof v === 'object' && !Array.isArray(v) && base[k] && typeof base[k] === 'object' && !Array.isArray(base[k])) deepMerge(base[k], v);
      else base[k] = cloneJson(v);
    }
  }
  return base;
}

/** Apply one dated overlay to a copy of the base files (same rules as Rust `apply_overlay`). */
export function applyOverlay(baseFiles, overlay, entry) {
  const errors = [];
  const files = baseFiles.map(({ entry: e, data }) => ({ entry: e, data: cloneJson(data) }));
  const countryFiles = files.filter((f) => f.data.kind === 'country');
  const byTag = new Map(countryFiles.map((f) => [f.data.tag, f]));
  const sources = Array.isArray(overlay.sources) ? overlay.sources : [];
  for (const [tag, patch] of Object.entries(overlay.countries ?? {})) {
    const file = byTag.get(tag);
    if (!file) {
      errors.push(`${entry}: country "${tag}" is not defined in countries/*.yaml`);
      continue;
    }
    if (!patch || typeof patch !== 'object' || Array.isArray(patch)) {
      errors.push(`${entry}: country patch ${tag} must be a mapping`);
      continue;
    }
    if (patch.id && patch.id !== file.data.id) errors.push(`${entry}: country patch ${tag} cannot change id ${file.data.id} to ${patch.id}`);
    if (patch.tag && patch.tag !== tag) errors.push(`${entry}: country patch ${tag} cannot change tag to ${patch.tag}`);
    const { formations, id: _id, tag: _tag, start_date: _sd, ...rest } = patch;
    deepMerge(file.data, rest);
    if (formations !== undefined) {
      if (!Array.isArray(formations)) errors.push(`${entry}: ${tag}.formations must be a list of formation patches`);
      else {
        if (!Array.isArray(file.data.formations)) file.data.formations = [];
        for (const fp of formations) {
          if (!fp || typeof fp !== 'object' || typeof fp.id !== 'string') {
            errors.push(`${entry}: ${tag}.formations entries need an id`);
            continue;
          }
          const idx = file.data.formations.findIndex((x) => x.id === fp.id);
          if (idx >= 0) deepMerge(file.data.formations[idx], fp);
          else file.data.formations.push(cloneJson(fp));
        }
      }
    }
    file.data.sources = [...(file.data.sources ?? []), ...sources];
  }
  for (const file of countryFiles) file.data.start_date = overlay.effective_from;
  const mergeEntries = (kind, field, entries) => {
    if (!Array.isArray(entries) || entries.length === 0) return;
    const file = files.find((f) => f.data.kind === kind);
    if (!file) {
      errors.push(`${entry}: overlay ${kind} entries need a base ${kind} file`);
      return;
    }
    if (!Array.isArray(file.data[field])) file.data[field] = [];
    for (const item of entries) {
      if (!item || typeof item !== 'object' || typeof item.id !== 'string') {
        errors.push(`${entry}: every overlay ${kind} entry needs an id`);
        continue;
      }
      const idx = file.data[field].findIndex((x) => x.id === item.id);
      if (idx >= 0) file.data[field][idx] = cloneJson(item);
      else file.data[field].push(cloneJson(item));
    }
  };
  mergeEntries('market', 'offers', overlay.offers);
  mergeEntries('events', 'events', overlay.events);
  mergeEntries('decisions', 'decisions', overlay.decisions);
  mergeEntries('techs', 'techs', overlay.techs);
  return { files, errors };
}

function overlayPatchedCategories(overlay) {
  const patched = new Set();
  for (const patch of Object.values(overlay.countries ?? {})) {
    if (!patch || typeof patch !== 'object') continue;
    if (patch.start) {
      if ('population' in patch.start) patched.add('population');
      if ('gdp_musd' in patch.start) patched.add('gdp');
      if ('budget_cents' in patch.start || 'budget_income_cents_per_day' in patch.start) patched.add('budget');
    }
    if (patch.government || patch.parties) patched.add('government');
    if (patch.indicators) patched.add('indicators');
    if (patch.regions) patched.add('regions');
    if (patch.designers) patched.add('designers');
    if (patch.military || patch.research) patched.add('research');
    if (patch.inventory) patched.add('inventory');
    if (patch.formations) patched.add('formations');
    if (patch.agency) patched.add('intelligence');
    if (patch.borders) patched.add('borders');
  }
  return [...patched];
}

export async function validateCampaignDir(root = DEFAULT_ROOT, opts = {}) {
  const loaded = await loadPack(root);
  const errors = [...(loaded.errors ?? [])];
  if (!loaded.files) return { errors, coverage: null, counts: {}, starts: [] };
  const { manifest, files, rel } = loaded;
  const overlayFiles = files.filter((f) => f.data.kind === 'overlay');
  const baseFiles = files.filter((f) => f.data.kind !== 'overlay');
  const seenDates = new Map();
  for (const { entry, data } of overlayFiles) {
    if (!isValidDate(data.effective_from)) errors.push(`${entry}: effective_from must be a valid YYYY-MM-DD date`);
    else if (isValidDate(manifest.start_date) && data.effective_from < manifest.start_date) {
      errors.push(`${entry}: effective_from ${data.effective_from} is before base start_date ${manifest.start_date}`);
    }
    if (!isValidDate(data.latest_historical_date)) errors.push(`${entry}: latest_historical_date must be a valid YYYY-MM-DD date`);
    else if (isValidDate(data.effective_from) && data.latest_historical_date < data.effective_from) {
      errors.push(`${entry}: latest_historical_date ${data.latest_historical_date} is before effective_from ${data.effective_from}`);
    }
    if (typeof data.effective_from === 'string') {
      if (seenDates.has(data.effective_from)) errors.push(`${entry}: duplicate overlay effective_from ${data.effective_from} (also ${seenDates.get(data.effective_from)})`);
      else seenDates.set(data.effective_from, entry);
    }
    if (data.countries !== undefined && (!data.countries || typeof data.countries !== 'object' || Array.isArray(data.countries))) {
      errors.push(`${entry}: countries must be a mapping of country tags to patches`);
    }
    if (data.sources !== undefined && (!Array.isArray(data.sources) || data.sources.some((s) => !s || typeof s.ref !== 'string' || !STATUSES.has(s.status)))) {
      errors.push(`${entry}: sources must be a list of {ref, status}`);
    }
    for (const field of ['offers', 'events', 'decisions', 'techs']) {
      if (data[field] !== undefined && !Array.isArray(data[field])) errors.push(`${entry}: ${field} must be a list`);
    }
  }
  const base = await validateFiles(baseFiles, manifest, rel, { ...opts, startDate: manifest.start_date });
  errors.push(...base.errors);
  const prevLatest = new Map(COVERAGE_CATEGORIES.map((c) => [c, manifest.latest_historical_date]));
  const starts = [{
    date: manifest.start_date,
    latest_historical_date: manifest.latest_historical_date,
    counts: base.counts,
    coverage: base.coverage,
    lists: base.lists,
    errors: base.errors.length,
    patched_categories: [...COVERAGE_CATEGORIES],
    category_dates: Object.fromEntries(COVERAGE_CATEGORIES.map((c) => [c, manifest.latest_historical_date])),
  }];
  const sortedOverlays = [...overlayFiles].sort((a, b) => String(a.data.effective_from).localeCompare(String(b.data.effective_from)));
  for (const { entry, data } of sortedOverlays) {
    const merged = applyOverlay(baseFiles, data, entry);
    errors.push(...merged.errors);
    const res = await validateFiles(merged.files, manifest, rel, { ...opts, startDate: data.effective_from });
    errors.push(...res.errors.map((e) => (e.startsWith(entry) ? e : `${entry}: ${e}`)));
    const patched = overlayPatchedCategories(data);
    if (isValidDate(data.latest_historical_date)) for (const c of patched) prevLatest.set(c, data.latest_historical_date);
    starts.push({
      date: data.effective_from,
      latest_historical_date: data.latest_historical_date,
      counts: res.counts,
      coverage: res.coverage,
      lists: res.lists,
      errors: merged.errors.length + res.errors.length,
      patched_categories: patched,
      category_dates: Object.fromEntries(COVERAGE_CATEGORIES.map((c) => [c, prevLatest.get(c) ?? manifest.latest_historical_date])),
    });
  }
  const overlays = overlayFiles
    .map(({ entry, data }) => ({ entry, effective_from: data.effective_from, latest_historical_date: data.latest_historical_date, sources: data.sources ?? [] }))
    .sort((a, b) => String(a.effective_from).localeCompare(String(b.effective_from)));
  return { errors, coverage: base.coverage, counts: base.counts, lists: base.lists, manifest, starts, overlays };
}

export function buildCoverage({ lists }) {
  // Coverage matrix: latest support per country & category, statuses counted from explicit data_status
  // and per-definition source.status values. Missing items are reported where a category has no
  // covered model for that country.
  const cats = COVERAGE_CATEGORIES;
  const rows = lists.countries.map((c) => {
    const ds = c.data_status ?? {};
    const models = lists.models.filter((m) => m.origin === c.tag).length;
    return {
      tag: c.tag,
      data: {
        borders: ds.borders ?? 'missing',
        government: ds.government ?? 'missing',
        population: ds.population ?? 'missing',
        gdp: ds.gdp_musd ?? 'missing',
        indicators: ds.indicators ?? 'missing',
        regions: ds.regions ?? 'missing',
        budget: ds.budget ?? 'missing',
        inventory: ds.inventory ?? 'missing',
        formations: ds.formations ?? 'missing',
        equipment_stats: ds.equipment_stats ?? 'missing',
        designers: (c.designers?.length ?? 0) > 0 ? (ds.designers ?? 'estimated') : 'missing',
        research: (c.military?.techs?.length ?? 0) > 0 ? (ds.research ?? 'estimated') : 'missing',
        intelligence: c.agency ? (ds.intelligence ?? 'estimated') : 'missing',
      },
      models,
    };
  });
  return { categories: cats, rows };
}

async function selftest() {
  // Each fixture mutates a copy of the real pack and expects at least one error with the given text.
  const { cp, mkdtemp: mk } = await import('node:fs/promises');
  const base = await mkdtemp(join(tmpdir(), 'redline-campaign-'));
  const cases = [
    ['duplicate id', async (d) => {
      const p = join(d, 'equipment', 'infantry.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('  - id: equipment.ak74m', '  - id: equipment.m4_carbine'));
    }, 'duplicate id "equipment.m4_carbine"', 'equipment/infantry.yaml'],
    ['broken reference', async (d) => {
      const p = join(d, 'templates', 'templates.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('{ type: unit.engineers, count: 1 }', '{ type: unit.wizards, count: 1 }'));
    }, 'unknown unit type "unit.wizards"', 'templates/templates.yaml'],
    ['impossible date', async (d) => {
      const p = join(d, 'countries', 'USA.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('term_end: "2001-01-20"', 'term_end: "2001-02-30"'));
    }, 'term_end is not a valid date', 'countries/USA.yaml'],
    ['negative inventory', async (d) => {
      const p = join(d, 'countries', 'RUS.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('equipment.bmp3: 15', 'equipment.bmp3: -4'));
    }, 'must be a non-negative integer', 'countries/RUS.yaml'],
    ['incompatible module', async (d) => {
      const p = join(d, 'designers', 'armor.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('          - module.armor.protection.tusk\n', '          - module.fighter.fuel.drop_tanks\n'));
    }, 'incompatible module "module.fighter.fuel.drop_tanks"', 'designers/armor.yaml'],
    ['path unknown next', async (d) => {
      const p = join(d, 'paths', 'paths.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('next: [path.usa.force_transformation.deliver]', 'next: [path.usa.force_transformation.bogus]'));
    }, 'next references unknown step', 'paths/paths.yaml'],
    ['offer exceeds stock', async (d) => {
      const p = join(d, 'markets', 'offers.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('quantity: 15\n    condition: new\n    unit_price_cents: 265000000', 'quantity: 99\n    condition: new\n    unit_price_cents: 265000000'));
    }, 'the offer promises 99', 'markets/offers.yaml'],
    ['overlay before base', async (d) => {
      const p = join(d, 'overlays', '2004.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('effective_from: 2004-01-01', 'effective_from: 1999-01-01'));
    }, 'is before base start_date', 'overlays/2004.yaml'],
    ['overlay unknown country', async (d) => {
      const p = join(d, 'overlays', '2004.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('  USA:\n    start:', '  XXX:\n    start:'));
    }, 'country "XXX" is not defined', 'overlays/2004.yaml'],
    ['overlay unknown leader', async (d) => {
      const p = join(d, 'overlays', '2004.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('leader: USA-leader-2004', 'leader: USA-leader-missing'));
    }, 'is not in the character roster', 'overlays/2004.yaml'],
    ['overlay unknown equipment', async (d) => {
      const p = join(d, 'overlays', '2004.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('    model: equipment.bradley\n', '    model: equipment.unknown\n'));
    }, 'model references unknown equipment', 'overlays/2004.yaml'],
    ['strategic non-SAM model', async (d) => {
      const p = join(d, 'strategic', 'strategic.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('model: equipment.patriot', 'model: equipment.m1a2'));
    }, 'must be an equipment.sam battery', 'strategic/strategic.yaml'],
    ['strategic unknown missile ref', async (d) => {
      const p = join(d, 'strategic', 'strategic.yaml');
      const src = await readFile(p, 'utf8');
      await writeFile(p, src.replace('missile.short_range: 12', 'missile.unknown: 12'));
    }, 'unknown missile "missile.unknown"', 'strategic/strategic.yaml'],
  ];
  let ok = true;
  for (const [name, mutate, expectText, expectFile] of cases) {
    const dir = join(base, name.replace(/\W+/g, '-'));
    await cp(DEFAULT_ROOT, dir, { recursive: true });
    await mutate(dir);
    const res = await validateCampaignDir(dir);
    const hit = res.errors.find((e) => e.includes(expectText) && e.includes(expectFile));
    if (res.errors.length === 0 || !hit) {
      ok = false;
      console.error(`✗ selftest "${name}": expected an error containing "${expectText}" in ${expectFile}; got:\n  ${res.errors.join('\n  ') || '(no errors)'}`);
    } else {
      console.log(`✓ selftest rejected ${name}: ${hit}`);
    }
  }
  await rm(base, { recursive: true, force: true });
  // and the pristine pack must be clean
  const clean = await validateCampaignDir(DEFAULT_ROOT);
  if (clean.errors.length > 0) { ok = false; console.error(`✗ pristine pack has ${clean.errors.length} error(s):\n  ${clean.errors.join('\n  ')}`); }
  else console.log(`✓ pristine pack valid: ${Object.entries(clean.counts).map(([k, v]) => `${k}=${v}`).join(' ')}`);
  return ok;
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const args = process.argv.slice(2);
  const rootIdx = args.indexOf('--root');
  const root = rootIdx >= 0 ? resolve(args[rootIdx + 1]) : DEFAULT_ROOT;
  if (args.includes('--selftest')) {
    const ok = await selftest();
    process.exit(ok ? 0 : 1);
  }
  const res = await validateCampaignDir(root, { coverage: args.includes('--coverage') });
  if (args.includes('--json')) {
    console.log(JSON.stringify({ errors: res.errors, counts: res.counts, coverage: res.coverage }, null, 2));
  } else {
    if (res.errors.length > 0) {
      console.error(`✗ campaign validation failed: ${res.errors.length} error(s)`);
      for (const e of res.errors) console.error(`  - ${e}`);
    } else {
      console.log(`✓ campaign pack valid: ${Object.entries(res.counts).map(([k, v]) => `${k}=${v}`).join(' ')}`);
    }
    if (res.coverage) {
      console.log(`\nCoverage (latest supported date ${res.manifest.latest_historical_date}; entries after that are scenario projections):`);
      console.log(`| Country | ${res.coverage.categories.join(' | ')} |`);
      console.log(`|---|${res.coverage.categories.map(() => '---').join('|')}|`);
      for (const r of res.coverage.rows) console.log(`| ${r.tag} | ${res.coverage.categories.map((c) => r.data[c]).join(' | ')} |`);
    }
  }
  process.exit(res.errors.length === 0 ? 0 : 1);
}
