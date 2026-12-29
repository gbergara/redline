//! TOML → validated compiled content packs (paper §11).
//!
//! Gates enforced here: schema/unknown-field lint, reference integrity (countries, flags,
//! modifiers, loc keys, policy prerequisites), predicate depth ≤ 8, policy DAG acyclicity and
//! reachability, finite effect lists, event window/MTTH/termination checks, loc key parity
//! between en and es, original-text sanity, deterministic compilation and blake3 pinning.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dzygar_core::calendar::days_in_month;

use crate::compiled::{
    BlocDef, BuildingDef, CommodityDef, CompiledAlt, CompiledChoice, CompiledContent,
    CompiledDecision, CompiledEvent, CompiledMtthMod, CompiledPack, CompiledPolicy, CountryDef,
    DoctrineDef, EconDef, EquipmentDef, FactionArchetypeDef, FlagDef, LawDefCompiled,
    MAX_CHOICES_PER_EVENT, MAX_EFFECTS_PER_LIST, MAX_MTTH_MODIFIERS, MAX_TAGS_PER_EVENT,
    ModifierDef, NamedDef, PackKind, PoliticsDef, StateDef, SubideologyDef, TechDef, TechPackDef,
    TrainingDef, UnlockDef, VariantDef, WorldDef, collect_signal_keys, locale_hash,
};
use crate::cond::{Cond, TagId, validate_predicate};
use crate::effect::{Effect, TaxKind};
use crate::pack::{LocKey, PackId, PackSet};
use crate::profile::REDLINE_CALENDAR;
use crate::raw::{RawAlt, RawCond, RawEffect, RawFile, SUPPORTED_SCHEMA};

const MAX_CHARS_PER_LOC_VALUE: usize = 400;
const MAX_CENTS_MAGNITUDE: i64 = 1_000_000_000_000_000;

/// Banned copied-prose markers (clean room, AGENTS.md non-negotiable 1). Lower-case match.
const BANNED_LOC_SUBSTRINGS: [&str; 6] = [
    "millennium dawn",
    "clausewitz",
    "paradox interactive",
    "national focus",
    "focus tree",
    "kaiserreich",
];

fn collect_toml(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_toml(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("toml") {
            out.push(path);
        }
    }
    Ok(())
}

fn load_loc_file(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("{}: invalid JSON: {e}", path.display()))?;
    let obj = value
        .as_object()
        .ok_or_else(|| format!("{}: top level must be an object", path.display()))?;
    let mut out = BTreeMap::new();
    for (k, v) in obj {
        let s = v
            .as_str()
            .ok_or_else(|| format!("{}: key {k:?} is not a string", path.display()))?;
        out.insert(k.clone(), s.to_string());
    }
    Ok(out)
}

fn placeholder_names(msg: &str) -> Result<BTreeSet<String>, String> {
    let mut names = BTreeSet::new();
    let mut chars = msg.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                let mut inner = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    if c == '{' {
                        return Err("nested placeholder".into());
                    }
                    inner.push(c);
                }
                if !closed {
                    return Err("unclosed placeholder".into());
                }
                let name = inner
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .split(':')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if name.is_empty() {
                    return Err("empty placeholder".into());
                }
                names.insert(name);
            }
            '}' => return Err("unmatched closing brace".into()),
            _ => {}
        }
    }
    Ok(names)
}

fn check_loc_entry(key: &str, locale: &str, value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Some(format!("loc[{locale}] key {key:?}: empty value"));
    }
    if trimmed != value {
        return Some(format!(
            "loc[{locale}] key {key:?}: leading/trailing whitespace"
        ));
    }
    if value.starts_with("loc:") {
        return Some(format!(
            "loc[{locale}] key {key:?}: value is another loc reference"
        ));
    }
    if value.chars().count() > MAX_CHARS_PER_LOC_VALUE {
        return Some(format!(
            "loc[{locale}] key {key:?}: value exceeds {MAX_CHARS_PER_LOC_VALUE} chars (original-text check)"
        ));
    }
    let lower = value.to_ascii_lowercase();
    for banned in BANNED_LOC_SUBSTRINGS {
        if lower.contains(banned) {
            return Some(format!(
                "loc[{locale}] key {key:?}: banned source-text marker {banned:?} (original-text check)"
            ));
        }
    }
    if let Err(e) = placeholder_names(value) {
        return Some(format!("loc[{locale}] key {key:?}: {e}"));
    }
    None
}

/// Validate and load the `en`/`es` locale pair under `<root>/loc`.
fn load_locales(
    root: &Path,
    errors: &mut Vec<String>,
) -> Option<BTreeMap<String, BTreeMap<String, String>>> {
    let loc_dir = root.join("loc");
    let en_path = loc_dir.join("en.json");
    let es_path = loc_dir.join("es.json");
    let en = match load_loc_file(&en_path) {
        Ok(v) => v,
        Err(e) => {
            errors.push(format!("{e} (content packs require loc/en.json)"));
            return None;
        }
    };
    let es = match load_loc_file(&es_path) {
        Ok(v) => v,
        Err(e) => {
            errors.push(format!("{e} (content packs require loc/es.json)"));
            return None;
        }
    };
    if en.is_empty() {
        errors.push("loc/en.json: catalogue is empty".into());
    }
    for (locale, cat) in [("en", &en), ("es", &es)] {
        for (k, v) in cat {
            let valid_key = k.trim() == k
                && !k.is_empty()
                && k.split('.').all(|seg| {
                    !seg.is_empty()
                        && seg.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
                        })
                });
            if !valid_key {
                errors.push(format!(
                    "loc[{locale}] key {k:?}: keys must be dot-separated lower_snake identifiers"
                ));
            }
            if let Some(e) = check_loc_entry(k, locale, v) {
                errors.push(e);
            }
        }
    }
    for (k, en_val) in &en {
        match es.get(k) {
            None => errors.push(format!("loc[es]: missing key {k:?} (present in en)")),
            Some(es_val) => match (placeholder_names(en_val), placeholder_names(es_val)) {
                (Ok(a), Ok(b)) if a != b => errors.push(format!(
                    "loc[es] key {k:?}: placeholder mismatch en={a:?} es={b:?}"
                )),
                (Err(e), _) | (_, Err(e)) => errors.push(format!("loc key {k:?}: {e}")),
                _ => {}
            },
        }
    }
    for k in es.keys() {
        if !en.contains_key(k) {
            errors.push(format!("loc[es]: extra key {k:?} (not in en)"));
        }
    }
    let mut locales = BTreeMap::new();
    locales.insert("en".to_string(), en);
    locales.insert("es".to_string(), es);
    Some(locales)
}

struct WorldLookup {
    tags: BTreeMap<String, TagId>,
    flags: BTreeMap<String, u16>,
    modifiers: BTreeMap<String, u16>,
}

