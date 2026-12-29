//! Parity fixtures for the content pipeline (`PACK.*` provenance rows): the authored packs
//! under `content/` compile, validate every gate, hash deterministically, and reject broken
//! content rather than returning a false green.

use std::fs;
use std::path::{Path, PathBuf};

use redline_data::{PackKind, compile_dir};

fn content_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("content")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "redline-content-test-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

const BASE_WORLD: &str = r#"schema = 1
id = "core.world"
kind = "world"
version = 1
flags = ["cooperation"]
modifiers = ["oil_shock"]

[[countries]]
tag = "USA"
name = "loc:country.usa"
rank = 0
p5 = true

[[countries]]
tag = "CHN"
name = "loc:country.chn"
rank = 1
p5 = true

[[countries]]
tag = "RUS"
name = "loc:country.rus"
rank = 1
p5 = true

[[countries]]
tag = "GBR"
name = "loc:country.gbr"
rank = 2
p5 = true

[[countries]]
tag = "FRA"
name = "loc:country.fra"
rank = 2
p5 = true
"#;

fn write_base_loc(dir: &Path) {
    fs::create_dir_all(dir.join("loc")).unwrap();
    let keys = [
        "country.usa",
        "country.chn",
        "country.rus",
        "country.gbr",
        "country.fra",
        "policy.a.title",
        "policy.a.description",
        "policy.b.title",
        "policy.b.description",
        "event.e.title",
        "event.e.summary",
        "event.e.choice",
    ];
    let mut en = String::from("{\n");
    let mut es = String::from("{\n");
    for (i, k) in keys.iter().enumerate() {
        let comma = if i + 1 == keys.len() { "" } else { "," };
        en.push_str(&format!("  \"{k}\": \"Text {k}\"{comma}\n"));
        es.push_str(&format!("  \"{k}\": \"Texto {k}\"{comma}\n"));
    }
    en.push_str("}\n");
    es.push_str("}\n");
    fs::write(dir.join("loc/en.json"), en).unwrap();
    fs::write(dir.join("loc/es.json"), es).unwrap();
}

