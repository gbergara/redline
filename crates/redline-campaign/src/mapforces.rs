//! Map forces: the twelve playable powers' armies, unit counters and map orders.
//!
//! This is the Rust owner of the legacy TypeScript map campaign layer (migration C3a, issue #1):
//! unit/army models, deterministic initial deployment, right-click move/attack/defend/hold
//! orders with integer curving routes, ETA and day-stepped progress, plus army command
//! (commander assignment, new army, unit reassignment).
//!
//! Coordinates are stored in **milli-pixels** of the 2048×1024 map design space (integer only).
//! The public projection converts them to design pixels for rendering. No floats, no wall
//! clock, no HashMap iteration; every value is serialised in the sealed snapshot bundle.

use crate::defs::Definitions;
use crate::intel::WorldFacts;
use crate::state::{CampaignState, CmdError, div_round};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Milli-pixels per design pixel.
const PX: i64 = 1000;
const MIN_MM: i64 = 8 * PX;
const MAX_X_MM: i64 = 2040 * PX;
const MAX_Y_MM: i64 = 1016 * PX;
const ROUTE_SEGMENTS: i64 = 16;
const ROUTE_BOW_DIV: i64 = 10; // bow = 0.10 = 1/10

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MapOrder {
    pub id: String,
    /// move | attack | defend | hold
    pub kind: String,
    pub target_x: i64,
    pub target_y: i64,
    #[serde(default)]
    pub target_tag: Option<String>,
    #[serde(default)]
    pub target_country_id: Option<i64>,
    /// Flat design-space route `[x, y, ...]` in milli-pixels.
    #[serde(default)]
    pub path: Vec<i64>,
    pub distance: i64,
    pub eta_ticks: i64,
    pub started_tick: i64,
    #[serde(default)]
    pub front_slot: Option<i64>,
    /// Progress along the route in basis points (0..=10_000).
    #[serde(default)]
    pub progress_bps: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MapUnit {
    pub id: String,
    pub army_id: String,
    pub tag: String,
    pub slot: i64,
    pub kind: String,
    pub name_key: String,
    pub strength: i64,
    pub organization: i64,
    pub supply: i64,
    pub experience: i64,
    pub x: i64,
    pub y: i64,
    pub status: String,
    #[serde(default)]
    pub order: Option<MapOrder>,
    #[serde(default)]
    pub order_queue: Vec<MapOrder>,
    pub home_x: i64,
    pub home_y: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MapArmy {
    pub id: String,
    pub tag: String,
    pub slot: i64,
    pub name_key: String,
    pub commander_id: String,
    #[serde(default)]
    pub unit_ids: Vec<String>,
    #[serde(default)]
    pub parent_group_key: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MapForcesState {
    #[serde(default)]
    pub active_tag: String,
    #[serde(default)]
    pub seq: i64,
    #[serde(default)]
    pub armies: BTreeMap<String, MapArmy>,
    #[serde(default)]
    pub units: BTreeMap<String, MapUnit>,
}

struct PowerDef {
    tag: &'static str,
    capital: [i64; 2],
    naval: [i64; 2],
}

/// Playable powers in slot order; coordinates are capital/naval design px × 1000.
const POWERS: [PowerDef; 12] = [
    PowerDef {
        tag: "USA",
        capital: [630_600, 272_300],
        naval: [660_100, 291_800],
    },
    PowerDef {
        tag: "CHN",
        capital: [1_602_700, 265_700],
        naval: [1_675_300, 333_400],
    },
    PowerDef {
        tag: "RUS",
        capital: [1_185_600, 169_200],
        naval: [1_102_900, 160_300],
    },
    PowerDef {
        tag: "DEU",
        capital: [1_080_300, 187_400],
        naval: [1_046_000, 173_400],
    },
    PowerDef {
        tag: "JPN",
        capital: [1_737_300, 293_900],
        naval: [1_761_100, 305_500],
    },
    PowerDef {
        tag: "GBR",
        capital: [1_018_600, 193_300],
        naval: [1_010_500, 162_500],
    },
    PowerDef {
        tag: "FRA",
        capital: [1_030_300, 209_000],
        naval: [995_400, 220_300],
    },
    PowerDef {
        tag: "IND",
        capital: [1_430_300, 343_300],
        naval: [1_401_500, 427_900],
    },
    PowerDef {
        tag: "BRA",
        capital: [753_100, 676_200],
        naval: [821_400, 707_400],
    },
    PowerDef {
        tag: "TUR",
        capital: [1_183_900, 265_500],
        naval: [1_179_200, 298_600],
    },
    PowerDef {
        tag: "POL",
        capital: [1_115_200, 189_000],
        naval: [1_101_400, 171_200],
    },
    PowerDef {
        tag: "ZAF",
        capital: [1_171_100, 749_300],
        naval: [1_097_500, 800_700],
    },
];

/// Playable powers in slot order.
pub const PLAYABLE_TAGS: [&str; 12] = [
    "USA", "CHN", "RUS", "DEU", "JPN", "GBR", "FRA", "IND", "BRA", "TUR", "POL", "ZAF",
];

pub fn slot_for_tag(tag: &str) -> Option<i64> {
    POWERS.iter().position(|p| p.tag == tag).map(|i| i as i64)
}

pub fn capital_mpx(tag: &str) -> Option<[i64; 2]> {
    POWERS.iter().find(|p| p.tag == tag).map(|p| p.capital)
}

/// Rounded design-space distance in whole pixels between two powers' capitals (0 if unknown).
pub fn capital_distance_px(a: &str, b: &str) -> i64 {
    let (Some([ax, ay]), Some([bx, by])) = (capital_mpx(a), capital_mpx(b)) else {
        return 0;
    };
    div_round(hypot_round(bx - ax, by - ay), PX)
}

const ARMY_HOME_RUS_POL: [i64; 2] = [1_107_000, 176_400];

/// Ground deployment grid offsets in tenths of a pixel (spread by 0.9 on the front or 0.72).
const GROUND_OFFSETS: [[i64; 2]; 8] = [
    [-60, -40],
    [0, -55],
    [60, -40],
    [-80, 20],
    [-20, 25],
    [40, 25],
    [90, 25],
    [-110, 65],
];

/// FNV-1a 32-bit string hash matching the legacy map deployment formula (`hash01`).
fn hash32(seed: &str) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for b in seed.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(16_777_619);
    }
    h ^= h >> 15;
    h = h.wrapping_mul(2_246_822_507);
    h ^= h >> 13;
    h
}

fn unit_seed(tag: &str, idx: i64, kind: &str) -> u32 {
    hash32(&format!("unit:{tag}:{idx}:{kind}"))
}

/// `round(hash / u32::MAX * scale)` in integer arithmetic (half up for positive values).
fn roll_units(h: u32, scale: i64) -> i64 {
    div_round(i64::from(h) * scale, 4_294_967_295)
}

fn default_commander_id(defs: &Definitions, tag: &str) -> String {
    defs.characters
        .values()
        .find(|c| c.tag == tag && c.role == "general")
        .map(|c| c.id.clone())
        .unwrap_or_else(|| format!("{tag}-general"))
}

fn make_unit(tag: &str, slot: i64, idx: i64, kind: &str, x: i64, y: i64) -> MapUnit {
    let r = unit_seed(tag, idx, kind);
    let r2 = unit_seed(tag, idx + 7, kind);
    MapUnit {
        id: format!("{tag}-{idx}-{kind}"),
        army_id: String::new(),
        tag: tag.to_string(),
        slot,
        kind: kind.to_string(),
        name_key: format!("gallery.unit.{kind}"),
        strength: 78 + roll_units(r, 16),
        organization: 74 + roll_units(r2, 18),
        supply: 82 + roll_units(r, 14),
        experience: 42 + roll_units(r2, 48),
        x,
        y,
        status: "idle".to_string(),
        order: None,
        order_queue: Vec::new(),
        home_x: x,
        home_y: y,
    }
}

/// Deterministic initial deployment of all twelve playable powers (one army and its units each).
pub fn default_map_forces(defs: &Definitions) -> MapForcesState {
    let mut st = MapForcesState {
        active_tag: "USA".to_string(),
        // Starts at 1 so the first user-created army becomes `army-<tag>-2` (after `-1`).
        seq: 1,
        ..Default::default()
    };
    for (slot, power) in POWERS.iter().enumerate() {
        let slot = slot as i64;
        let tag = power.tag;
        let army_id = format!("army-{tag}-1");
        let commander_id = default_commander_id(defs, tag);
        let is_front = tag == "RUS" || tag == "POL";
        let anchor = if is_front {
            ARMY_HOME_RUS_POL
        } else {
            power.capital
        };
        let spread_bps: i64 = if is_front { 9_000 } else { 7_200 };
        let shift: [i64; 2] = match tag {
            "RUS" => [-3_000, -3_200],
            "POL" => [4_000, 4_200],
            _ => [0, 0],
        };
        let mut army = MapArmy {
            id: army_id.clone(),
            tag: tag.to_string(),
            slot,
            name_key: "army.name.first".to_string(),
            commander_id,
            unit_ids: Vec::new(),
            parent_group_key: Some(format!("armyGroup.{tag}")),
        };
        let mut push = |kind: &str, idx: i64, x: i64, y: i64| {
            let mut u = make_unit(tag, slot, idx, kind, x, y);
            u.army_id = army_id.clone();
            army.unit_ids.push(u.id.clone());
            st.units.insert(u.id.clone(), u);
        };
        let mut ground: Vec<&str> = vec!["mbt", "ifv", "ifv", "spg", "sam", "truck"];
        if matches!(tag, "RUS" | "POL" | "USA" | "CHN") {
            ground.push("mbt");
            ground.push("ifv");
        }
        let mut idx = 1i64;
        for (i, kind) in ground.iter().enumerate() {
            let off = GROUND_OFFSETS[i % GROUND_OFFSETS.len()];
            let dx = div_round(off[0] * spread_bps, 100);
            let dy = div_round(off[1] * spread_bps, 100);
            push(
                kind,
                idx,
                anchor[0] + shift[0] + dx,
                anchor[1] + shift[1] + dy,
            );
            idx += 1;
        }
        // Air wing.
        for (i, kind) in ["fighter", "heli"].iter().enumerate() {
            let dx_px = if i == 0 { 7 } else { -8 };
            let dy_px = if i == 0 { -9 } else { -7 };
            let dx = div_round(dx_px * PX * spread_bps, 10_000);
            let dy = div_round(dy_px * PX * spread_bps, 10_000);
            push(
                kind,
                idx,
                anchor[0] + shift[0] + dx,
                anchor[1] + shift[1] + dy,
            );
            idx += 1;
        }
        // Naval picket.
        let kinds: &[&str] = if tag == "USA" {
            &["carrier", "frigate"]
        } else {
            &["frigate"]
        };
        for kind in kinds {
            let x = power.naval[0] + if *kind == "carrier" { 5 * PX } else { 0 };
            let y = power.naval[1] + if *kind == "carrier" { 3 * PX } else { 0 };
            push(kind, idx, x, y);
            idx += 1;
        }
        st.armies.insert(army_id, army);
    }
    st
}

// ---------------------------------------------------------------------------------------------
// Arithmetic helpers (integer only — no floats in simulation paths)
// ---------------------------------------------------------------------------------------------

fn isqrt_u128(n: u128) -> u128 {
    if n == 0 {
        return 0;
    }
    let bits = 128 - n.leading_zeros();
    let mut x: u128 = 1u128 << bits.div_ceil(2);
    loop {
        let y = (x + n / x) / 2;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Rounded Euclidean length of an integer vector.
fn hypot_round(dx: i64, dy: i64) -> i64 {
    let n = (dx as i128 * dx as i128 + dy as i128 * dy as i128) as u128;
    let r = isqrt_u128(n);
    if 2 * n > 2 * r * r + 2 * r {
        (r + 1) as i64
    } else {
        r as i64
    }
}

/// Quadratic curved route (slight bow) as flat `[x, y, ...]` milli-pixel coordinates.
fn make_route(from_x: i64, from_y: i64, to_x: i64, to_y: i64) -> Vec<i64> {
    let mx = div_round(from_x + to_x, 2);
    let my = div_round(from_y + to_y, 2);
    let dx = to_x - from_x;
    let dy = to_y - from_y;
    let cx = mx + div_round(-dy, ROUTE_BOW_DIV);
    let cy = my + div_round(dx, ROUTE_BOW_DIV);
    let n = ROUTE_SEGMENTS;
    let denom = n * n;
    let mut out = Vec::with_capacity(((n + 1) * 2) as usize);
    for i in 0..=n {
        let t = i;
        let u = n - i;
        let x = div_round(u * u * from_x + 2 * u * t * cx + t * t * to_x, denom);
        let y = div_round(u * u * from_y + 2 * u * t * cy + t * t * to_y, denom);
        out.push(x);
        out.push(y);
    }
    out
}

fn route_length(path: &[i64]) -> i64 {
    let mut len = 0i64;
    let mut i = 2usize;
    while i + 1 < path.len() {
        len += hypot_round(path[i] - path[i - 2], path[i + 1] - path[i - 1]);
        i += 2;
    }
    len
}

/// Position along a flat path at a progress fraction (uniform per-segment interpolation).
fn point_along_path(path: &[i64], progress_bps: i64) -> (i64, i64) {
    if path.len() < 4 {
        return (
            path.first().copied().unwrap_or(0),
            path.get(1).copied().unwrap_or(0),
        );
    }
    let segs = (path.len() / 2 - 1) as i64;
    let frac = progress_bps.clamp(0, 10_000);
    let pos_bps = frac * segs;
    let i = (pos_bps / 10_000).min(segs - 1) as usize;
    let t_bps = pos_bps - (i as i64) * 10_000;
    let x0 = path[i * 2];
    let y0 = path[i * 2 + 1];
    let x1 = path[(i + 1) * 2];
    let y1 = path[(i + 1) * 2 + 1];
    (
        x0 + div_round((x1 - x0) * t_bps, 10_000),
        y0 + div_round((y1 - y0) * t_bps, 10_000),
    )
}

// ---------------------------------------------------------------------------------------------
// Unit speed and orders
// ---------------------------------------------------------------------------------------------

fn has_trait(traits: Option<&[String]>, name: &str) -> bool {
    traits.map(|t| t.iter().any(|x| x == name)).unwrap_or(false)
}

/// Traits of the unit's army commander (falling back to the tag's general), if the roster was
/// supplied with the pack.
fn commander_traits<'a>(
    defs: &'a Definitions,
    st: &MapForcesState,
    unit: &MapUnit,
) -> Option<&'a [String]> {
    if let Some(army) = st.armies.get(&unit.army_id) {
        if let Some(c) = defs.characters.get(&army.commander_id) {
            return Some(c.traits.as_slice());
        }
    }
    defs.characters
        .values()
        .find(|c| c.tag == unit.tag && c.role == "general")
        .map(|c| c.traits.as_slice())
}

fn army_commander_traits<'a>(defs: &'a Definitions, army: &MapArmy) -> Option<&'a [String]> {
    if let Some(c) = defs.characters.get(&army.commander_id) {
        return Some(c.traits.as_slice());
    }
    defs.characters
        .values()
        .find(|c| c.tag == army.tag && c.role == "general")
        .map(|c| c.traits.as_slice())
}