fn build_world_lookup(
    files: &[(PathBuf, RawFile)],
    errors: &mut Vec<String>,
) -> (Option<WorldDef>, WorldLookup, BTreeSet<String>) {
    let mut world_files: Vec<(&PathBuf, &RawFile)> = files
        .iter()
        .filter(|(_, f)| f.kind == "world")
        .map(|(p, f)| (p, f))
        .collect();
    if world_files.len() > 1 {
        errors.push("multiple world packs found; declare exactly one core.world pack".into());
    }
    let mut lookup = WorldLookup {
        tags: BTreeMap::new(),
        flags: BTreeMap::new(),
        modifiers: BTreeMap::new(),
    };
    let mut declared_loc = BTreeSet::new();
    let Some((path, raw)) = world_files.pop() else {
        return (None, lookup, declared_loc);
    };
    if raw.countries.is_empty() {
        errors.push(format!(
            "{}: world pack has no [[countries]]",
            path.display()
        ));
    }
    let mut world = WorldDef::default();
    let mut tags_seen = BTreeSet::new();
    let mut p5_count = 0u32;
    let mut loc_names = BTreeMap::new();
    for (i, c) in raw.countries.iter().enumerate() {
        if c.tag.len() != 3
            || !c
                .tag
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            errors.push(format!(
                "{}: country[{i}] tag {:?} must be 3 uppercase ASCII/digit chars",
                path.display(),
                c.tag
            ));
            continue;
        }
        if !tags_seen.insert(c.tag.clone()) {
            errors.push(format!(
                "{}: duplicate country tag {:?}",
                path.display(),
                c.tag
            ));
            continue;
        }
        if c.rank > 4 {
            errors.push(format!(
                "{}: country {:?} rank {} out of range 0..=4",
                path.display(),
                c.tag,
                c.rank
            ));
        }
        let tag: [u8; 3] = [
            c.tag.as_bytes()[0],
            c.tag.as_bytes()[1],
            c.tag.as_bytes()[2],
        ];
        if let Some(idx) = loc_names.insert(c.name.clone(), c.tag.clone()) {
            errors.push(format!(
                "{}: countries {:?} and {:?} share loc key {:?}",
                path.display(),
                idx,
                c.tag,
                c.name
            ));
        }
        declared_loc.insert(c.name.clone());
        lookup.tags.insert(c.tag.clone(), TagId(i as u16 + 1));
        if c.p5 {
            p5_count += 1;
        }
        world.countries.push(CountryDef {
            tag,
            name: LocKey(0),
            rank: c.rank,
            p5: c.p5,
            nato_founder: c.nato_founder,
        });
    }
    if !raw.countries.is_empty() && p5_count != 5 {
        errors.push(format!(
            "{}: world pack must declare exactly 5 permanent UNSC members, found {p5_count}",
            path.display()
        ));
    }
    // Flags and modifiers are interned in sorted order so ids do not depend on file ordering.
    let mut flags = raw.flags.clone();
    flags.sort();
    for w in flags.windows(2) {
        if w[0] == w[1] {
            errors.push(format!("{}: duplicate flag {:?}", path.display(), w[0]));
        }
    }
    for (i, name) in flags.iter().enumerate() {
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            errors.push(format!(
                "{}: flag {name:?} must be a lower_snake identifier",
                path.display()
            ));
        }
        let id = (i + 1) as u16;
        lookup.flags.insert(name.clone(), id);
        world.flags.push(FlagDef {
            id,
            key: name.clone().into_boxed_str(),
        });
    }
    let mut mods = raw.modifiers.clone();
    mods.sort();
    for w in mods.windows(2) {
        if w[0] == w[1] {
            errors.push(format!("{}: duplicate modifier {:?}", path.display(), w[0]));
        }
    }
    for (i, name) in mods.iter().enumerate() {
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            errors.push(format!(
                "{}: modifier {name:?} must be a lower_snake identifier",
                path.display()
            ));
        }
        let id = (i + 1) as u16;
        lookup.modifiers.insert(name.clone(), id);
        world.modifiers.push(ModifierDef {
            id,
            key: name.clone().into_boxed_str(),
        });
    }
    (Some(world), lookup, declared_loc)
}

fn collect_file_loc_refs(file: &RawFile) -> Vec<String> {
    let mut out = Vec::new();
    for c in &file.countries {
        out.push(c.name.clone());
    }
    for p in &file.policies {
        out.push(p.title.clone());
        out.push(p.description.clone());
    }
    for e in &file.events {
        out.push(e.title.clone());
        out.push(e.summary.clone());
        for c in &e.choices {
            out.push(c.title.clone());
        }
        if let Some(alt) = &e.alt {
            out.push(alt.title.clone());
        }
    }
    for c in &file.commodities {
        out.push(c.name.clone());
    }
    for b in &file.buildings {
        out.push(b.name.clone());
    }
    for n in &file.ideologies {
        out.push(n.name.clone());
    }
    for sd in &file.subideologies {
        out.push(sd.name.clone());
    }
    for f in &file.factions {
        out.push(f.name.clone());
    }
    for l in &file.laws {
        out.push(l.name.clone());
        for st in &l.stances {
            out.push(st.name.clone());
        }
    }
    for b in &file.blocs {
        out.push(b.name.clone());
    }
    for t in &file.techs {
        out.push(t.title.clone());
    }
    for e in &file.equipment {
        out.push(e.title.clone());
        for v in &e.variants {
            out.push(v.title.clone());
        }
    }
    for d in &file.doctrines {
        out.push(d.title.clone());
    }
    for t in &file.training_levels {
        out.push(t.title.clone());
    }
    for d in &file.decisions {
        out.push(d.title.clone());
        out.push(d.summary.clone());
    }
    out
}

fn resolve_cond(cond: &RawCond, lookup: &WorldLookup, ctx: &str, errors: &mut Vec<String>) -> Cond {
    let resolved = match cond {
        RawCond::Always => Cond::Always,
        RawCond::Flag { country, flag } => {
            let tag = resolve_tag(lookup, country, ctx, errors);
            let flag_id = match lookup.flags.get(flag) {
                Some(id) => *id,
                None => {
                    errors.push(format!(
                        "{ctx}: flag reference {flag:?} is not declared in the world pack"
                    ));
                    1
                }
            };
            Cond::Flag {
                country: tag,
                flag: flag_id,
            }
        }
        RawCond::CountryStabilityGte { country, bps } => {
            if *bps > 10_000 {
                errors.push(format!(
                    "{ctx}: country_stability_gte bps {bps} exceeds 10000"
                ));
            }
            Cond::CountryStabilityGte {
                country: resolve_tag(lookup, country, ctx, errors),
                bps: *bps,
            }
        }
        RawCond::WorldTensionBetween { lo_bps, hi_bps } => {
            if *hi_bps > 10_000 {
                errors.push(format!(
                    "{ctx}: world_tension_between hi_bps {hi_bps} exceeds 10000"
                ));
            }
            Cond::WorldTensionBetween {
                lo_bps: *lo_bps,
                hi_bps: *hi_bps,
            }
        }
        RawCond::HasPosture { country, posture } => {
            let p = match posture.as_str() {
                "survive" => 0,
                "retrench" => 1,
                "hedge" => 2,
                "build" => 3,
                "assert" => 4,
                "expand" => 5,
                other => {
                    errors.push(format!("{ctx}: unknown posture {other:?}"));
                    0
                }
            };
            Cond::HasPosture {
                country: resolve_tag(lookup, country, ctx, errors),
                posture: p,
            }
        }
        RawCond::Not { of } => Cond::Not(Box::new(resolve_cond(of, lookup, ctx, errors))),
        RawCond::All { items } => Cond::All(
            items
                .iter()
                .map(|c| resolve_cond(c, lookup, ctx, errors))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        ),
        RawCond::Any { items } => Cond::Any(
            items
                .iter()
                .map(|c| resolve_cond(c, lookup, ctx, errors))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        ),
    };
    // Validate through the shared kernel validator (depth ≤ 8, non-empty combinators, ranges).
    if let Err(e) = validate_predicate(&resolved) {
        errors.push(format!("{ctx}: {e}"));
    }
    resolved
}

fn resolve_tag(lookup: &WorldLookup, tag: &str, ctx: &str, errors: &mut Vec<String>) -> TagId {
    match lookup.tags.get(tag) {
        Some(id) => *id,
        None => {
            errors.push(format!(
                "{ctx}: country reference {tag:?} is not declared in the world pack"
            ));
            TagId(1)
        }
    }
}

