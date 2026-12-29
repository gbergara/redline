//! Parity fixtures for the procedural policy-program generator (provenance `CONTENT.PROCEDURAL`):
//! 120-template library, deterministic keyed selection for the 181 non-authored nations, empty
//! sets for the 12 authored majors.

use std::collections::BTreeSet;

use redline_rules::procedural::{
    MAJOR_TAGS, PROCEDURAL_MAX_PROGRAMS, PROCEDURAL_MIN_PROGRAMS, PROCEDURAL_TEMPLATE_COUNT,
    generate_programs, is_major, template_def, template_key,
};

#[test]
fn parity_procedural_library_is_120_templates() {
    assert_eq!(PROCEDURAL_TEMPLATE_COUNT, 120);
    let mut keys = BTreeSet::new();
    for id in 0..PROCEDURAL_TEMPLATE_COUNT {
        assert!(keys.insert(template_key(id)));
        let d = template_def(id);
        assert!(d.cost_pp >= 60 && d.cost_pp <= 60 + 60 + 30);
        assert!(d.duration_days >= 180 && d.duration_days <= 360);
        assert!(d.tier < 4 && d.domain < 6 && d.variant < 5);
    }
    assert_eq!(keys.len(), 120);
}

#[test]
fn parity_procedural_193_nations_generation_is_deterministic_and_bounded() {
    let dir = redline_data::repo_content_dir();
    let content = redline_data::compile_dir(&dir).expect("content compiles");
    let world = content.world().expect("world pack");
    assert_eq!(world.countries.len(), 193);
    let mut majors = 0;
    let mut minors = 0;
    let mut seen_sets = BTreeSet::new();
    let mut used_templates = BTreeSet::new();
    for c in &world.countries {
        let tag = c.tag;
        if is_major(&tag) {
            majors += 1;
            assert!(generate_programs(&tag, 42).is_empty());
            continue;
        }
        minors += 1;
        let programs = generate_programs(&tag, 42);
        assert!(
            programs.len() >= PROCEDURAL_MIN_PROGRAMS && programs.len() <= PROCEDURAL_MAX_PROGRAMS,
            "tag {tag:?}: {} programs",
            programs.len()
        );
        let ids: Vec<u8> = programs.iter().map(|p| p.template_id).collect();
        let unique: BTreeSet<u8> = ids.iter().copied().collect();
        assert_eq!(ids.len(), unique.len(), "duplicate template for {tag:?}");
        // Deterministic repetition.
        assert_eq!(programs, generate_programs(&tag, 42));
        // Seed sensitivity: another scenario seed changes at least some selections (checked
        // globally below); every template id valid.
        for &id in &ids {
            assert!(id < PROCEDURAL_TEMPLATE_COUNT);
            used_templates.insert(id);
        }
        seen_sets.insert(ids);
    }
    assert_eq!(majors, 12);
    assert_eq!(minors, 181);
    assert_eq!(MAJOR_TAGS.len(), 12);
    // No two minors share an identical program set, and the 181 minors cover a broad slice of
    // the 120-template library.
    assert_eq!(seen_sets.len(), 181);
    assert!(
        used_templates.len() >= 100,
        "coverage {}",
        used_templates.len()
    );
    // Different scenario seed changes selections for most nations.
    let changed = world
        .countries
        .iter()
        .filter(|c| !is_major(&c.tag))
        .filter(|c| generate_programs(&c.tag, 42) != generate_programs(&c.tag, 43))
        .count();
    assert!(changed > 150, "seed changes {changed}/181");
}