/// Authoritative unit speed in milli-pixels per day (kind base × commander trait multiplier).
pub fn unit_speed_mpx(defs: &Definitions, st: &MapForcesState, unit: &MapUnit) -> i64 {
    let base = match unit.kind.as_str() {
        "fighter" => 4_400,
        "heli" => 3_000,
        "frigate" => 1_900,
        "carrier" => 1_500,
        "submarine" => 1_600,
        "truck" => 1_750,
        _ => 1_350,
    };
    let traits = commander_traits(defs, st, unit);
    let mut mul = 10_000i64;
    if has_trait(traits, "logistician") {
        mul += 1_600;
    }
    if has_trait(traits, "aggressive") {
        mul += 1_000;
    }
    if has_trait(traits, "defensive") {
        mul -= 600;
    }
    if has_trait(traits, "veteran") {
        mul += 500;
    }
    let mul = mul.max(7_000);
    div_round(base * mul, 10_000).max(400)
}

#[allow(clippy::too_many_arguments)]
fn build_order(
    defs: &Definitions,
    st: &MapForcesState,
    seq: i64,
    unit: &MapUnit,
    kind: &str,
    tx: i64,
    ty: i64,
    started_tick: i64,
    target_tag: Option<String>,
    target_country_id: Option<i64>,
    front_slot: Option<i64>,
) -> MapOrder {
    let speed = unit_speed_mpx(defs, st, unit);
    let path = make_route(unit.x, unit.y, tx, ty);
    let distance = route_length(&path);
    let eta = ((distance + speed - 1) / speed).max(1);
    MapOrder {
        id: format!("ord-{seq}-{}-{}", div_round(tx, PX), div_round(ty, PX)),
        kind: kind.to_string(),
        target_x: tx,
        target_y: ty,
        target_tag,
        target_country_id,
        path,
        distance,
        eta_ticks: eta,
        started_tick,
        front_slot,
        progress_bps: 0,
    }
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, CmdError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::new("reject.bad_args", key))
}