fn resolve_effects(
    effects: &[RawEffect],
    lookup: &WorldLookup,
    ctx: &str,
    errors: &mut Vec<String>,
) -> Vec<Effect> {
    if effects.len() > MAX_EFFECTS_PER_LIST {
        errors.push(format!(
            "{ctx}: effect list length {} exceeds cap {MAX_EFFECTS_PER_LIST}",
            effects.len()
        ));
    }
    let mut out = Vec::with_capacity(effects.len());
    for (i, e) in effects.iter().enumerate() {
        let ectx = format!("{ctx}.effects[{i}]");
        let compiled = match e {
            RawEffect::AddTreasury { country, cents } => {
                if cents.abs() > MAX_CENTS_MAGNITUDE {
                    errors.push(format!("{ectx}: cents magnitude exceeds cap"));
                }
                Effect::AddTreasury {
                    country: resolve_tag(lookup, country, &ectx, errors),
                    cents: *cents,
                }
            }
            RawEffect::ChangeTax {
                country,
                tax,
                delta_bps,
            } => {
                if delta_bps.abs() > 5_000 {
                    errors.push(format!("{ectx}: change_tax delta_bps out of ±5000"));
                }
                let kind = match tax.as_str() {
                    "corporate" => TaxKind::Corporate,
                    "personal" => TaxKind::Personal,
                    other => {
                        errors.push(format!("{ectx}: unknown tax {other:?}"));
                        TaxKind::Corporate
                    }
                };
                Effect::ChangeTax {
                    country: resolve_tag(lookup, country, &ectx, errors),
                    tax: kind,
                    delta_bps: *delta_bps,
                }
            }
            RawEffect::AddInfluence {
                from,
                to,
                delta_bps,
            } => {
                if from == to {
                    errors.push(format!("{ectx}: add_influence from and to must differ"));
                }
                if delta_bps.abs() > 10_000 {
                    errors.push(format!("{ectx}: add_influence delta_bps out of ±10000"));
                }
                Effect::AddInfluence {
                    from: resolve_tag(lookup, from, &ectx, errors),
                    to: resolve_tag(lookup, to, &ectx, errors),
                    delta_bps: *delta_bps,
                }
            }
            RawEffect::AddStability { country, delta_bps } => {
                if delta_bps.abs() > 10_000 {
                    errors.push(format!("{ectx}: add_stability delta_bps out of ±10000"));
                }
                Effect::AddStability {
                    country: resolve_tag(lookup, country, &ectx, errors),
                    delta_bps: *delta_bps,
                }
            }
            RawEffect::AddWarSupport { country, delta_bps } => {
                if delta_bps.abs() > 10_000 {
                    errors.push(format!("{ectx}: add_war_support delta_bps out of ±10000"));
                }
                Effect::AddWarSupport {
                    country: resolve_tag(lookup, country, &ectx, errors),
                    delta_bps: *delta_bps,
                }
            }
            RawEffect::SetFlag { country, flag } => {
                let flag_id = match lookup.flags.get(flag) {
                    Some(id) => *id,
                    None => {
                        errors.push(format!(
                            "{ectx}: flag reference {flag:?} is not declared in the world pack"
                        ));
                        1
                    }
                };
                Effect::SetFlag {
                    country: resolve_tag(lookup, country, &ectx, errors),
                    flag: flag_id,
                }
            }
            RawEffect::ApplyModifier {
                country,
                modifier,
                days,
            } => {
                if *days == 0 || *days > 3_650 {
                    errors.push(format!("{ectx}: apply_modifier days must be 1..=3650"));
                }
                let modifier_id = match lookup.modifiers.get(modifier) {
                    Some(id) => *id,
                    None => {
                        errors.push(format!(
                            "{ectx}: modifier reference {modifier:?} is not declared in the world pack"
                        ));
                        1
                    }
                };
                Effect::ApplyModifier {
                    country: resolve_tag(lookup, country, &ectx, errors),
                    modifier: modifier_id,
                    days: *days,
                }
            }
        };
        out.push(compiled);
    }
    out
}

fn parse_date(text: &str, ctx: &str, errors: &mut Vec<String>) -> u64 {
    let bytes = text.as_bytes();
    let bad = || format!("{ctx}: invalid date {text:?} (expected YYYY-MM-DD)");
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        errors.push(bad());
        return 0;
    }
    let year: i32 = match text[0..4].parse() {
        Ok(v) => v,
        Err(_) => {
            errors.push(bad());
            return 0;
        }
    };
    let month: u32 = match text[5..7].parse() {
        Ok(v) => v,
        Err(_) => {
            errors.push(bad());
            return 0;
        }
    };
    let day: u32 = match text[8..10].parse() {
        Ok(v) => v,
        Err(_) => {
            errors.push(bad());
            return 0;
        }
    };
    let epoch_year = REDLINE_CALENDAR.epoch_year();
    if !(epoch_year..=epoch_year + 200).contains(&year) || !(1..=12).contains(&month) || day == 0 {
        errors.push(bad());
        return 0;
    }
    if day > days_in_month(year, month) {
        errors.push(bad());
        return 0;
    }
    REDLINE_CALENDAR.from_ymd(year, month, day).0
}

fn loc_key(
    intern: &BTreeMap<String, LocKey>,
    key: &str,
    ctx: &str,
    errors: &mut Vec<String>,
) -> LocKey {
    if !key.starts_with("loc:") {
        errors.push(format!(
            "{ctx}: expected a localisation key starting with loc:, got {key:?} (no inline prose)"
        ));
        return LocKey(0);
    }
    match intern.get(key) {
        Some(k) => *k,
        None => {
            errors.push(format!("{ctx}: unresolved loc key {key:?}"));
            LocKey(0)
        }
    }
}

