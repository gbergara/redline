//! `redline-tools pack validate <dir>` / `pack build <dir> --out DIR` — the `rlpack` entry
//! points over the `redline-data` TOML compiler. Validation is the real compile: schema,
//! references, predicate depth ≤ 8, policy-DAG acyclicity + reachability, event windows/MTTH,
//! termination caps, loc key parity (en/es) and original-text sanity. Nothing here can print a
//! false green: zero TOML files is an explicit no-op, any TOML file goes through the compiler.

use std::fs;
use std::path::{Path, PathBuf};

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

fn summary(content: &redline_data::CompiledContent) -> String {
    let policies: usize = content.packs.iter().map(|p| p.policies.len()).sum();
    let events: usize = content.packs.iter().map(|p| p.events.len()).sum();
    let countries = content.world().map_or(0, |w| w.countries.len());
    format!(
        "{} packs ({} countries, {} policies, {} events, {} loc keys), pack_hash {}",
        content.packs.len(),
        countries,
        policies,
        events,
        content.loc_keys.len(),
        content.pack_hash_hex()
    )
}

/// Validate every TOML pack under `dir` by compiling it end-to-end.
pub fn validate_dir(dir: &Path) -> Result<String, Vec<String>> {
    if !dir.is_dir() {
        return Err(vec![format!("{}: pack directory not found", dir.display())]);
    }
    let mut tomls = Vec::new();
    collect_toml(dir, &mut tomls).map_err(|e| vec![e])?;
    if tomls.is_empty() {
        return Ok(format!(
            "pack validate: 0 TOML packs under {} (nothing to compile)",
            dir.display()
        ));
    }
    let content = redline_data::compile_dir(dir)?;
    Ok(format!("pack validate ok: {}", summary(&content)))
}

/// Compile and write deterministic `.rlpack` files plus `packset.json` into `out`.
pub fn build_dir(dir: &Path, out: &Path) -> Result<String, Vec<String>> {
    if !dir.is_dir() {
        return Err(vec![format!("{}: pack directory not found", dir.display())]);
    }
    let mut tomls = Vec::new();
    collect_toml(dir, &mut tomls).map_err(|e| vec![e])?;
    if tomls.is_empty() {
        return Err(vec![format!("{}: no TOML packs to build", dir.display())]);
    }
    let (content, files) = redline_data::build_dir(dir, out)?;
    Ok(format!(
        "pack build ok: wrote {} file(s) to {} — {}",
        files.len(),
        out.display(),
        summary(&content)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("redline-pack-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn empty_or_missing_directory_is_handled_honestly() {
        let missing = std::env::temp_dir().join("redline-pack-missing-dir-xyz");
        assert!(validate_dir(&missing).is_err());

        let dir = temp_dir("empty");
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("README.md"), "no toml here").unwrap();
        assert!(validate_dir(&dir).unwrap().contains("0 TOML packs"));

        // A TOML file is not silently accepted: the compiler rejects a bare id with no schema/kind.
        fs::write(dir.join("nested").join("sample.toml"), "id = \"x\"\n").unwrap();
        let errs = validate_dir(&dir).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("TOML schema error")),
            "{errs:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_content_compiles_and_builds_deterministically() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("content");
        let msg = validate_dir(&root).unwrap();
        assert!(msg.contains("7 packs"), "{msg}");
        assert!(msg.contains("193 countries"), "{msg}");
        assert!(msg.contains("224 policies"), "{msg}");
        assert!(msg.contains("15 events"), "{msg}");
        assert!(msg.contains("956 loc keys"), "{msg}");

        let out1 = temp_dir("build1");
        let out2 = temp_dir("build2");
        let m1 = build_dir(&root, &out1).unwrap();
        let m2 = build_dir(&root, &out2).unwrap();
        let tail = |m: &str| m.split(" — ").nth(1).unwrap_or("").to_string();
        assert_eq!(tail(&m1), tail(&m2));
        assert_eq!(
            fs::read_to_string(out1.join("packset.json")).unwrap(),
            fs::read_to_string(out2.join("packset.json")).unwrap()
        );
        assert_eq!(
            fs::read(out1.join("core.world.rlpack")).unwrap(),
            fs::read(out2.join("core.world.rlpack")).unwrap()
        );
        assert!(out1.join("core.policy.rlpack").is_file());
        assert!(out1.join("core.history.rlpack").is_file());
        let _ = fs::remove_dir_all(&out1);
        let _ = fs::remove_dir_all(&out2);
    }

    #[test]
    fn example_alt_history_pack_validates_and_builds_deterministically() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("alt-history");
        let msg = validate_dir(&root).unwrap();
        assert!(msg.contains("2 packs"), "{msg}");
        assert!(msg.contains("7 countries"), "{msg}");
        assert!(msg.contains("2 events"), "{msg}");
        assert!(msg.contains("17 loc keys"), "{msg}");

        let out1 = temp_dir("alt-build1");
        let out2 = temp_dir("alt-build2");
        let m1 = build_dir(&root, &out1).unwrap();
        let m2 = build_dir(&root, &out2).unwrap();
        let tail = |m: &str| m.split(" — ").nth(1).unwrap_or("").to_string();
        assert_eq!(tail(&m1), tail(&m2));
        assert_eq!(
            fs::read_to_string(out1.join("packset.json")).unwrap(),
            fs::read_to_string(out2.join("packset.json")).unwrap()
        );
        assert!(out1.join("alt.world.rlpack").is_file());
        assert!(out1.join("alt.history.rlpack").is_file());
        assert_eq!(
            fs::read(out1.join("alt.history.rlpack")).unwrap(),
            fs::read(out2.join("alt.history.rlpack")).unwrap()
        );
        let _ = fs::remove_dir_all(&out1);
        let _ = fs::remove_dir_all(&out2);
    }

    #[test]
    fn broken_packs_fail_loudly() {
        let dir = temp_dir("broken");
        fs::create_dir_all(dir.join("loc")).unwrap();
        fs::write(dir.join("loc/en.json"), r#"{"loc.x":"Text"}"#).unwrap();
        fs::write(dir.join("loc/es.json"), r#"{"loc.x":"Texto"}"#).unwrap();
        fs::write(
            dir.join("world.toml"),
            r#"schema = 1
id = "core.world"
kind = "world"
version = 1
flags = []
modifiers = []
[[countries]]
tag = "USA"
name = "loc:x"
rank = 0
p5 = true
"#,
        )
        .unwrap();
        // Only one P5: the world reference table rejects it.
        let errs = validate_dir(&dir).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("exactly 5")), "{errs:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}