fn opt_str(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_string)
}

fn arg_int(args: &Value, key: &str) -> Result<i64, CmdError> {
    args.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| CmdError::new("reject.bad_args", key))
}

fn opt_int(args: &Value, key: &str) -> Option<i64> {
    args.get(key).and_then(Value::as_i64)
}

fn arg_unit_ids(args: &Value) -> Vec<String> {
    args.get("unitIds")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn validate_units(
    state: &CampaignState,
    tag: &str,
    ids: &[String],
) -> Result<Vec<String>, CmdError> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let Some(u) = state.map.units.get(id) else {
            return Err(CmdError::new("order.unknown_unit", id));
        };
        if u.tag != tag {
            return Err(CmdError::new("order.not_your_unit", id));
        }
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    if out.is_empty() {
        return Err(CmdError::new("order.no_selection", ""));
    }
    Ok(out)
}

/// Core ordered-unit issuance shared by `issue_order` and plan activation. Returns
/// `(unit_count, first_eta)`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn issue_orders_for_units(
    state: &mut CampaignState,
    defs: &Definitions,
    tag: &str,
    unit_ids: &[String],
    kind: &str,
    x: i64,
    y: i64,
    tick: i64,
    target_tag: Option<String>,
    target_country_id: Option<i64>,
    front_slot: Option<i64>,
    queue: bool,
) -> Result<(i64, i64), CmdError> {
    if !matches!(kind, "move" | "attack" | "defend") {
        return Err(CmdError::new("order.bad_kind", kind));
    }
    let selected = validate_units(state, tag, unit_ids)?;
    let count = selected.len() as i64;
    let mut first_eta = 0i64;
    for (idx, id) in selected.iter().enumerate() {
        let idx_i = idx as i64;
        let spread = (2 * idx_i - (count - 1)) * 1_600;
        let tx = (x + spread).clamp(MIN_MM, MAX_X_MM);
        let (pos_off, neg_off) = match kind {
            "attack" => (2_400, -2_400),
            _ => (2_600, -2_200),
        };
        let ty = (y + if idx_i % 2 == 1 { pos_off } else { neg_off }).clamp(MIN_MM, MAX_Y_MM);
        let unit_snapshot = state.map.units.get(id).cloned().expect("validated above");
        state.map.seq += 1;
        let seq = state.map.seq;
        let order = build_order(
            defs,
            &state.map,
            seq,
            &unit_snapshot,
            kind,
            tx,
            ty,
            tick,
            target_tag.clone(),
            target_country_id,
            front_slot,
        );
        if idx == 0 {
            first_eta = order.eta_ticks;
        }
        let unit = state.map.units.get_mut(id).expect("validated above");
        if queue && unit.order.is_some() {
            unit.order_queue.push(order);
        } else {
            unit.order = Some(order);
            unit.order_queue.clear();
            unit.status = if kind == "defend" {
                "defending".to_string()
            } else {
                "moving".to_string()
            };
        }
    }
    Ok((count, first_eta))
}

