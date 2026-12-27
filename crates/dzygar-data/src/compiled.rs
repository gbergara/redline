//! Compiled content IR and its canonical on-disk bytes. Everything here is deterministic:
//! ordered vectors, explicit little-endian encodings and blake3 hashes over the same bytes the
//! compiler ships.

use std::collections::BTreeMap;

use blake3::Hasher;

use crate::cond::{Cond, TagId};
use crate::effect::Effect;
use crate::pack::{LocKey, PackId, PackManifest, PackSet};

/// Compiler-facing rule semantic version embedded in every manifest.
pub const PACK_RULE_VERSION: u16 = 1;
/// Canonical pack magic for compiled `.rlpack` files.
pub const RLPACK_MAGIC: [u8; 4] = *b"RLPK";
/// Hard caps enforced by the compiler (termination / cost budgets, paper §11).
pub const MAX_EFFECTS_PER_LIST: usize = 16;
pub const MAX_CHOICES_PER_EVENT: usize = 8;
pub const MAX_MTTH_MODIFIERS: usize = 8;
pub const MAX_TAGS_PER_EVENT: usize = 8;

/// Pack family.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum PackKind {
    World = 0,
    Policy = 1,
    History = 2,
}

impl PackKind {
    pub const fn key(self) -> &'static str {
        match self {
            Self::World => "world",
            Self::Policy => "policy",
            Self::History => "history",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "world" => Some(Self::World),
            "policy" => Some(Self::Policy),
            "history" => Some(Self::History),
            _ => None,
        }
    }
}

/// One country row of the world reference table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountryDef {
    pub tag: [u8; 3],
    pub name: LocKey,
    pub rank: u8,
    pub p5: bool,
    pub nato_founder: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlagDef {
    pub id: u16,
    pub key: Box<str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModifierDef {
    pub id: u16,
    pub key: Box<str>,
}

/// Compiled world reference table (`core.world`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldDef {
    pub countries: Vec<CountryDef>,
    pub flags: Vec<FlagDef>,
    pub modifiers: Vec<ModifierDef>,
}

/// One node of a compiled policy-program DAG.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledPolicy {
    /// 1-based id in compile order.
    pub id: u16,
    pub key: Box<str>,
    pub title: LocKey,
    pub description: LocKey,
    pub cost_pp: i32,
    pub duration_days: u32,
    /// Prerequisite node ids (1-based), sorted ascending.
    pub requires: Vec<u16>,
    pub gate: Cond,
    pub effects: Vec<Effect>,
    /// Move/priority hint used by the L0 beam (`requires.len()` derived at compile time).
    pub tier: u8,
}

/// One conditional MTTH multiplier on a compiled history card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledMtthMod {
    pub cond: Cond,
    pub factor_bps: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledChoice {
    pub key: Box<str>,
    pub title: LocKey,
    pub ai_weight: u32,
    pub effects: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledAlt {
    pub title: LocKey,
    pub effects: Vec<Effect>,
}

/// Compiled dynamic-history card (`core.history`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledEvent {
    pub id: u32,
    pub key: Box<str>,
    pub title: LocKey,
    pub summary: LocKey,
    pub tags: Vec<Box<str>>,
    pub earliest_tick: u64,
    pub latest_tick: u64,
    pub weekly: bool,
    pub base_mtth_days: u32,
    pub min_mtth_days: u32,
    pub max_mtth_days: u32,
    pub prereqs: Cond,
    pub mtth_modifiers: Vec<CompiledMtthMod>,
    pub choices: Vec<CompiledChoice>,
    pub alt: Option<CompiledAlt>,
    /// Signal keys extracted from prerequisites and MTTH modifiers, sorted + deduped.
    pub signal_keys: Vec<u32>,
}

/// One compiled pack: closed IR, no strings interpreted at runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledPack {
    pub kind: PackKind,
    pub id: PackId,
    pub version: u16,
    pub schema: u16,
    /// Loc keys referenced by this pack, resolved against the shipped locale catalogs.
    pub loc_keys: Vec<String>,
    pub world: Option<WorldDef>,
    pub policies: Vec<CompiledPolicy>,
    pub events: Vec<CompiledEvent>,
}

