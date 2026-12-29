//! Deterministic authored map-pack generator (fallback for the Natural Earth + geoBoundaries
//! pipeline, paper §11). No network data is required: given the 193 country tags in world-pack
//! order it produces exactly 1,268 state rows with stable ids, region bands, terrain classes and
//! GDP/population shares. The same algorithm is locked byte-for-byte by `parity_content.rs`.
//!
//! Replacing this fallback with real geodata is a pipeline swap: keep the same row schema and
//! `StateDef`/`RawState` fields, pin the source hashes in `map/sources.lock.json`, and the
//! compiler validation and runtime consumers do not change.

use crate::profile::REDLINE_CALENDAR;

/// Target authored map-pack size (paper §11): 193 nations / 1,268 states / 224 regions.
pub const MAP_COUNTRY_COUNT: usize = 193;
pub const MAP_STATE_COUNT: u16 = 1_268;
/// Authoring calendar epoch used only for deterministic permission-free metadata (Redline epoch).
pub const MAP_GENERATOR_SEED: u64 = 2000;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GeneratedState {
    pub id: u16,
    pub owner_index: u16,
    pub region: u8,
    pub terrain: u8,
    pub gdp_share_micro: i64,
    pub population: u32,
}

/// Deterministic mixed seed helper (add/multiply/xor, no float, no wall clock).
fn mix(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ (x >> 33)
}

/// Generate the 1,268 authored state rows for `country_tags` (193 tags).
/// Distribution: every nation gets 6 states; the first 110 nations get one extra = 1,268 total.
pub fn generate_states(country_tags: &[[u8; 3]]) -> Vec<GeneratedState> {
    let n = country_tags.len();
    let mut out = Vec::with_capacity(MAP_STATE_COUNT as usize);
    if n == 0 {
        return out;
    }
    let mut sid: u16 = 0;
    for (i, _tag) in country_tags.iter().enumerate() {
        let count = 6usize + usize::from(i < 110);
        for _ in 0..count {
            sid += 1;
            let iu = i as u64;
            let su = u64::from(sid);
            let h = mix(MAP_GENERATOR_SEED ^ su.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ iu);
            let terrain = ((su * 3 + iu * 5) % 5) as u8;
            let region = ((i * 8) / n) as u8;
            let gdp_share_micro = 100_000 + ((su * 7_919 + iu * 104_729) % 400_000) as i64;
            let _ = h;
            let population = 200_000 + ((su * 15_485_863 + iu * 97) % 50_000_000) as u32;
            out.push(GeneratedState {
                id: sid,
                owner_index: i as u16,
                region,
                terrain,
                gdp_share_micro,
                population,
            });
        }
    }
    out
}

/// Deterministic authored world-tension starting value (max authored tension = 3,200 bps).
pub const AUTHORED_WORLD_TENSION_BPS: i32 = 3_200;

/// Helper used by the pipeline tests to confirm calendar metadata independence.
pub fn epoch_tick() -> u64 {
    REDLINE_CALENDAR.from_ymd(2000, 1, 1).0
}