/// `issue_order` — move / attack (or objective defend) orders for one or more selected units.
/// `x` and `y` are target design coordinates in milli-pixels; `queue` appends to each order slot.
pub fn issue_order(
    state: &mut CampaignState,
    defs: &Definitions,
    args: &Value,
    tick: i64,
) -> Result<Value, CmdError> {
    let tag = arg_str(args, "tag")?.to_string();
    let kind = arg_str(args, "kind")?.to_string();
    let x = arg_int(args, "x")?;
    let y = arg_int(args, "y")?;
    let target_tag = opt_str(args, "targetTag");
    let target_country_id = opt_int(args, "targetCountryId");
    let front_slot = opt_int(args, "frontSlot");
    let queue = args.get("queue").and_then(Value::as_bool).unwrap_or(false);
    let (count, first_eta) = issue_orders_for_units(
        state,
        defs,
        &tag,
        &arg_unit_ids(args),
        &kind,
        x,
        y,
        tick,
        target_tag,
        target_country_id,
        front_slot,
        queue,
    )?;
    Ok(json!({ "eta": first_eta, "count": count }))
}

/// `immediate_order` — hold or defend in place for the selected units.
pub fn immediate_order(
    state: &mut CampaignState,
    args: &Value,
    tick: i64,
) -> Result<Value, CmdError> {
    let tag = arg_str(args, "tag")?.to_string();
    let kind = arg_str(args, "kind")?.to_string();
    if !matches!(kind.as_str(), "defend" | "hold") {
        return Err(CmdError::new("order.bad_kind", &kind));
    }
    let selected = validate_units(state, &tag, &arg_unit_ids(args))?;
    let count = selected.len() as i64;
    for id in selected {
        let (ux, uy) = {
            let u = state.map.units.get(&id).expect("validated above");
            (u.x, u.y)
        };
        state.map.seq += 1;
        let seq = state.map.seq;
        let order = MapOrder {
            id: format!("ord-hold-{seq}-{id}"),
            kind: kind.clone(),
            target_x: ux,
            target_y: uy,
            target_tag: None,
            target_country_id: None,
            path: vec![ux, uy, ux, uy],
            distance: 0,
            eta_ticks: 0,
            started_tick: tick,
            front_slot: None,
            progress_bps: 10_000,
        };
        let unit = state.map.units.get_mut(&id).expect("validated above");
        unit.order = Some(order);
        unit.order_queue.clear();
        unit.status = if kind == "defend" {
            "defending".to_string()
        } else {
            "idle".to_string()
        };
    }
    Ok(json!({ "count": count }))
}