fn compile_policies(
    raw: &RawFile,
    path: &Path,
    lookup: &WorldLookup,
    intern: &BTreeMap<String, LocKey>,
    errors: &mut Vec<String>,
) -> CompiledPack {
    let mut policies: Vec<CompiledPolicy> = Vec::new();
    let mut keys: BTreeMap<String, (u16, Option<u16>)> = BTreeMap::new();
    let mut groups: Vec<Option<u16>> = Vec::new();
    for (i, p) in raw.policies.iter().enumerate() {
        let ctx = format!("{}: policies[{i}] {:?}", path.display(), p.id);
        if p.id.is_empty() {
            errors.push(format!("{ctx}: policy id is empty"));
        }
        if keys.contains_key(&p.id) {
            errors.push(format!("{ctx}: duplicate policy id"));
        }
        let major = p
            .major
            .as_ref()
            .map(|tag| resolve_tag(lookup, tag, &ctx, errors));
        let group = major.map(|t| t.0);
        let id = (policies.len() + 1) as u16;
        keys.insert(p.id.clone(), (id, group));
        if p.cost_pp <= 0 || p.cost_pp > 5_000 {
            errors.push(format!("{ctx}: cost_pp {} must be 1..=5000", p.cost_pp));
        }
        if p.duration_days == 0 || p.duration_days > 3_650 {
            errors.push(format!(
                "{ctx}: duration_days {} must be 1..=3650",
                p.duration_days
            ));
        }
        policies.push(CompiledPolicy {
            id,
            key: p.id.clone().into_boxed_str(),
            title: loc_key(intern, &p.title, &ctx, errors),
            description: loc_key(intern, &p.description, &ctx, errors),
            cost_pp: p.cost_pp,
            duration_days: p.duration_days,
            requires: Vec::new(),
            gate: match &p.gate {
                Some(g) => resolve_cond(g, lookup, &format!("{ctx}.gate"), errors),
                None => Cond::Always,
            },
            effects: resolve_effects(&p.effects, lookup, &ctx, errors),
            major,
            tier: 0,
        });
        groups.push(group);
    }
    // Resolve prerequisite ids (same major/global group) and check DAG acyclicity.
    let mut edges: Vec<Vec<u16>> = vec![Vec::new(); policies.len()];
    let mut indegree = vec![0usize; policies.len()];
    for (i, p) in raw.policies.iter().enumerate() {
        let ctx = format!("{}: policy {:?}", path.display(), p.id);
        let mut reqs = Vec::new();
        for req in &p.requires {
            match keys.get(req) {
                Some((id, group)) if *id as usize != i + 1 => {
                    if *group != groups[i] {
                        errors.push(format!(
                            "{ctx}: requires {req:?} across major groups (DAGs are per major)"
                        ));
                    } else {
                        reqs.push(*id);
                    }
                }
                Some(_) => errors.push(format!("{ctx}: requires itself")),
                None => errors.push(format!("{ctx}: requires unknown policy node {req:?}")),
            }
        }
        reqs.sort_unstable();
        reqs.dedup();
        policies[i].requires = reqs.clone();
        for req_id in &reqs {
            let req_idx = (*req_id - 1) as usize;
            edges[req_idx].push((i + 1) as u16);
            indegree[i] += 1;
        }
    }
    // Kahn topological sort (ascending node id ties keep output deterministic).
    let mut queue: Vec<u16> = (1..=policies.len() as u16)
        .filter(|id| indegree[(*id - 1) as usize] == 0)
        .collect();
    let mut order = Vec::new();
    let mut head = 0usize;
    while head < queue.len() {
        let id = queue[head];
        head += 1;
        order.push(id);
        for &next in &edges[(id - 1) as usize] {
            let idx = (next - 1) as usize;
            indegree[idx] -= 1;
            if indegree[idx] == 0 {
                queue.push(next);
            }
        }
    }
    if order.len() != policies.len() {
        errors.push(format!(
            "{}: policy DAG has a cycle ({} of {} nodes on acyclic paths)",
            path.display(),
            order.len(),
            policies.len()
        ));
    }
    // Reachability from requirement-free roots and a root per major group.
    let mut roots: Vec<u16> = policies
        .iter()
        .filter(|p| p.requires.is_empty())
        .map(|p| p.id)
        .collect();
    roots.sort_unstable();
    if !policies.is_empty() && roots.is_empty() {
        errors.push(format!(
            "{}: policy DAG has no root node (unreachable)",
            path.display()
        ));
    }
    let mut groups_with_root: BTreeSet<Option<u16>> = BTreeSet::new();
    for r in &roots {
        groups_with_root.insert(groups[(*r - 1) as usize]);
    }
    for g in &groups {
        if !groups_with_root.contains(g) {
            errors.push(format!(
                "{}: policy group {:?} has no root node (unreachable)",
                path.display(),
                g
            ));
        }
    }
    let mut reachable = vec![false; policies.len()];
    let mut stack = roots.clone();
    while let Some(id) = stack.pop() {
        let idx = (id - 1) as usize;
        if reachable[idx] {
            continue;
        }
        reachable[idx] = true;
        for &next in &edges[idx] {
            stack.push(next);
        }
    }
    for p in &policies {
        let idx = (p.id - 1) as usize;
        if !reachable[idx] {
            errors.push(format!(
                "{}: policy {:?} is unreachable from a root program",
                path.display(),
                p.key
            ));
        }
    }
    // Longest-path tier on the topological order (cycles already reported, guard bounds).
    if order.len() == policies.len() {
        for &id in &order {
            let idx = (id - 1) as usize;
            let mut tier = 0u8;
            for &req in &policies[idx].requires {
                let parent = &policies[(req - 1) as usize];
                tier = tier.max(parent.tier.saturating_add(1));
            }
            policies[idx].tier = tier;
        }
    }
    // Compiled decisions for this policy pack.
    let mut decisions: Vec<CompiledDecision> = Vec::new();
    let mut decision_ids = BTreeSet::new();
    let mut decision_keys = BTreeSet::new();
    for (i, d) in raw.decisions.iter().enumerate() {
        let ctx = format!("{}: decisions[{i}] {:?}", path.display(), d.key);
        if d.id == 0 || !decision_ids.insert(d.id) {
            errors.push(format!("{ctx}: decision id {} is zero or duplicated", d.id));
        }
        if d.key.is_empty() || !decision_keys.insert(d.key.clone()) {
            errors.push(format!("{ctx}: decision key is empty or duplicated"));
        }
        if d.cost_pp < 0 || d.cost_pp > 5_000 {
            errors.push(format!("{ctx}: cost_pp {} must be 0..=5000", d.cost_pp));
        }
        if d.cooldown_days > 3_650 {
            errors.push(format!(
                "{ctx}: cooldown_days {} exceeds 3650",
                d.cooldown_days
            ));
        }
        let major = d
            .major
            .as_ref()
            .map(|tag| resolve_tag(lookup, tag, &ctx, errors));
        let visible = match &d.visible {
            Some(c) => resolve_cond(c, lookup, &format!("{ctx}.visible"), errors),
            None => Cond::Always,
        };
        decisions.push(CompiledDecision {
            id: d.id,
            key: d.key.clone().into_boxed_str(),
            title: loc_key(intern, &d.title, &ctx, errors),
            summary: loc_key(intern, &d.summary, &ctx, errors),
            major,
            cost_pp: d.cost_pp,
            cooldown_days: d.cooldown_days,
            visible,
            effects: resolve_effects(&d.effects, lookup, &ctx, errors),
        });
    }
    let loc_keys = referenced_loc_keys(raw);
    CompiledPack {
        kind: PackKind::Policy,
        id: PackId(raw.id.clone().into_boxed_str()),
        version: raw.version,
        schema: raw.schema,
        loc_keys,
        world: None,
        policies,
        events: Vec::new(),
        decisions,
        econ: None,
        politics: None,
        blocs: Vec::new(),
        tech: None,
    }
}

fn compile_events(
    raw: &RawFile,
    path: &Path,
    lookup: &WorldLookup,
    intern: &BTreeMap<String, LocKey>,
    event_keys: &mut BTreeSet<String>,
    errors: &mut Vec<String>,
) -> CompiledPack {
    let mut events = Vec::new();
    for (i, e) in raw.events.iter().enumerate() {
        let ctx = format!("{}: events[{i}] {:?}", path.display(), e.id);
        if e.id.is_empty() {
            errors.push(format!("{ctx}: event id is empty"));
        }
        if !event_keys.insert(e.id.clone()) {
            errors.push(format!("{ctx}: duplicate event id"));
        }
        if e.tags.len() > MAX_TAGS_PER_EVENT {
            errors.push(format!(
                "{ctx}: {} tags exceeds cap {MAX_TAGS_PER_EVENT}",
                e.tags.len()
            ));
        }
        for tag in &e.tags {
            if tag.is_empty()
                || tag.len() > 32
                || !tag.bytes().all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || b == b':'
                        || b == b'_'
                        || b == b'-'
                })
            {
                errors.push(format!("{ctx}: tag {tag:?} is not a clean lowercase token"));
            }
        }
        let earliest_tick = parse_date(
            &e.window.earliest,
            &format!("{ctx}.window.earliest"),
            errors,
        );
        let latest_tick = parse_date(&e.window.latest, &format!("{ctx}.window.latest"), errors);
        if earliest_tick > latest_tick {
            errors.push(format!(
                "{ctx}: window earliest {} is after latest {}",
                e.window.earliest, e.window.latest
            ));
        }
        let weekly = match e.scheduling.cadence.as_str() {
            "weekly" => true,
            "monthly" => false,
            other => {
                errors.push(format!("{ctx}: unknown cadence {other:?}"));
                true
            }
        };
        let s = &e.scheduling;
        if s.min_mtth_days == 0 || s.min_mtth_days > s.base_mtth_days {
            errors.push(format!(
                "{ctx}: min_mtth_days {} must be 1..=base_mtth_days {}",
                s.min_mtth_days, s.base_mtth_days
            ));
        }
        if s.base_mtth_days > s.max_mtth_days {
            errors.push(format!(
                "{ctx}: base_mtth_days {} exceeds max_mtth_days {}",
                s.base_mtth_days, s.max_mtth_days
            ));
        }
        if s.max_mtth_days > 100_000 {
            errors.push(format!(
                "{ctx}: max_mtth_days {} exceeds 100000",
                s.max_mtth_days
            ));
        }
        if e.mtth_modifiers.len() > MAX_MTTH_MODIFIERS {
            errors.push(format!(
                "{ctx}: {} mtth modifiers exceeds cap {MAX_MTTH_MODIFIERS}",
                e.mtth_modifiers.len()
            ));
        }
        let prereqs = resolve_cond(&e.prereqs, lookup, &format!("{ctx}.prereqs"), errors);
        let mut mtth_modifiers = Vec::new();
        let mut signal_keys = Vec::new();
        collect_signal_keys(&prereqs, &mut signal_keys);
        for (mi, m) in e.mtth_modifiers.iter().enumerate() {
            if m.factor_bps < 1_000 || m.factor_bps > 30_000 {
                errors.push(format!(
                    "{ctx}.mtth_modifiers[{mi}]: factor_bps {} out of 1000..=30000",
                    m.factor_bps
                ));
            }
            let cond = resolve_cond(
                &m.cond,
                lookup,
                &format!("{ctx}.mtth_modifiers[{mi}].cond"),
                errors,
            );
            collect_signal_keys(&cond, &mut signal_keys);
            mtth_modifiers.push(CompiledMtthMod {
                cond,
                factor_bps: m.factor_bps,
            });
        }
        if e.choices.is_empty() {
            errors.push(format!("{ctx}: event has no choices (never terminating)"));
        }
        if e.choices.len() > MAX_CHOICES_PER_EVENT {
            errors.push(format!(
                "{ctx}: {} choices exceeds cap {MAX_CHOICES_PER_EVENT}",
                e.choices.len()
            ));
        }
        let mut choice_keys = BTreeSet::new();
        let mut choices = Vec::new();
        for (ci, c) in e.choices.iter().enumerate() {
            let cctx = format!("{ctx}.choices[{ci}]");
            if c.id.is_empty() || !choice_keys.insert(c.id.clone()) {
                errors.push(format!("{cctx}: choice id is empty or duplicated"));
            }
            if c.ai_weight == 0 {
                errors.push(format!("{cctx}: ai_weight must be positive"));
            }
            choices.push(CompiledChoice {
                key: c.id.clone().into_boxed_str(),
                title: loc_key(intern, &c.title, &cctx, errors),
                ai_weight: c.ai_weight,
                effects: resolve_effects(&c.effects, lookup, &cctx, errors),
            });
        }
        let alt = e.alt.as_ref().map(|RawAlt { title, effects }| CompiledAlt {
            title: loc_key(intern, title, &format!("{ctx}.alt"), errors),
            effects: resolve_effects(effects, lookup, &format!("{ctx}.alt"), errors),
        });
        signal_keys.sort_unstable();
        signal_keys.dedup();
        events.push(CompiledEvent {
            id: (i + 1) as u32,
            key: e.id.clone().into_boxed_str(),
            title: loc_key(intern, &e.title, &ctx, errors),
            summary: loc_key(intern, &e.summary, &ctx, errors),
            tags: e.tags.iter().map(|t| t.clone().into_boxed_str()).collect(),
            earliest_tick,
            latest_tick,
            weekly,
            base_mtth_days: s.base_mtth_days,
            min_mtth_days: s.min_mtth_days,
            max_mtth_days: s.max_mtth_days,
            prereqs,
            mtth_modifiers,
            choices,
            alt,
            signal_keys,
        });
    }
    let loc_keys = referenced_loc_keys(raw);
    CompiledPack {
        kind: PackKind::History,
        id: PackId(raw.id.clone().into_boxed_str()),
        version: raw.version,
        schema: raw.schema,
        loc_keys,
        world: None,
        policies: Vec::new(),
        events,
        decisions: Vec::new(),
        econ: None,
        politics: None,
        blocs: Vec::new(),
        tech: None,
    }
}