impl CompiledPack {
    /// Canonical bytes (little-endian, length-prefixed, ordered). Also the payload stored in
    /// `packs/<id>.rlpack`.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&RLPACK_MAGIC);
        put_u16(&mut out, self.schema);
        put_u16(&mut out, self.version);
        out.push(self.kind as u8);
        put_str(&mut out, &self.id.0);
        put_u32(&mut out, self.loc_keys.len() as u32);
        for key in &self.loc_keys {
            put_str(&mut out, key);
        }
        if let Some(world) = &self.world {
            put_u32(&mut out, world.countries.len() as u32);
            for c in &world.countries {
                out.extend_from_slice(&c.tag);
                put_u32(&mut out, c.name.0);
                out.push(c.rank);
                out.push(u8::from(c.p5));
                out.push(u8::from(c.nato_founder));
            }
            put_u32(&mut out, world.flags.len() as u32);
            for f in &world.flags {
                put_u16(&mut out, f.id);
                put_str(&mut out, &f.key);
            }
            put_u32(&mut out, world.modifiers.len() as u32);
            for m in &world.modifiers {
                put_u16(&mut out, m.id);
                put_str(&mut out, &m.key);
            }
        }
        put_u32(&mut out, self.policies.len() as u32);
        for p in &self.policies {
            put_u16(&mut out, p.id);
            put_str(&mut out, &p.key);
            put_u32(&mut out, p.title.0);
            put_u32(&mut out, p.description.0);
            put_i32(&mut out, p.cost_pp);
            put_u32(&mut out, p.duration_days);
            put_u32(&mut out, p.requires.len() as u32);
            for req in &p.requires {
                put_u16(&mut out, *req);
            }
            put_cond(&mut out, &p.gate);
            put_effects(&mut out, &p.effects);
            out.push(p.tier);
        }
        put_u32(&mut out, self.events.len() as u32);
        for e in &self.events {
            put_u32(&mut out, e.id);
            put_str(&mut out, &e.key);
            put_u32(&mut out, e.title.0);
            put_u32(&mut out, e.summary.0);
            put_u32(&mut out, e.tags.len() as u32);
            for t in &e.tags {
                put_str(&mut out, t);
            }
            put_u64(&mut out, e.earliest_tick);
            put_u64(&mut out, e.latest_tick);
            out.push(u8::from(e.weekly));
            put_u32(&mut out, e.base_mtth_days);
            put_u32(&mut out, e.min_mtth_days);
            put_u32(&mut out, e.max_mtth_days);
            put_cond(&mut out, &e.prereqs);
            put_u32(&mut out, e.mtth_modifiers.len() as u32);
            for m in &e.mtth_modifiers {
                put_cond(&mut out, &m.cond);
                put_i32(&mut out, m.factor_bps);
            }
            put_u32(&mut out, e.choices.len() as u32);
            for c in &e.choices {
                put_str(&mut out, &c.key);
                put_u32(&mut out, c.title.0);
                put_u32(&mut out, c.ai_weight);
                put_effects(&mut out, &c.effects);
            }
            match &e.alt {
                Some(alt) => {
                    out.push(1);
                    put_u32(&mut out, alt.title.0);
                    put_effects(&mut out, &alt.effects);
                }
                None => out.push(0),
            }
            put_u32(&mut out, e.signal_keys.len() as u32);
            for k in &e.signal_keys {
                put_u32(&mut out, *k);
            }
        }
        out
    }

    pub fn content_hash(&self) -> [u8; 32] {
        *blake3::hash(&self.canonical_bytes()).as_bytes()
    }

    /// Build this pack's manifest entry with the supplied locale hash.
    pub fn manifest(&self, loc_hash: [u8; 32]) -> PackManifest {
        let bytes = self.canonical_bytes();
        let hash = *blake3::hash(&bytes).as_bytes();
        PackManifest {
            id: self.id.clone(),
            version: self.version,
            schema: self.schema,
            rule_version: PACK_RULE_VERSION,
            content_hash: hash,
            modules: vec![crate::pack::ModuleRef {
                name: self.kind as u16 + 1,
                schema: self.schema,
                bytes: bytes.len() as u32,
                hash,
            }]
            .into_boxed_slice(),
            loc_hash,
        }
    }
}

/// The complete compiled content directory: packs, locale catalogs and their pinned set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledContent {
    pub packs: Vec<CompiledPack>,
    pub manifests: PackSet,
    /// locale code ("en", "es") → key → text.
    pub locales: BTreeMap<String, BTreeMap<String, String>>,
    /// Interned localisation keys referenced by the packs (`LocKey(n)` → `keys[n-1]`).
    pub loc_keys: Vec<String>,
}

impl CompiledContent {
    pub fn pack_hash(&self) -> [u8; 32] {
        self.packset_hash()
    }

    pub fn pack_hash_hex(&self) -> String {
        hex32(&self.pack_hash())
    }

    pub fn packset_hash(&self) -> [u8; 32] {
        self.manifests.pack_hash()
    }

    pub fn world(&self) -> Option<&WorldDef> {
        self.packs
            .iter()
            .find(|p| p.kind == PackKind::World)
            .and_then(|p| p.world.as_ref())
    }

    pub fn policies(&self) -> Option<&CompiledPack> {
        self.packs.iter().find(|p| p.kind == PackKind::Policy)
    }

    pub fn history(&self) -> Option<&CompiledPack> {
        self.packs.iter().find(|p| p.kind == PackKind::History)
    }

    pub fn tag_id(&self, tag: &str) -> Option<TagId> {
        let world = self.world()?;
        world
            .countries
            .iter()
            .position(|c| c.tag.as_slice() == tag.as_bytes())
            .map(|i| TagId(i as u16 + 1))
    }

    pub fn flag_id(&self, key: &str) -> Option<u16> {
        self.world()?
            .flags
            .iter()
            .find(|f| f.key.as_ref() == key)
            .map(|f| f.id)
    }

    pub fn modifier_id(&self, key: &str) -> Option<u16> {
        self.world()?
            .modifiers
            .iter()
            .find(|m| m.key.as_ref() == key)
            .map(|m| m.id)
    }
}