/// `cancel_orders` — clear current and queued orders for the selected units.
pub fn cancel_orders(state: &mut CampaignState, args: &Value) -> Result<Value, CmdError> {
    let tag = arg_str(args, "tag")?.to_string();
    let selected = validate_units(state, &tag, &arg_unit_ids(args))?;
    let count = selected.len() as i64;
    for id in selected {
        let unit = state.map.units.get_mut(&id).expect("validated above");
        unit.order = None;
        unit.order_queue.clear();
        unit.status = "idle".to_string();
    }
    Ok(json!({ "count": count }))
}

// ---------------------------------------------------------------------------------------------
// Armies and commanders
// ---------------------------------------------------------------------------------------------

/// `assign_commander` — assign a roster character from the same country to an army.
pub fn assign_commander(
    state: &mut CampaignState,
    defs: &Definitions,
    args: &Value,
) -> Result<Value, CmdError> {
    let tag = arg_str(args, "tag")?.to_string();
    let army_id = arg_str(args, "armyId")?.to_string();
    let character_id = arg_str(args, "characterId")?.to_string();
    let army = state
        .map
        .armies
        .get(&army_id)
        .ok_or_else(|| CmdError::new("army.unknown", &army_id))?;
    if army.tag != tag {
        return Err(CmdError::new("army.not_yours", &army_id));
    }
    if !defs.characters.is_empty() {
        match defs.characters.get(&character_id) {
            None => return Err(CmdError::new("army.unknown_character", &character_id)),
            Some(c) if c.tag != tag => {
                return Err(CmdError::new("army.foreign_character", &character_id));
            }
            Some(_) => {}
        }
    }
    state
        .map
        .armies
        .get_mut(&army_id)
        .expect("checked above")
        .commander_id = character_id;
    Ok(json!({ "ok": true }))
}