fn compile_named_list(
    raw: &[crate::raw::RawNamed],
    intern: &BTreeMap<String, LocKey>,
    ctx: &str,
    errors: &mut Vec<String>,
) -> Vec<NamedDef> {
    let mut out = Vec::with_capacity(raw.len());
    let mut seen = BTreeSet::new();
    for (i, n) in raw.iter().enumerate() {
        let nctx = format!("{ctx}[{i}] {:?}", n.key);
        if n.key.is_empty() || !seen.insert(n.key.clone()) {
            errors.push(format!("{nctx}: key is empty or duplicated"));
        }
        out.push(NamedDef {
            key: n.key.clone().into_boxed_str(),
            name: loc_key(intern, &n.name, &nctx, errors),
        });
    }
    out
}

fn compile_econ(
    raw: &RawFile,
    path: &Path,
    intern: &BTreeMap<String, LocKey>,
    errors: &mut Vec<String>,
) -> CompiledPack {
    if raw.commodities.len() != 12 {
        errors.push(format!(
            "{}: econ pack must declare exactly 12 commodities, found {}",
            path.display(),
            raw.commodities.len()
        ));
    }
    if raw.buildings.is_empty() {
        errors.push(format!("{}: econ pack has no buildings", path.display()));
    }
    let mut commodities = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, c) in raw.commodities.iter().enumerate() {
        let ctx = format!("{}: commodities[{i}] {:?}", path.display(), c.key);
        if c.key.is_empty() || !seen.insert(format!("c:{}", c.key)) {
            errors.push(format!("{ctx}: key is empty or duplicated"));
        }
        if c.base_price_cents <= 0 || c.base_price_cents > 1_000_000_000_000 {
            errors.push(format!("{ctx}: base_price_cents out of range"));
        }
        commodities.push(CommodityDef {
            key: c.key.clone().into_boxed_str(),
            name: loc_key(intern, &c.name, &ctx, errors),
            base_price_cents: c.base_price_cents,
        });
    }
    let mut buildings = Vec::new();
    for (i, b) in raw.buildings.iter().enumerate() {
        let ctx = format!("{}: buildings[{i}] {:?}", path.display(), b.key);
        if b.key.is_empty() || !seen.insert(format!("b:{}", b.key)) {
            errors.push(format!("{ctx}: key is empty or duplicated"));
        }
        if b.cost_cents <= 0 || b.cost_cents > 1_000_000_000_000 {
            errors.push(format!("{ctx}: cost_cents out of range"));
        }
        if b.output_bps < 0 || b.output_bps > 10_000 || b.jobs_bps < 0 || b.jobs_bps > 10_000 {
            errors.push(format!("{ctx}: output_bps/jobs_bps out of 0..=10000"));
        }
        buildings.push(BuildingDef {
            key: b.key.clone().into_boxed_str(),
            name: loc_key(intern, &b.name, &ctx, errors),
            cost_cents: b.cost_cents,
            output_bps: b.output_bps,
            jobs_bps: b.jobs_bps,
        });
    }
    let loc_keys = referenced_loc_keys(raw);
    CompiledPack {
        kind: PackKind::Econ,
        id: PackId(raw.id.clone().into_boxed_str()),
        version: raw.version,
        schema: raw.schema,
        loc_keys,
        world: None,
        policies: Vec::new(),
        events: Vec::new(),
        decisions: Vec::new(),
        econ: Some(EconDef {
            commodities,
            buildings,
        }),
        politics: None,
        blocs: Vec::new(),
        tech: None,
    }
}