#[test]
fn parity_content_authored_packs_compile_validate_and_pin() {
    let dir = content_dir();
    let a = compile_dir(&dir).expect("content compiles");
    let b = compile_dir(&dir).expect("content compiles deterministically");
    assert_eq!(a.packs, b.packs);
    assert_eq!(a.pack_hash(), b.pack_hash());
    assert_eq!(a.pack_hash_hex(), b.pack_hash_hex());
    assert_eq!(a.manifests.manifests().len(), 7);

    // World reference table: 193 countries, 5 P5, 1,268 states, flags/modifiers declared.
    let world = a.world().expect("world pack");
    assert_eq!(world.countries.len(), 193);
    assert_eq!(world.countries.iter().filter(|c| c.p5).count(), 5);
    assert_eq!(world.states.len(), 1268);
    let tags: Vec<[u8; 3]> = world.countries.iter().map(|c| c.tag).collect();
    let generated = redline_data::mapgen::generate_states(&tags);
    assert_eq!(generated.len(), 1268);
    for (row, st) in generated.iter().zip(world.states.iter()) {
        assert_eq!(u32::from(row.id), u32::from(st.id));
        assert_eq!(u32::from(row.owner_index + 1), u32::from(st.owner.0));
        assert_eq!(row.region, st.region);
        assert_eq!(row.terrain, st.terrain);
        assert_eq!(row.gdp_share_micro, st.gdp_share_micro);
        assert_eq!(row.population, st.population);
    }
    assert!(world.flags.iter().any(|f| f.key.as_ref() == "detente"));
    assert!(
        world
            .modifiers
            .iter()
            .any(|m| m.key.as_ref() == "oil_shock")
    );
    assert_eq!(a.tag_id("USA").unwrap().0, 1);
    assert_eq!(a.tag_id("ZZZ"), None);
    assert!(a.flag_id("detente").is_some());
    assert!(a.modifier_id("oil_shock").is_some());

    // Policy DAG: 8 global nodes + 12 authored majors × 18 nodes = 224, plus 28 decisions.
    let policy_pack = a.policies().expect("policy pack");
    assert_eq!(policy_pack.kind, PackKind::Policy);
    assert_eq!(policy_pack.policies.len(), 224);
    assert_eq!(policy_pack.decisions.len(), 28);
    for major in 1..=12u16 {
        let nodes: Vec<_> = policy_pack
            .policies
            .iter()
            .filter(|p| p.major.map(|t| t.0) == Some(major))
            .collect();
        assert!(
            (18..=40).contains(&nodes.len()),
            "major {major}: {}",
            nodes.len()
        );
        assert!(nodes.iter().any(|p| p.requires.is_empty()));
    }
    let by_key = |key: &str| {
        policy_pack
            .policies
            .iter()
            .find(|p| p.key.as_ref() == key)
            .unwrap()
    };
    let industrial = by_key("industrial_strategy");
    assert_eq!(industrial.requires.len(), 2);
    assert_eq!(industrial.tier, 3);
    assert_eq!(by_key("monetary_tightening").tier, 1);
    assert_eq!(by_key("fiscal_anchor").tier, 0);
    assert!(!industrial.gate_is_always());

    // History cards: 3 era cards + 12 major cards with windows/MTTH/choices/alt/signal keys.
    let history = a.history().expect("history pack");
    assert_eq!(history.kind, PackKind::History);
    assert_eq!(history.events.len(), 15);
    for ev in &history.events {
        assert!(ev.earliest_tick < ev.latest_tick);
        assert!(ev.min_mtth_days <= ev.base_mtth_days);
        assert!(ev.base_mtth_days <= ev.max_mtth_days);
        assert!(!ev.choices.is_empty());
        assert!(ev.alt.is_some());
        assert!(!ev.signal_keys.is_empty());
        assert!(ev.signal_keys.windows(2).all(|w| w[0] <= w[1]));
    }
    // The monthly card sets weekly=false; the other 14 cards are weekly.
    let weekly = history.events.iter().filter(|e| e.weekly).count();
    assert_eq!(weekly, 14);
    // All 956 localisation keys resolved in both en and es.
    assert_eq!(a.loc_keys.len(), 956);
    for key in &a.loc_keys {
        let domain = key.strip_prefix("loc:").unwrap();
        assert!(a.locales["en"].contains_key(domain), "en missing {key}");
        assert!(a.locales["es"].contains_key(domain), "es missing {key}");
    }
    // Complete pack set: econ 12 commodities + buildings, politics 5/24/23/12, blocs,
    // tech 24 techs / 6 equipment archetypes with variants / doctrines / training levels.
    let econ = a.econ().expect("core.econ");
    assert_eq!(econ.commodities.len(), 12);
    assert_eq!(econ.buildings.len(), 8);
    let pol = a.politics().expect("core.politics");
    assert_eq!(pol.ideologies.len(), 5);
    assert_eq!(pol.subideologies.len(), 24);
    assert_eq!(pol.factions.len(), 23);
    assert_eq!(pol.laws.len(), 12);
    assert!(pol.laws.iter().all(|l| (2..=4).contains(&l.stances.len())));
    let blocs = a.blocs();
    assert_eq!(blocs.len(), 11);
    assert_eq!(blocs.iter().filter(|b| !b.regional).count(), 3);
    let tech = a.tech().expect("core.tech");
    assert_eq!(tech.techs.len(), 24);
    assert_eq!(tech.equipment.len(), 6);
    assert_eq!(tech.doctrines.len(), 7);
    assert_eq!(tech.training.len(), 4);
    for cat in [
        "energy",
        "manufacturing",
        "electronics",
        "logistics",
        "aerospace",
        "arms",
    ] {
        assert_eq!(
            tech.techs
                .iter()
                .filter(|t| t.category.as_ref() == cat)
                .count(),
            4
        );
    }
    // Every unlock reference resolves (validated by compiler; assert representative ones).
    let eq_keys: Vec<&str> = tech.equipment.iter().map(|e| e.key.as_ref()).collect();
    assert!(eq_keys.contains(&"mbt"));
    assert!(tech.techs.iter().all(|t| !t.unlocks.is_empty()));
}

trait GateExt {
    fn gate_is_always(&self) -> bool;
}
impl GateExt for redline_data::CompiledPolicy {
    fn gate_is_always(&self) -> bool {
        matches!(self.gate, redline_data::Cond::Always)
    }
}