/// `rename_army` — change the localisation key used for an army's name.
pub fn rename_army(state: &mut CampaignState, args: &Value) -> Result<Value, CmdError> {
    let tag = arg_str(args, "tag")?;
    let army_id = arg_str(args, "armyId")?;
    let name_key = arg_str(args, "nameKey")?.to_string();
    let army = state
        .map
        .armies
        .get_mut(army_id)
        .ok_or_else(|| CmdError::new("army.unknown", army_id))?;
    if army.tag != tag {
        return Err(CmdError::new("army.not_yours", army_id));
    }
    army.name_key = name_key;
    Ok(json!({ "ok": true }))
}

/// `create_army` — form a new army from the selected units, moving them out of their old rosters.
pub fn create_army(
    state: &mut CampaignState,
    defs: &Definitions,
    args: &Value,
) -> Result<Value, CmdError> {
    let tag = arg_str(args, "tag")?.to_string();
    let selected = validate_units(state, &tag, &arg_unit_ids(args))?;
    let slot = state.map.units[&selected[0]].slot;
    state.map.seq += 1;
    let id = format!("army-{tag}-{}", state.map.seq);
    let commander_id = opt_str(args, "commanderId")
        .filter(|c| {
            defs.characters.is_empty() || defs.characters.get(c).is_some_and(|ch| ch.tag == tag)
        })
        .unwrap_or_else(|| default_commander_id(defs, &tag));
    let name_key = opt_str(args, "nameKey").unwrap_or_else(|| "army.name.new".to_string());
    for army in state.map.armies.values_mut() {
        if army.tag == tag {
            army.unit_ids.retain(|u| !selected.contains(u));
        }
    }
    for uid in &selected {
        state
            .map
            .units
            .get_mut(uid)
            .expect("validated above")
            .army_id = id.clone();
    }
    state.map.armies.insert(
        id.clone(),
        MapArmy {
            id: id.clone(),
            tag: tag.clone(),
            slot,
            name_key,
            commander_id,
            unit_ids: selected,
            parent_group_key: Some(format!("armyGroup.{tag}")),
        },
    );
    Ok(json!({ "id": id }))
}

