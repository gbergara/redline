//! `redline-tools pack validate <dir>` — pack schema/reference validation arrives with the
//! content compiler (`dzygar-data` + `rlpack`, Phase 2). Until then the tool is deliberately
//! honest: zero TOML files is a clean no-op; any TOML file is a hard failure rather than a
//! false green.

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

/// Validate every TOML pack under `dir`.
pub fn validate_dir(dir: &Path) -> Result<String, Vec<String>> {
    if !dir.is_dir() {
        return Err(vec![format!("{}: pack directory not found", dir.display())]);
    }
    let mut tomls = Vec::new();
    collect_toml(dir, &mut tomls).map_err(|e| vec![e])?;
    if tomls.is_empty() {
        return Ok(format!(
            "pack validate: 0 TOML packs under {} (content pipeline lands in Phase 2)",
            dir.display()
        ));
    }
    Err(vec![format!(
        "pack validate: {} TOML file(s) found under {} but the compiled Cond/Effect validator is not wired yet (Phase 2) — refusing a false green",
        tomls.len(),
        dir.display()
    )])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_missing_directory_is_handled_honestly() {
        let missing = std::env::temp_dir().join("redline-pack-missing-dir-xyz");
        assert!(validate_dir(&missing).is_err());

        let dir = std::env::temp_dir().join(format!("redline-pack-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("README.md"), "no toml here").unwrap();
        assert!(validate_dir(&dir).unwrap().contains("0 TOML packs"));

        fs::write(dir.join("nested").join("sample.toml"), "id = \"x\"\n").unwrap();
        let errs = validate_dir(&dir).unwrap_err();
        assert!(errs[0].contains("1 TOML file(s)"));
        let _ = fs::remove_dir_all(&dir);
    }
}
