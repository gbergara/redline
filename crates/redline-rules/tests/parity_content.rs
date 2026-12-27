//! Parity fixtures for the content pipeline (`PACK.*` provenance rows): the authored packs
//! under `content/` compile, validate every gate, hash deterministically, and reject broken
//! content rather than returning a false green.

use std::fs;
use std::path::{Path, PathBuf};

use dzygar_data::{PackKind, compile_dir};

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
    assert_eq!(a.manifests.manifests().len(), 3);

    // World reference table: 12 countries, 5 P5, flags and modifiers declared.
    let world = a.world().expect("world pack");
    assert_eq!(world.countries.len(), 12);
    assert_eq!(world.countries.iter().filter(|c| c.p5).count(), 5);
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

    // Policy DAG: 8 nodes, acyclic tiers, all reachable from roots.
    let policy_pack = a.policies().expect("policy pack");
    assert_eq!(policy_pack.kind, PackKind::Policy);
    assert_eq!(policy_pack.policies.len(), 8);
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

    // History cards: windows, MTTH bounds, choices + alt fallback, extracted signal keys.
    let history = a.history().expect("history pack");
    assert_eq!(history.kind, PackKind::History);
    assert_eq!(history.events.len(), 3);
    for ev in &history.events {
        assert!(ev.earliest_tick < ev.latest_tick);
        assert!(ev.min_mtth_days <= ev.base_mtth_days);
        assert!(ev.base_mtth_days <= ev.max_mtth_days);
        assert!(!ev.choices.is_empty());
        assert!(ev.alt.is_some());
        assert!(!ev.signal_keys.is_empty());
        assert!(ev.signal_keys.windows(2).all(|w| w[0] <= w[1]));
    }
    // The monthly card sets weekly=false; weekly cards true.
    let weekly = history.events.iter().filter(|e| e.weekly).count();
    assert_eq!(weekly, 2);
    // All 43 localisation keys resolved in both en and es.
    assert_eq!(a.loc_keys.len(), 43);
    for key in &a.loc_keys {
        let domain = key.strip_prefix("loc:").unwrap();
        assert!(a.locales["en"].contains_key(domain), "en missing {key}");
        assert!(a.locales["es"].contains_key(domain), "es missing {key}");
    }
}

trait GateExt {
    fn gate_is_always(&self) -> bool;
}
impl GateExt for dzygar_data::CompiledPolicy {
    fn gate_is_always(&self) -> bool {
        matches!(self.gate, dzygar_data::Cond::Always)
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