/// `assign_units_to_army` — move the selected units into an existing army of the same country.
pub fn assign_units_to_army(state: &mut CampaignState, args: &Value) -> Result<Value, CmdError> {
    let tag = arg_str(args, "tag")?.to_string();
    let army_id = arg_str(args, "armyId")?.to_string();
    let selected = validate_units(state, &tag, &arg_unit_ids(args))?;
    let army = state
        .map
        .armies
        .get(&army_id)
        .ok_or_else(|| CmdError::new("army.unknown", &army_id))?;
    if army.tag != tag {
        return Err(CmdError::new("army.not_yours", &army_id));
    }
    let count = selected.len() as i64;
    for army in state.map.armies.values_mut() {
        if army.tag == tag {
            army.unit_ids.retain(|u| !selected.contains(u));
        }
    }
    for uid in &selected {
        state
            .map
            .units
            .get_mut(uid)
            .expect("validated above")
            .army_id = army_id.clone();
    }
    let army = state.map.armies.get_mut(&army_id).expect("checked above");
    for uid in selected {
        if !army.unit_ids.contains(&uid) {
            army.unit_ids.push(uid);
        }
    }
    Ok(json!({ "count": count }))
}

// ---------------------------------------------------------------------------------------------
// Daily step
// ---------------------------------------------------------------------------------------------

/// Blend unit supply with the live front supply reported by the engine world.
pub fn refresh_supply(state: &mut CampaignState, facts: &WorldFacts) {
    if facts.front_supply.is_empty() {
        return;
    }
    for unit in state.map.units.values_mut() {
        if let Some(front) = facts.front_supply.get(&unit.tag) {
            let next = div_round(unit.supply * 55 + front * 45, 100).clamp(5, 100);
            unit.supply = next;
        }
    }
}

/// Step map orders one campaign day: advance moving/attacking units along their routes, arrive
/// at targets, start queued orders and refresh front supply.
pub fn step_day(state: &mut CampaignState, defs: &Definitions, tick: i64, facts: &WorldFacts) {
    refresh_supply(state, facts);
    let moving: Vec<String> = state
        .map
        .units
        .values()
        .filter(|u| u.order.is_some())
        .map(|u| u.id.clone())
        .collect();
    for id in moving {
        let Some(unit) = state.map.units.get(&id).cloned() else {
            continue;
        };
        let Some(order) = unit.order.clone() else {
            continue;
        };
        if order.kind != "move" && order.kind != "attack" {
            continue;
        }
        let elapsed = (tick - order.started_tick).max(0);
        let eta = order.eta_ticks.max(1);
        if elapsed >= eta {
            let mut arrived = unit;
            arrived.x = order.target_x;
            arrived.y = order.target_y;
            arrived.order = None;
            arrived.status = if order.kind == "attack" {
                "attacking".to_string()
            } else {
                "idle".to_string()
            };
            if !arrived.order_queue.is_empty() {
                let next = arrived.order_queue.remove(0);
                state.map.seq += 1;
                let seq = state.map.seq;
                let started = build_order(
                    defs,
                    &state.map,
                    seq,
                    &arrived,
                    &next.kind,
                    next.target_x,
                    next.target_y,
                    tick,
                    next.target_tag,
                    next.target_country_id,
                    next.front_slot,
                );
                arrived.order = Some(started);
                arrived.status = "moving".to_string();
            }
            state.map.units.insert(id, arrived);
        } else {
            let progress_bps = ((elapsed * 10_000) / eta).clamp(0, 10_000);
            let (px, py) = point_along_path(&order.path, progress_bps);
            let mut moved = unit;
            moved.x = px;
            moved.y = py;
            moved.status = if order.kind == "attack" && progress_bps > 7_800 {
                "attacking".to_string()
            } else {
                "moving".to_string()
            };
            let mut ord = order;
            ord.progress_bps = progress_bps;
            moved.order = Some(ord);
            state.map.units.insert(id, moved);
        }
    }
}

