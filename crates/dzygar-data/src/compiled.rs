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
    Econ = 3,
    Politics = 4,
    Blocs = 5,
    Tech = 6,
}

impl PackKind {
    pub const fn key(self) -> &'static str {
        match self {
            Self::World => "world",
            Self::Policy => "policy",
            Self::History => "history",
            Self::Econ => "econ",
            Self::Politics => "politics",
            Self::Blocs => "blocs",
            Self::Tech => "tech",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "world" => Some(Self::World),
            "policy" => Some(Self::Policy),
            "history" => Some(Self::History),
            "econ" => Some(Self::Econ),
            "politics" => Some(Self::Politics),
            "blocs" => Some(Self::Blocs),
            "tech" => Some(Self::Tech),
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

/// One map state row in the world pack (`id`, owner tag, region, terrain, weight).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateDef {
    pub id: u16,
    pub owner: TagId,
    pub region: u8,
    pub terrain: u8,
    pub gdp_share_micro: i64,
    pub population: u32,
}

/// Compiled world reference table (`core.world`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldDef {
    pub countries: Vec<CountryDef>,
    pub flags: Vec<FlagDef>,
    pub modifiers: Vec<ModifierDef>,
    pub states: Vec<StateDef>,
}

/// Authored/compiled named row shared by econ/politics tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedDef {
    pub key: Box<str>,
    pub name: LocKey,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommodityDef {
    pub key: Box<str>,
    pub name: LocKey,
    pub base_price_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildingDef {
    pub key: Box<str>,
    pub name: LocKey,
    pub cost_cents: i64,
    pub output_bps: i32,
    pub jobs_bps: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EconDef {
    pub commodities: Vec<CommodityDef>,
    pub buildings: Vec<BuildingDef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubideologyDef {
    pub key: Box<str>,
    pub name: LocKey,
    pub group: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactionArchetypeDef {
    pub key: Box<str>,
    pub name: LocKey,
    pub group: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawDefCompiled {
    pub key: Box<str>,
    pub name: LocKey,
    pub stances: Vec<NamedDef>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PoliticsDef {
    pub ideologies: Vec<NamedDef>,
    pub subideologies: Vec<SubideologyDef>,
    pub factions: Vec<FactionArchetypeDef>,
    pub laws: Vec<LawDefCompiled>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlocDef {
    pub key: Box<str>,
    pub name: LocKey,
    pub leader: Option<TagId>,
    pub members: Vec<TagId>,
    pub regional: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnlockDef {
    /// 0 equipment, 1 building, 2 law, 3 policy, 4 modifier.
    pub kind: u8,
    pub key: Box<str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TechDef {
    pub id: u16,
    pub key: Box<str>,
    pub title: LocKey,
    pub category: Box<str>,
    pub era: u8,
    pub year: i32,
    pub slot_days: u32,
    pub requires: Vec<u16>,
    pub unlocks: Vec<UnlockDef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantDef {
    pub key: Box<str>,
    pub title: LocKey,
    pub firepower_bonus: i16,
    pub protection_bonus: i16,
    pub mobility_bonus: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquipmentDef {
    pub key: Box<str>,
    pub title: LocKey,
    pub class: Box<str>,
    pub firepower: i16,
    pub protection: i16,
    pub mobility: i16,
    pub variants: Vec<VariantDef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoctrineDef {
    pub key: Box<str>,
    pub title: LocKey,
    pub axis: u8,
    pub option: u8,
    pub required_xp: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrainingDef {
    pub key: Box<str>,
    pub title: LocKey,
    pub level: u8,
    pub xp_per_month: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TechPackDef {
    pub techs: Vec<TechDef>,
    pub equipment: Vec<EquipmentDef>,
    pub doctrines: Vec<DoctrineDef>,
    pub training: Vec<TrainingDef>,
}

/// Compiled typed decision (`Kind = Policy` pack).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledDecision {
    pub id: u16,
    pub key: Box<str>,
    pub title: LocKey,
    pub summary: LocKey,
    pub major: Option<TagId>,
    pub cost_pp: i32,
    pub cooldown_days: u32,
    pub visible: Cond,
    pub effects: Vec<Effect>,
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
    /// Owning major country tag, or `None` for a global/procedural program.
    pub major: Option<TagId>,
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
    pub decisions: Vec<CompiledDecision>,
    pub econ: Option<EconDef>,
    pub politics: Option<PoliticsDef>,
    pub blocs: Vec<BlocDef>,
    pub tech: Option<TechPackDef>,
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
            put_u32(&mut out, world.states.len() as u32);
            for st in &world.states {
                put_u16(&mut out, st.id);
                put_u16(&mut out, st.owner.0);
                out.push(st.region);
                out.push(st.terrain);
                out.extend_from_slice(&st.gdp_share_micro.to_le_bytes());
                put_u32(&mut out, st.population);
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
            match p.major {
                Some(tag) => {
                    out.push(1);
                    put_u16(&mut out, tag.0);
                }
                None => out.push(0),
            }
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
        // Decisions.
        put_u32(&mut out, self.decisions.len() as u32);
        for d in &self.decisions {
            put_u16(&mut out, d.id);
            put_str(&mut out, &d.key);
            put_u32(&mut out, d.title.0);
            put_u32(&mut out, d.summary.0);
            match d.major {
                Some(tag) => {
                    out.push(1);
                    put_u16(&mut out, tag.0);
                }
                None => out.push(0),
            }
            put_i32(&mut out, d.cost_pp);
            put_u32(&mut out, d.cooldown_days);
            put_cond(&mut out, &d.visible);
            put_effects(&mut out, &d.effects);
        }
        // Econ tables.
        match &self.econ {
            Some(econ) => {
                out.push(1);
                put_u32(&mut out, econ.commodities.len() as u32);
                for c in &econ.commodities {
                    put_str(&mut out, &c.key);
                    put_u32(&mut out, c.name.0);
                    out.extend_from_slice(&c.base_price_cents.to_le_bytes());
                }
                put_u32(&mut out, econ.buildings.len() as u32);
                for b in &econ.buildings {
                    put_str(&mut out, &b.key);
                    put_u32(&mut out, b.name.0);
                    out.extend_from_slice(&b.cost_cents.to_le_bytes());
                    put_i32(&mut out, b.output_bps);
                    put_i32(&mut out, b.jobs_bps);
                }
            }
            None => out.push(0),
        }
        // Politics tables.
        match &self.politics {
            Some(pol) => {
                out.push(1);
                put_named_list(&mut out, &pol.ideologies);
                put_u32(&mut out, pol.subideologies.len() as u32);
                for sd in &pol.subideologies {
                    put_str(&mut out, &sd.key);
                    put_u32(&mut out, sd.name.0);
                    out.push(sd.group);
                }
                put_u32(&mut out, pol.factions.len() as u32);
                for f in &pol.factions {
                    put_str(&mut out, &f.key);
                    put_u32(&mut out, f.name.0);
                    out.push(f.group);
                }
                put_u32(&mut out, pol.laws.len() as u32);
                for l in &pol.laws {
                    put_str(&mut out, &l.key);
                    put_u32(&mut out, l.name.0);
                    put_named_list(&mut out, &l.stances);
                }
            }
            None => out.push(0),
        }
        // Blocs.
        put_u32(&mut out, self.blocs.len() as u32);
        for b in &self.blocs {
            put_str(&mut out, &b.key);
            put_u32(&mut out, b.name.0);
            match b.leader {
                Some(tag) => {
                    out.push(1);
                    put_u16(&mut out, tag.0);
                }
                None => out.push(0),
            }
            put_u32(&mut out, b.members.len() as u32);
            for m in &b.members {
                put_u16(&mut out, m.0);
            }
            out.push(u8::from(b.regional));
        }
        // Tech / industry pack.
        match &self.tech {
            Some(tech) => {
                out.push(1);
                put_u32(&mut out, tech.techs.len() as u32);
                for t in &tech.techs {
                    put_u16(&mut out, t.id);
                    put_str(&mut out, &t.key);
                    put_u32(&mut out, t.title.0);
                    put_str(&mut out, &t.category);
                    out.push(t.era);
                    put_i32(&mut out, t.year);
                    put_u32(&mut out, t.slot_days);
                    put_u32(&mut out, t.requires.len() as u32);
                    for r in &t.requires {
                        put_u16(&mut out, *r);
                    }
                    put_u32(&mut out, t.unlocks.len() as u32);
                    for u in &t.unlocks {
                        out.push(u.kind);
                        put_str(&mut out, &u.key);
                    }
                }
                put_u32(&mut out, tech.equipment.len() as u32);
                for eq in &tech.equipment {
                    put_str(&mut out, &eq.key);
                    put_u32(&mut out, eq.title.0);
                    put_str(&mut out, &eq.class);
                    out.extend_from_slice(&eq.firepower.to_le_bytes());
                    out.extend_from_slice(&eq.protection.to_le_bytes());
                    out.extend_from_slice(&eq.mobility.to_le_bytes());
                    put_u32(&mut out, eq.variants.len() as u32);
                    for v in &eq.variants {
                        put_str(&mut out, &v.key);
                        put_u32(&mut out, v.title.0);
                        out.extend_from_slice(&v.firepower_bonus.to_le_bytes());
                        out.extend_from_slice(&v.protection_bonus.to_le_bytes());
                        out.extend_from_slice(&v.mobility_bonus.to_le_bytes());
                    }
                }
                put_u32(&mut out, tech.doctrines.len() as u32);
                for d in &tech.doctrines {
                    put_str(&mut out, &d.key);
                    put_u32(&mut out, d.title.0);
                    out.push(d.axis);
                    out.push(d.option);
                    put_i32(&mut out, d.required_xp);
                }
                put_u32(&mut out, tech.training.len() as u32);
                for t in &tech.training {
                    put_str(&mut out, &t.key);
                    put_u32(&mut out, t.title.0);
                    out.push(t.level);
                    put_i32(&mut out, t.xp_per_month);
                }
            }
            None => out.push(0),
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

    pub fn econ(&self) -> Option<&EconDef> {
        self.packs
            .iter()
            .find(|p| p.kind == PackKind::Econ)
            .and_then(|p| p.econ.as_ref())
    }

    pub fn politics(&self) -> Option<&PoliticsDef> {
        self.packs
            .iter()
            .find(|p| p.kind == PackKind::Politics)
            .and_then(|p| p.politics.as_ref())
    }

    pub fn blocs(&self) -> &[BlocDef] {
        self.packs
            .iter()
            .find(|p| p.kind == PackKind::Blocs)
            .map_or(&[], |p| p.blocs.as_slice())
    }

    pub fn tech(&self) -> Option<&TechPackDef> {
        self.packs
            .iter()
            .find(|p| p.kind == PackKind::Tech)
            .and_then(|p| p.tech.as_ref())
    }

    pub fn decisions(&self) -> &[CompiledDecision] {
        self.packs
            .iter()
            .find(|p| p.kind == PackKind::Policy)
            .map_or(&[], |p| p.decisions.as_slice())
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

fn put_named_list(out: &mut Vec<u8>, items: &[NamedDef]) {
    put_u32(out, items.len() as u32);
    for n in items {
        put_str(out, &n.key);
        put_u32(out, n.name.0);
    }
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