fn compile_politics_pack(
    raw: &RawFile,
    path: &Path,
    intern: &BTreeMap<String, LocKey>,
    errors: &mut Vec<String>,
) -> CompiledPack {
    if raw.ideologies.len() != 5 {
        errors.push(format!(
            "{}: politics pack must declare 5 ideologies, found {}",
            path.display(),
            raw.ideologies.len()
        ));
    }
    if raw.subideologies.len() != 24 {
        errors.push(format!(
            "{}: politics pack must declare 24 subideologies, found {}",
            path.display(),
            raw.subideologies.len()
        ));
    }
    if raw.factions.len() != 23 {
        errors.push(format!(
            "{}: politics pack must declare 23 factions, found {}",
            path.display(),
            raw.factions.len()
        ));
    }
    if raw.laws.len() != 12 {
        errors.push(format!(
            "{}: politics pack must declare 12 laws, found {}",
            path.display(),
            raw.laws.len()
        ));
    }
    let ideologies = compile_named_list(
        &raw.ideologies,
        intern,
        &format!("{}: ideologies", path.display()),
        errors,
    );
    let mut subideologies = Vec::new();
    let mut sub_seen = BTreeSet::new();
    for (i, s) in raw.subideologies.iter().enumerate() {
        let ctx = format!("{}: subideologies[{i}] {:?}", path.display(), s.key);
        if s.key.is_empty() || !sub_seen.insert(s.key.clone()) {
            errors.push(format!("{ctx}: key is empty or duplicated"));
        }
        if s.group >= 5 {
            errors.push(format!("{ctx}: group {} out of range 0..=4", s.group));
        }
        subideologies.push(SubideologyDef {
            key: s.key.clone().into_boxed_str(),
            name: loc_key(intern, &s.name, &ctx, errors),
            group: s.group,
        });
    }
    let mut factions = Vec::new();
    let mut fac_seen = BTreeSet::new();
    for (i, f) in raw.factions.iter().enumerate() {
        let ctx = format!("{}: factions[{i}] {:?}", path.display(), f.key);
        if f.key.is_empty() || !fac_seen.insert(f.key.clone()) {
            errors.push(format!("{ctx}: key is empty or duplicated"));
        }
        if f.group >= 5 {
            errors.push(format!("{ctx}: group {} out of range 0..=4", f.group));
        }
        factions.push(FactionArchetypeDef {
            key: f.key.clone().into_boxed_str(),
            name: loc_key(intern, &f.name, &ctx, errors),
            group: f.group,
        });
    }
    let mut laws = Vec::new();
    let mut law_seen = BTreeSet::new();
    for (i, l) in raw.laws.iter().enumerate() {
        let ctx = format!("{}: laws[{i}] {:?}", path.display(), l.key);
        if l.key.is_empty() || !law_seen.insert(l.key.clone()) {
            errors.push(format!("{ctx}: key is empty or duplicated"));
        }
        if !(2..=4).contains(&l.stances.len()) {
            errors.push(format!(
                "{ctx}: law must have 2..=4 stances, found {}",
                l.stances.len()
            ));
        }
        laws.push(LawDefCompiled {
            key: l.key.clone().into_boxed_str(),
            name: loc_key(intern, &l.name, &ctx, errors),
            stances: compile_named_list(&l.stances, intern, &format!("{ctx}.stances"), errors),
        });
    }
    let loc_keys = referenced_loc_keys(raw);
    CompiledPack {
        kind: PackKind::Politics,
        id: PackId(raw.id.clone().into_boxed_str()),
        version: raw.version,
        schema: raw.schema,
        loc_keys,
        world: None,
        policies: Vec::new(),
        events: Vec::new(),
        decisions: Vec::new(),
        econ: None,
        politics: Some(PoliticsDef {
            ideologies,
            subideologies,
            factions,
            laws,
        }),
        blocs: Vec::new(),
        tech: None,
    }
}

fn compile_blocs(
    raw: &RawFile,
    path: &Path,
    lookup: &WorldLookup,
    intern: &BTreeMap<String, LocKey>,
    errors: &mut Vec<String>,
) -> CompiledPack {
    let mut blocs = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, b) in raw.blocs.iter().enumerate() {
        let ctx = format!("{}: blocs[{i}] {:?}", path.display(), b.key);
        if b.key.is_empty() || !seen.insert(b.key.clone()) {
            errors.push(format!("{ctx}: key is empty or duplicated"));
        }
        let leader = b
            .leader
            .as_ref()
            .map(|tag| resolve_tag(lookup, tag, &ctx, errors));
        let mut members = Vec::new();
        for tag in &b.members {
            let id = resolve_tag(lookup, tag, &ctx, errors);
            if !members.contains(&id) {
                members.push(id);
            }
        }
        members.sort_by_key(|t| t.0);
        if members.is_empty() && !b.regional {
            errors.push(format!("{ctx}: non-regional bloc needs members"));
        }
        blocs.push(BlocDef {
            key: b.key.clone().into_boxed_str(),
            name: loc_key(intern, &b.name, &ctx, errors),
            leader,
            members,
            regional: b.regional,
        });
    }
    let loc_keys = referenced_loc_keys(raw);
    CompiledPack {
        kind: PackKind::Blocs,
        id: PackId(raw.id.clone().into_boxed_str()),
        version: raw.version,
        schema: raw.schema,
        loc_keys,
        world: None,
        policies: Vec::new(),
        events: Vec::new(),
        decisions: Vec::new(),
        econ: None,
        politics: None,
        blocs,
        tech: None,
    }
}