/// Effective supply (0..=100) including nearby completed supply hubs / infrastructure.
pub fn unit_supply(state: &CampaignState, unit: &MapUnit) -> i64 {
    let mut bps = unit.supply * 100;
    for c in state.constructions.values() {
        if c.tag != unit.tag || c.status != "complete" {
            continue;
        }
        let d = hypot_round(c.x - unit.x, c.y - unit.y);
        if c.kind == "supply_hub" && d < 32_000 {
            bps += div_round(1_200 * (32_000 - d), 32_000);
        }
        if c.kind == "infrastructure" && d < 48_000 {
            bps += div_round(600 * (48_000 - d), 48_000);
        }
    }
    div_round(bps.clamp(0, 10_000), 100)
}

/// Authoritative army readiness (0..=100): unit strength/org/supply averages plus commander,
/// defence-minister and national modifier bonuses. Mirrors the UI display formula in integers.
pub fn army_readiness(state: &CampaignState, defs: &Definitions, army: &MapArmy) -> i64 {
    let mut units: Vec<&MapUnit> = Vec::new();
    for id in &army.unit_ids {
        if let Some(u) = state.map.units.get(id) {
            units.push(u);
        }
    }
    if units.is_empty() {
        return 0;
    }
    let n = units.len() as i64;
    let mut sum_strength = 0i64;
    let mut sum_org = 0i64;
    let mut sum_supply = 0i64;
    for u in &units {
        sum_strength += u.strength;
        sum_org += u.organization;
        sum_supply += unit_supply(state, u);
    }
    let base = div_round(sum_strength * 35 + sum_org * 35 + sum_supply * 30, 100 * n);
    let mut bonus = state.modifiers.readiness_bonus;
    let traits = army_commander_traits(defs, army);
    if has_trait(traits, "logistician") {
        bonus += 4;
    }
    if has_trait(traits, "organizer") {
        bonus += 4;
    }
    if has_trait(traits, "defensive") {
        bonus += 2;
    }
    if has_trait(traits, "aggressive") {
        bonus += 2;
    }
    if has_trait(traits, "veteran") {
        bonus += 3;
    }
    if crate::appointments::has_trait(defs, state, &army.tag, "defence", "organizer") {
        bonus += 2;
    }
    (base + bonus).clamp(0, 100)
}

// ---------------------------------------------------------------------------------------------
// Public projection (design px floats only at the view boundary)
// ---------------------------------------------------------------------------------------------

fn px(v: i64) -> f64 {
    v as f64 / PX as f64
}

fn order_json(o: &MapOrder) -> Value {
    json!({
        "id": o.id,
        "kind": o.kind,
        "targetX": px(o.target_x),
        "targetY": px(o.target_y),
        "targetTag": o.target_tag,
        "targetCountryId": o.target_country_id,
        "path": o.path.iter().map(|v| px(*v)).collect::<Vec<f64>>(),
        "distance": px(o.distance),
        "etaTicks": o.eta_ticks,
        "startedTick": o.started_tick,
        "frontSlot": o.front_slot,
        "progress": o.progress_bps as f64 / 10_000.0,
    })
}

pub fn projection(state: &CampaignState, defs: &Definitions) -> Value {
    let armies: BTreeMap<String, Value> = state
        .map
        .armies
        .iter()
        .map(|(id, a)| {
            (
                id.clone(),
                json!({
                    "id": a.id,
                    "tag": a.tag,
                    "slot": a.slot,
                    "nameKey": a.name_key,
                    "commanderId": a.commander_id,
                    "unitIds": a.unit_ids,
                    "parentGroupKey": a.parent_group_key,
                    "readiness": army_readiness(state, defs, a),
                }),
            )
        })
        .collect();
    let units: BTreeMap<String, Value> = state
        .map
        .units
        .iter()
        .map(|(id, u)| {
            (
                id.clone(),
                json!({
                    "id": u.id,
                    "armyId": u.army_id,
                    "tag": u.tag,
                    "slot": u.slot,
                    "kind": u.kind,
                    "nameKey": u.name_key,
                    "strength": u.strength,
                    "organization": u.organization,
                    "supply": u.supply,
                    "experience": u.experience,
                    "x": px(u.x),
                    "y": px(u.y),
                    "status": u.status,
                    "order": u.order.as_ref().map(order_json),
                    "orderQueue": u.order_queue.iter().map(order_json).collect::<Vec<Value>>(),
                    "homeX": px(u.home_x),
                    "homeY": px(u.home_y),
                }),
            )
        })
        .collect();
    json!({
        "activeTag": state.map.active_tag,
        "armies": armies,
        "units": units,
    })
}