/// Extract a stable numeric signal key from a predicate. Leaves are buckets the runtime can
/// index without walking the catalog.
pub fn signal_key_leaf(cond: &Cond) -> Option<u32> {
    match cond {
        Cond::Flag { country, flag } => {
            Some((1u32 << 28) | ((country.0 as u32) << 12) | u32::from(*flag))
        }
        Cond::CountryStabilityGte { country, .. } => Some((2u32 << 28) | u32::from(country.0)),
        Cond::WorldTensionBetween { .. } => Some(3u32 << 28),
        Cond::HasPosture { country, posture } => {
            Some((4u32 << 28) | ((country.0 as u32) << 8) | u32::from(*posture))
        }
        Cond::Always | Cond::Not(_) | Cond::All(_) | Cond::Any(_) => None,
    }
}

/// Walk a predicate tree and collect every extractable signal key, sorted and de-duplicated.
pub fn collect_signal_keys(cond: &Cond, out: &mut Vec<u32>) {
    match cond {
        Cond::Not(inner) => collect_signal_keys(inner, out),
        Cond::All(items) | Cond::Any(items) => {
            for c in items.iter() {
                collect_signal_keys(c, out);
            }
        }
        leaf => {
            if let Some(k) = signal_key_leaf(leaf) {
                out.push(k);
            }
        }
    }
}

/// Pretty hex of a 32-byte hash.
pub fn hex32(bytes: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_str(out: &mut Vec<u8>, s: &str) {
    put_u32(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

fn put_cond(out: &mut Vec<u8>, cond: &Cond) {
    match cond {
        Cond::Always => out.push(0),
        Cond::Flag { country, flag } => {
            out.push(1);
            put_u16(out, country.0);
            put_u16(out, *flag);
        }
        Cond::CountryStabilityGte { country, bps } => {
            out.push(2);
            put_u16(out, country.0);
            put_u16(out, *bps);
        }
        Cond::WorldTensionBetween { lo_bps, hi_bps } => {
            out.push(3);
            put_u16(out, *lo_bps);
            put_u16(out, *hi_bps);
        }
        Cond::HasPosture { country, posture } => {
            out.push(4);
            put_u16(out, country.0);
            out.push(*posture);
        }
        Cond::Not(inner) => {
            out.push(5);
            put_cond(out, inner);
        }
        Cond::All(items) => {
            out.push(6);
            put_u32(out, items.len() as u32);
            for c in items.iter() {
                put_cond(out, c);
            }
        }
        Cond::Any(items) => {
            out.push(7);
            put_u32(out, items.len() as u32);
            for c in items.iter() {
                put_cond(out, c);
            }
        }
    }
}

fn put_effects(out: &mut Vec<u8>, effects: &[Effect]) {
    put_u32(out, effects.len() as u32);
    for e in effects {
        match e {
            Effect::AddTreasury { country, cents } => {
                out.push(0);
                put_u16(out, country.0);
                out.extend_from_slice(&cents.to_le_bytes());
            }
            Effect::ChangeTax {
                country,
                tax,
                delta_bps,
            } => {
                out.push(1);
                put_u16(out, country.0);
                out.push(match tax {
                    crate::effect::TaxKind::Corporate => 0,
                    crate::effect::TaxKind::Personal => 1,
                });
                out.extend_from_slice(&delta_bps.to_le_bytes());
            }
            Effect::AddInfluence {
                from,
                to,
                delta_bps,
            } => {
                out.push(2);
                put_u16(out, from.0);
                put_u16(out, to.0);
                put_i32(out, *delta_bps);
            }
            Effect::AddStability { country, delta_bps } => {
                out.push(3);
                put_u16(out, country.0);
                put_i32(out, *delta_bps);
            }
            Effect::AddWarSupport { country, delta_bps } => {
                out.push(4);
                put_u16(out, country.0);
                put_i32(out, *delta_bps);
            }
            Effect::SetFlag { country, flag } => {
                out.push(5);
                put_u16(out, country.0);
                put_u16(out, *flag);
            }
            Effect::ApplyModifier {
                country,
                modifier,
                days,
            } => {
                out.push(6);
                put_u16(out, country.0);
                put_u16(out, *modifier);
                put_u16(out, *days);
            }
        }
    }
}

/// Deterministic locale hash over both shipped locales (sorted keys).
pub fn locale_hash(locales: &BTreeMap<String, BTreeMap<String, String>>) -> [u8; 32] {
    let mut h = Hasher::new();
    h.update(b"redline.loc.v1");
    h.update(&(locales.len() as u32).to_le_bytes());
    for (code, entries) in locales {
        h.update(&(code.len() as u32).to_le_bytes());
        h.update(code.as_bytes());
        h.update(&(entries.len() as u32).to_le_bytes());
        for (k, v) in entries {
            h.update(&(k.len() as u32).to_le_bytes());
            h.update(k.as_bytes());
            h.update(&(v.len() as u32).to_le_bytes());
            h.update(v.as_bytes());
        }
    }
    *h.finalize().as_bytes()
}
