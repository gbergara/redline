//! Procedural policy-program generator for the ~181 non-authored nations (paper §11, §12).
//! Deterministic from `(scenario_seed, country tag)`: a minor picks 6–10 distinct programs
//! from a 120-template library (6 domains × 4 tiers × 5 variants). Authored majors return an
//! empty procedural set because their 18-node DAGs live in `core.policy`.

use dzygar_core::rng::substream;

/// Local RNG purpose: procedural program selection.
pub const PURP_PROCEDURAL: u16 = 10;
pub const PROCEDURAL_TEMPLATE_COUNT: u8 = 120;
pub const PROCEDURAL_MIN_PROGRAMS: usize = 6;
pub const PROCEDURAL_MAX_PROGRAMS: usize = 10;
pub const PROCEDURAL_DOMAIN_COUNT: usize = 6;
pub const PROCEDURAL_VARIANT_COUNT: usize = 5;
pub const PROCEDURAL_TIER_COUNT: usize = 4;

/// Twelve authored majors (same order as the world pack / scenario).
pub const MAJOR_TAGS: [[u8; 3]; 12] = [
    *b"USA", *b"CHN", *b"RUS", *b"DEU", *b"JPN", *b"GBR", *b"FRA", *b"IND", *b"BRA", *b"TUR",
    *b"POL", *b"ZAF",
];

pub const DOMAIN_KEYS: [&str; PROCEDURAL_DOMAIN_COUNT] =
    ["fiscal", "industry", "energy", "trade", "social", "defence"];
pub const VARIANT_KEYS: [&str; PROCEDURAL_VARIANT_COUNT] =
    ["anchor", "reform", "drive", "compact", "reserve"];

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProceduralProgram {
    pub template_id: u8,
    pub tier: u8,
    pub domain: u8,
    pub variant: u8,
    pub cost_pp: i32,
    pub duration_days: u32,
}

/// Deterministic actor id from a 3-byte country tag.
#[inline]
pub const fn tag_actor(tag: &[u8; 3]) -> u32 {
    ((tag[0] as u32) << 16) | ((tag[1] as u32) << 8) | tag[2] as u32
}

#[inline]
pub fn is_major(tag: &[u8; 3]) -> bool {
    MAJOR_TAGS.iter().any(|m| m == tag)
}

/// Decompose a template id (0..120) into `(tier, domain, variant)` and generated costs.
pub fn template_def(id: u8) -> ProceduralProgram {
    let id = id % PROCEDURAL_TEMPLATE_COUNT;
    let tier = id / 30;
    let domain = (id % 30) / 5;
    let variant = id % 5;
    ProceduralProgram {
        template_id: id,
        tier,
        domain,
        variant,
        cost_pp: 60 + i32::from(variant) * 15 + i32::from(tier) * 10,
        duration_days: 180 + u32::from(tier) * 60,
    }
}

/// Human-readable clean-room key for one template (`proc.<domain>.<tier>.<variant>`).
pub fn template_key(id: u8) -> String {
    let d = template_def(id);
    format!(
        "proc.{}.{}.{}",
        DOMAIN_KEYS[d.domain as usize], d.tier, VARIANT_KEYS[d.variant as usize]
    )
}

/// Deterministic program set for a country: empty for the 12 authored majors, otherwise
/// 6–10 distinct templates drawn by keyed substream from 120.
pub fn generate_programs(tag: &[u8; 3], scenario_seed: u64) -> Vec<ProceduralProgram> {
    if is_major(tag) {
        return Vec::new();
    }
    let mut rng = substream(scenario_seed, 0, tag_actor(tag), PURP_PROCEDURAL);
    let count = PROCEDURAL_MIN_PROGRAMS
        + rng.next_below((PROCEDURAL_MAX_PROGRAMS - PROCEDURAL_MIN_PROGRAMS + 1) as u64) as usize;
    let mut ids: Vec<u8> = Vec::with_capacity(count);
    while ids.len() < count {
        let id = rng.next_below(u64::from(PROCEDURAL_TEMPLATE_COUNT)) as u8;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    ids.into_iter().map(template_def).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_library_is_120_and_unique() {
        let mut keys = std::collections::BTreeSet::new();
        for id in 0..PROCEDURAL_TEMPLATE_COUNT {
            assert!(keys.insert(template_key(id)));
            let d = template_def(id);
            assert!(d.cost_pp > 0 && d.duration_days >= 180);
        }
        assert_eq!(keys.len(), 120);
        assert_eq!(template_def(0).cost_pp, 60);
        assert_eq!(template_def(119).tier, 3);
    }
}