fn compile_tech(
    raw: &RawFile,
    path: &Path,
    lookup: &WorldLookup,
    intern: &BTreeMap<String, LocKey>,
    errors: &mut Vec<String>,
    files: &[(PathBuf, RawFile)],
) -> CompiledPack {
    let equipment_keys: BTreeSet<String> = raw.equipment.iter().map(|e| e.key.clone()).collect();
    let building_keys: BTreeSet<String> = files
        .iter()
        .flat_map(|(_, f)| f.buildings.iter().map(|b| b.key.clone()))
        .collect();
    let law_keys: BTreeSet<String> = files
        .iter()
        .flat_map(|(_, f)| f.laws.iter().map(|l| l.key.clone()))
        .collect();
    let policy_keys: BTreeSet<String> = files
        .iter()
        .flat_map(|(_, f)| f.policies.iter().map(|p| p.id.clone()))
        .collect();

    let tech_ids: BTreeSet<u16> = raw.techs.iter().map(|t| t.id).collect();
    if tech_ids.len() != raw.techs.len() {
        errors.push(format!("{}: duplicate tech id", path.display()));
    }
    let mut techs = Vec::new();
    let mut tech_keys = BTreeSet::new();
    for (i, t) in raw.techs.iter().enumerate() {
        let ctx = format!("{}: techs[{i}] {:?}", path.display(), t.key);
        if t.id == 0 {
            errors.push(format!("{ctx}: tech id 0 is reserved"));
        }
        if t.key.is_empty() || !tech_keys.insert(t.key.clone()) {
            errors.push(format!("{ctx}: key is empty or duplicated"));
        }
        if t.category.is_empty() {
            errors.push(format!("{ctx}: category is empty"));
        }
        if t.era > 9 {
            errors.push(format!("{ctx}: era {} out of range 0..=9", t.era));
        }
        if !(1990..=2100).contains(&t.year) {
            errors.push(format!("{ctx}: year {} out of range 1990..=2100", t.year));
        }
        if !(1..=3_650).contains(&t.slot_days) {
            errors.push(format!(
                "{ctx}: slot_days {} out of range 1..=3650",
                t.slot_days
            ));
        }
        let mut requires = t.requires.clone();
        requires.sort_unstable();
        requires.dedup();
        for req in &requires {
            if !tech_ids.contains(req) {
                errors.push(format!("{ctx}: requires unknown tech id {req}"));
            }
            if *req == t.id {
                errors.push(format!("{ctx}: tech requires itself"));
            }
        }
        let mut unlocks = Vec::new();
        for u in &t.unlocks {
            let kind = match u.kind.as_str() {
                "equipment" => 0u8,
                "building" => 1,
                "law" => 2,
                "policy" => 3,
                "modifier" => 4,
                other => {
                    errors.push(format!("{ctx}: unknown unlock kind {other:?}"));
                    4
                }
            };
            let known = match kind {
                0 => equipment_keys.contains(&u.key),
                1 => building_keys.contains(&u.key),
                2 => law_keys.contains(&u.key),
                3 => policy_keys.contains(&u.key),
                4 => lookup.modifiers.contains_key(&u.key),
                _ => false,
            };
            if !known {
                errors.push(format!(
                    "{ctx}: unlock {:?} key {:?} does not resolve",
                    u.kind, u.key
                ));
            }
            unlocks.push(UnlockDef {
                kind,
                key: u.key.clone().into_boxed_str(),
            });
        }
        techs.push(TechDef {
            id: t.id,
            key: t.key.clone().into_boxed_str(),
            title: loc_key(intern, &t.title, &ctx, errors),
            category: t.category.clone().into_boxed_str(),
            era: t.era,
            year: t.year,
            slot_days: t.slot_days,
            requires,
            unlocks,
        });
    }
    // Tech prerequisite DAG acyclicity (Kahn over raw ids).
    let mut indegree: BTreeMap<u16, usize> = BTreeMap::new();
    let mut adj: BTreeMap<u16, Vec<u16>> = BTreeMap::new();
    for t in &raw.techs {
        indegree.entry(t.id).or_insert(0);
        for req in &t.requires {
            if tech_ids.contains(req) {
                adj.entry(*req).or_default().push(t.id);
                *indegree.entry(t.id).or_insert(0) += 1;
            }
        }
    }
    let mut queue: Vec<u16> = indegree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut visited = 0usize;
    let mut qh = 0;
    while qh < queue.len() {
        let id = queue[qh];
        qh += 1;
        visited += 1;
        if let Some(nexts) = adj.get(&id) {
            for n in nexts {
                let d = indegree.get_mut(n).unwrap();
                *d -= 1;
                if *d == 0 {
                    queue.push(*n);
                }
            }
        }
    }
    if visited != indegree.len() {
        errors.push(format!(
            "{}: tech prerequisite graph has a cycle",
            path.display()
        ));
    }

    let mut equipment = Vec::new();
    let mut eq_seen = BTreeSet::new();
    for (i, e) in raw.equipment.iter().enumerate() {
        let ctx = format!("{}: equipment[{i}] {:?}", path.display(), e.key);
        if e.key.is_empty() || !eq_seen.insert(e.key.clone()) {
            errors.push(format!("{ctx}: key is empty or duplicated"));
        }
        if e.class.is_empty() {
            errors.push(format!("{ctx}: class is empty"));
        }
        for (name, v) in [
            ("firepower", e.firepower),
            ("protection", e.protection),
            ("mobility", e.mobility),
        ] {
            if !(0..=1_000).contains(&v) {
                errors.push(format!("{ctx}: {name} {v} out of range 0..=1000"));
            }
        }
        let mut variants = Vec::new();
        let mut var_seen = BTreeSet::new();
        for (vi, v) in e.variants.iter().enumerate() {
            let vctx = format!("{ctx}.variants[{vi}] {:?}", v.key);
            if v.key.is_empty() || !var_seen.insert(v.key.clone()) {
                errors.push(format!("{vctx}: key is empty or duplicated"));
            }
            for (name, val) in [
                ("firepower_bonus", v.firepower_bonus),
                ("protection_bonus", v.protection_bonus),
                ("mobility_bonus", v.mobility_bonus),
            ] {
                if !(-500..=500).contains(&val) {
                    errors.push(format!("{vctx}: {name} {val} out of range -500..=500"));
                }
            }
            variants.push(VariantDef {
                key: v.key.clone().into_boxed_str(),
                title: loc_key(intern, &v.title, &vctx, errors),
                firepower_bonus: v.firepower_bonus,
                protection_bonus: v.protection_bonus,
                mobility_bonus: v.mobility_bonus,
            });
        }
        equipment.push(EquipmentDef {
            key: e.key.clone().into_boxed_str(),
            title: loc_key(intern, &e.title, &ctx, errors),
            class: e.class.clone().into_boxed_str(),
            firepower: e.firepower,
            protection: e.protection,
            mobility: e.mobility,
            variants,
        });
    }
    let mut doctrines = Vec::new();
    let mut doc_seen = BTreeSet::new();
    for (i, d) in raw.doctrines.iter().enumerate() {
        let ctx = format!("{}: doctrines[{i}] {:?}", path.display(), d.key);
        if d.key.is_empty() || !doc_seen.insert(d.key.clone()) {
            errors.push(format!("{ctx}: key is empty or duplicated"));
        }
        if d.axis > 2 {
            errors.push(format!("{ctx}: axis {} out of range 0..=2", d.axis));
        }
        if d.option > 2 {
            errors.push(format!("{ctx}: option {} out of range 0..=2", d.option));
        }
        if d.required_xp < 0 || d.required_xp > 1_000 {
            errors.push(format!(
                "{ctx}: required_xp {} out of range 0..=1000",
                d.required_xp
            ));
        }
        doctrines.push(DoctrineDef {
            key: d.key.clone().into_boxed_str(),
            title: loc_key(intern, &d.title, &ctx, errors),
            axis: d.axis,
            option: d.option,
            required_xp: d.required_xp,
        });
    }
    let mut training = Vec::new();
    let mut train_seen = BTreeSet::new();
    for (i, t) in raw.training_levels.iter().enumerate() {
        let ctx = format!("{}: training_levels[{i}] {:?}", path.display(), t.key);
        if t.key.is_empty() || !train_seen.insert(t.key.clone()) {
            errors.push(format!("{ctx}: key is empty or duplicated"));
        }
        if t.level > 3 {
            errors.push(format!("{ctx}: level {} out of range 0..=3", t.level));
        }
        if t.xp_per_month < 0 || t.xp_per_month > 1_000 {
            errors.push(format!(
                "{ctx}: xp_per_month {} out of range 0..=1000",
                t.xp_per_month
            ));
        }
        training.push(TrainingDef {
            key: t.key.clone().into_boxed_str(),
            title: loc_key(intern, &t.title, &ctx, errors),
            level: t.level,
            xp_per_month: t.xp_per_month,
        });
    }
    let loc_keys = referenced_loc_keys(raw);
    CompiledPack {
        kind: PackKind::Tech,
        id: PackId(raw.id.clone().into_boxed_str()),
        version: raw.version,
        schema: raw.schema,
        loc_keys,
        world: None,
        policies: Vec::new(),
        events: Vec::new(),
        decisions: Vec::new(),
        econ: None,
        politics: None,
        blocs: Vec::new(),
        tech: Some(TechPackDef {
            techs,
            equipment,
            doctrines,
            training,
        }),
    }
}

fn referenced_loc_keys(raw: &RawFile) -> Vec<String> {
    let set: BTreeSet<String> = collect_file_loc_refs(raw).into_iter().collect();
    set.into_iter().collect()
}