#[test]
fn parity_content_rejects_broken_policy_dag_cycle_and_unreachable() {
    let dir = temp_dir("cycle");
    fs::write(dir.join("world.toml"), BASE_WORLD).unwrap();
    write_base_loc(&dir);
    fs::write(
        dir.join("policy.toml"),
        r#"schema = 1
id = "core.policy"
kind = "policy"
version = 1

[[policies]]
id = "a"
title = "loc:policy.a.title"
description = "loc:policy.a.description"
cost_pp = 100
duration_days = 180
requires = ["b"]
effects = []

[[policies]]
id = "b"
title = "loc:policy.b.title"
description = "loc:policy.b.description"
cost_pp = 100
duration_days = 180
requires = ["a"]
effects = []
"#,
    )
    .unwrap();
    let errs = compile_dir(&dir).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("cycle")), "{errs:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn parity_content_rejects_predicate_depth_over_8_and_bad_references() {
    let dir = temp_dir("depth");
    fs::write(dir.join("world.toml"), BASE_WORLD).unwrap();
    write_base_loc(&dir);
    // 9 nested `not` combinators around Always => depth 10 > 8.
    let mut cond = r#"{ kind = "always" }"#.to_string();
    for _ in 0..9 {
        cond = format!(r#"{{ kind = "not", of = {cond} }}"#);
    }
    let policy = format!(
        r#"schema = 1
id = "core.policy"
kind = "policy"
version = 1

[[policies]]
id = "a"
title = "loc:policy.a.title"
description = "loc:policy.a.description"
cost_pp = 100
duration_days = 180
gate = {cond}
effects = [{{ kind = "set_flag", country = "ZZZ", flag = "missing_flag" }}]
"#
    );
    fs::write(dir.join("policy.toml"), policy).unwrap();
    let errs = compile_dir(&dir).unwrap_err();
    assert!(
        errs.iter().any(|e| e.contains("predicate depth")),
        "{errs:?}"
    );
    assert!(errs.iter().any(|e| e.contains("ZZZ")), "{errs:?}");
    assert!(errs.iter().any(|e| e.contains("missing_flag")), "{errs:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn parity_content_rejects_missing_loc_bad_prose_and_non_terminating_event() {
    let dir = temp_dir("loc");
    fs::write(dir.join("world.toml"), BASE_WORLD).unwrap();
    write_base_loc(&dir);
    // Corrupt es catalogue: missing key and copied-prose marker in en.
    let en = fs::read_to_string(dir.join("loc/en.json")).unwrap();
    let en = en.replace("Text policy.a.title", "Millennium Dawn focus tree");
    fs::write(dir.join("loc/en.json"), en).unwrap();
    let es = fs::read_to_string(dir.join("loc/es.json")).unwrap();
    let es = es.replace("  \"policy.a.title\": \"Texto policy.a.title\",\n", "");
    fs::write(dir.join("loc/es.json"), es).unwrap();
    fs::write(
        dir.join("policy.toml"),
        r#"schema = 1
id = "core.policy"
kind = "policy"
version = 1

[[policies]]
id = "a"
title = "loc:policy.a.title"
description = "loc:policy.a.description"
cost_pp = 100
duration_days = 180
effects = []
"#,
    )
    .unwrap();
    let errs = compile_dir(&dir).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("missing key")), "{errs:?}");
    assert!(errs.iter().any(|e| e.contains("original-text")), "{errs:?}");
    let _ = fs::remove_dir_all(&dir);

    let dir = temp_dir("event");
    fs::write(dir.join("world.toml"), BASE_WORLD).unwrap();
    write_base_loc(&dir);
    // No choices -> never terminating; inverted window.
    fs::write(
        dir.join("history.toml"),
        r#"schema = 1
id = "core.history"
kind = "history"
version = 1

[[events]]
id = "e"
title = "loc:event.e.title"
summary = "loc:event.e.summary"
tags = ["test"]
choices = []

[events.window]
earliest = "2005-01-01"
latest = "2004-01-01"

[events.scheduling]
cadence = "weekly"
base_mtth_days = 100
min_mtth_days = 30
max_mtth_days = 300

[events.prereqs]
kind = "always"

"#,
    )
    .unwrap();
    let errs = compile_dir(&dir).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("no choices")), "{errs:?}");
    assert!(errs.iter().any(|e| e.contains("after latest")), "{errs:?}");
    let _ = fs::remove_dir_all(&dir);
}