/// Compile and validate every TOML pack under `root` (with `root/loc/en.json` + `es.json`).
pub fn compile_dir(root: &Path) -> Result<CompiledContent, Vec<String>> {
    if !root.is_dir() {
        return Err(vec![format!(
            "{}: pack directory not found",
            root.display()
        )]);
    }
    let mut tomls = Vec::new();
    collect_toml(root, &mut tomls).map_err(|e| vec![e])?;
    if tomls.is_empty() {
        return Ok(CompiledContent {
            packs: Vec::new(),
            manifests: PackSet::default(),
            locales: BTreeMap::new(),
            loc_keys: Vec::new(),
        });
    }
    let mut errors = Vec::new();
    let mut files: Vec<(PathBuf, RawFile)> = Vec::new();
    let mut seen_ids = BTreeSet::new();
    for path in &tomls {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                errors.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        let raw: RawFile = match toml::from_str(&text) {
            Ok(r) => r,
            Err(e) => {
                errors.push(format!("{}: TOML schema error: {e}", path.display()));
                continue;
            }
        };
        if raw.schema != SUPPORTED_SCHEMA {
            errors.push(format!(
                "{}: unsupported schema {} (expected {SUPPORTED_SCHEMA})",
                path.display(),
                raw.schema
            ));
        }
        if raw.version == 0 {
            errors.push(format!("{}: version must be >= 1", path.display()));
        }
        if raw.id.is_empty() {
            errors.push(format!("{}: pack id is empty", path.display()));
        }
        if !seen_ids.insert(raw.id.clone()) {
            errors.push(format!(
                "{}: duplicate pack id {:?}",
                path.display(),
                raw.id
            ));
        }
        let Some(kind) = PackKind::parse(&raw.kind) else {
            errors.push(format!(
                "{}: unknown pack kind {:?} (expected world|policy|history)",
                path.display(),
                raw.kind
            ));
            continue;
        };
        let has_world = !raw.countries.is_empty()
            || !raw.flags.is_empty()
            || !raw.modifiers.is_empty()
            || !raw.states.is_empty();
        let has_policy = !raw.policies.is_empty() || !raw.decisions.is_empty();
        let has_history = !raw.events.is_empty();
        let has_econ = !raw.commodities.is_empty() || !raw.buildings.is_empty();
        let has_politics = !raw.ideologies.is_empty()
            || !raw.subideologies.is_empty()
            || !raw.factions.is_empty()
            || !raw.laws.is_empty();
        let has_blocs = !raw.blocs.is_empty();
        let has_tech = !raw.techs.is_empty()
            || !raw.equipment.is_empty()
            || !raw.doctrines.is_empty()
            || !raw.training_levels.is_empty();
        let kind_count = u8::from(has_world)
            + u8::from(has_policy)
            + u8::from(has_history)
            + u8::from(has_econ)
            + u8::from(has_politics)
            + u8::from(has_blocs)
            + u8::from(has_tech);
        if kind_count != 1 {
            errors.push(format!(
                "{}: pack must contain exactly one kind's tables (found {kind_count})",
                path.display()
            ));
        }
        let matches = match kind {
            PackKind::World => has_world && kind_count == 1,
            PackKind::Policy => has_policy && kind_count == 1,
            PackKind::History => has_history && kind_count == 1,
            PackKind::Econ => has_econ && kind_count == 1,
            PackKind::Politics => has_politics && kind_count == 1,
            PackKind::Blocs => has_blocs && kind_count == 1,
            PackKind::Tech => has_tech && kind_count == 1,
        };
        if !matches {
            errors.push(format!(
                "{}: pack kind {:?} does not match its tables",
                path.display(),
                raw.kind
            ));
        }
        files.push((path.clone(), raw));
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let locales = match load_locales(root, &mut errors) {
        Some(l) => l,
        None => return Err(errors),
    };

    let (mut world_def, lookup, _declared) = build_world_lookup(&files, &mut errors);
    if errors.is_empty() && world_def.is_none() {
        errors.push("content requires one world pack (kind = \"world\")".into());
    }

    // Intern referenced loc keys and verify every key resolves in both locales.
    let mut key_set: BTreeSet<String> = BTreeSet::new();
    for (_, raw) in &files {
        for k in collect_file_loc_refs(raw) {
            key_set.insert(k);
        }
    }
    let mut intern: BTreeMap<String, LocKey> = BTreeMap::new();
    let mut loc_keys = Vec::with_capacity(key_set.len());
    for (i, key) in key_set.into_iter().enumerate() {
        if !key.starts_with("loc:") {
            errors.push(format!(
                "loc reference {key:?} must start with loc: (no inline prose in packs)"
            ));
            continue;
        }
        let domain_key = &key["loc:".len()..];
        for (locale, cat) in &locales {
            if !cat.contains_key(domain_key) {
                errors.push(format!(
                    "loc[{locale}]: missing key {domain_key:?} referenced as {key:?} by a pack"
                ));
            }
        }
        intern.insert(key.clone(), LocKey(i as u32 + 1));
        loc_keys.push(key);
    }
    // Assign interned keys to world country names (deferred until interning was built).
    if let (Some(w), Some((_, raw_world))) = (
        world_def.as_mut(),
        files.iter().find(|(_, f)| f.kind == "world"),
    ) {
        for c in &mut w.countries {
            if let Some(rc) = raw_world
                .countries
                .iter()
                .find(|rc| rc.tag.as_bytes() == c.tag.as_slice())
            {
                if let Some(k) = intern.get(&rc.name) {
                    c.name = *k;
                }
            }
        }
    }

    if let (Some(w), Some((world_path, raw_world))) = (
        world_def.as_mut(),
        files.iter().find(|(_, f)| f.kind == "world"),
    ) {
        let mut seen_state_ids = BTreeSet::new();
        for (i, st) in raw_world.states.iter().enumerate() {
            let ctx = format!("{}: states[{i}] id {}", world_path.display(), st.id);
            if !seen_state_ids.insert(st.id) {
                errors.push(format!("{ctx}: duplicate state id"));
            }
            let owner = match lookup.tags.get(&st.tag) {
                Some(t) => *t,
                None => {
                    errors.push(format!("{ctx}: unknown owner tag {:?}", st.tag));
                    continue;
                }
            };
            if st.terrain > 4 {
                errors.push(format!("{ctx}: terrain {} out of range 0..=4", st.terrain));
            }
            if st.gdp_share_micro < 0 {
                errors.push(format!("{ctx}: gdp_share_micro must be >= 0"));
            }
            w.states.push(StateDef {
                id: st.id,
                owner,
                region: st.region,
                terrain: st.terrain,
                gdp_share_micro: st.gdp_share_micro,
                population: st.population,
            });
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }
    let (_, raw_world) = files
        .iter()
        .find(|(_, f)| f.kind == "world")
        .expect("world pack validated above");
    let mut packs = Vec::new();
    let loc_hash = locale_hash(&locales);
    let mut manifests = Vec::new();
    let mut event_keys = BTreeSet::new();
    let world_pack = CompiledPack {
        kind: PackKind::World,
        id: PackId(raw_world.id.clone().into_boxed_str()),
        version: raw_world.version,
        schema: SUPPORTED_SCHEMA,
        loc_keys: referenced_loc_keys(raw_world),
        world: world_def.take(),
        policies: Vec::new(),
        events: Vec::new(),
        decisions: Vec::new(),
        econ: None,
        politics: None,
        blocs: Vec::new(),
        tech: None,
    };
    manifests.push(world_pack.manifest(loc_hash));
    packs.push(world_pack);
    for (path, raw) in &files {
        match PackKind::parse(&raw.kind) {
            Some(PackKind::World) => {}
            Some(PackKind::Policy) => {
                let pack = compile_policies(raw, path, &lookup, &intern, &mut errors);
                manifests.push(pack.manifest(loc_hash));
                packs.push(pack);
            }
            Some(PackKind::History) => {
                let pack =
                    compile_events(raw, path, &lookup, &intern, &mut event_keys, &mut errors);
                manifests.push(pack.manifest(loc_hash));
                packs.push(pack);
            }
            Some(PackKind::Econ) => {
                let pack = compile_econ(raw, path, &intern, &mut errors);
                manifests.push(pack.manifest(loc_hash));
                packs.push(pack);
            }
            Some(PackKind::Politics) => {
                let pack = compile_politics_pack(raw, path, &intern, &mut errors);
                manifests.push(pack.manifest(loc_hash));
                packs.push(pack);
            }
            Some(PackKind::Blocs) => {
                let pack = compile_blocs(raw, path, &lookup, &intern, &mut errors);
                manifests.push(pack.manifest(loc_hash));
                packs.push(pack);
            }
            Some(PackKind::Tech) => {
                let pack = compile_tech(raw, path, &lookup, &intern, &mut errors, &files);
                manifests.push(pack.manifest(loc_hash));
                packs.push(pack);
            }
            None => {}
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    packs.sort_by(|a, b| a.id.cmp(&b.id));
    let manifests = PackSet::new(manifests);
    Ok(CompiledContent {
        packs,
        manifests,
        locales,
        loc_keys,
    })
}

/// Write the compiled packs + pinned packset manifest to `out_dir`.
pub fn build_dir(
    root: &Path,
    out_dir: &Path,
) -> Result<(CompiledContent, Vec<PathBuf>), Vec<String>> {
    let content = compile_dir(root)?;
    fs::create_dir_all(out_dir).map_err(|e| vec![format!("{}: {e}", out_dir.display())])?;
    let mut written = Vec::new();
    for pack in &content.packs {
        let file = out_dir.join(format!("{}.rlpack", pack.id.0));
        fs::write(&file, pack.canonical_bytes())
            .map_err(|e| vec![format!("{}: {e}", file.display())])?;
        written.push(file);
    }
    let mut manifest_rows = Vec::new();
    for m in content.manifests.manifests() {
        manifest_rows.push(serde_json::json!({
            "id": m.id.0,
            "version": m.version,
            "schema": m.schema,
            "ruleVersion": m.rule_version,
            "contentHash": crate::compiled::hex32(&m.content_hash),
            "locHash": crate::compiled::hex32(&m.loc_hash),
            "manifestHash": crate::compiled::hex32(&m.manifest_hash()),
            "bytes": m.modules.iter().map(|x| x.bytes).sum::<u32>(),
        }));
    }
    let packset = serde_json::json!({
        "schema": 1,
        "packHash": crate::compiled::hex32(&content.pack_hash()),
        "packs": manifest_rows,
    });
    let manifest_file = out_dir.join("packset.json");
    fs::write(
        &manifest_file,
        format!("{}\n", serde_json::to_string_pretty(&packset).unwrap()),
    )
    .map_err(|e| vec![format!("{}: {e}", manifest_file.display())])?;
    written.push(manifest_file);
    Ok((content, written))
}

/// Convenience for tests/fixtures: locate the repository-content directory relative to a crate.
pub fn repo_content_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("content")
}
