//! `redline-tools provenance check` — audit `docs/provenance.md` against the source tree.
//!
//! Checks:
//! 1. Every formula identifier referenced in `docs/provenance.md` or in a Rust comment under
//!    the code directory has a row in the provenance table (ranges expand to their members).
//! 2. Every provenance row has the five required columns non-empty.
//! 3. Every `file.rs::test_fn` fixture pointer in the table resolves to a real `fn` in that
//!    file under the scanned tree (a trailing `*` is a prefix wildcard).
//!
//! The code scan deliberately reads only comments (`// ...`): identifiers are authoring
//! metadata, not runtime strings, and this keeps tool tests from flagging their own fixtures.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// True when `c` can continue an identifier segment.
fn is_seg(c: char) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'
}

/// Extract dotted formula identifiers (uppercase prefix, dot, uppercase name) from text.
pub fn formula_ids_in(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_uppercase() {
            i += 1;
            continue;
        }
        // Boundary check before the first letter.
        if i > 0
            && (chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_' || chars[i - 1] == '.')
        {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && is_seg(chars[i]) {
            i += 1;
        }
        if i >= chars.len() || chars[i] != '.' {
            i = start + 1;
            continue;
        }
        // First segment must contain at least one uppercase letter (guaranteed by start).
        i += 1;
        let name_start = i;
        if i >= chars.len() || !chars[i].is_ascii_uppercase() {
            i = start + 1;
            continue;
        }
        while i < chars.len() && is_seg(chars[i]) {
            i += 1;
        }
        if i == name_start {
            i = start + 1;
            continue;
        }
        // Boundary after the second segment.
        if i < chars.len()
            && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
        {
            // Extend past a third dotted segment or skip a malformed token entirely.
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            continue;
        }
        out.push(chars[start..i].iter().collect());
    }
    out
}

/// Parse the FormulaId cell of a provenance row into concrete ids. Supports backticked ids,
/// comma-separated lists and ranges such as `FIXED.O1–O5` (en dash or hyphen).
pub fn parse_id_cell(cell: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for (i, part) in cell.split('`').enumerate() {
        if i % 2 == 0 {
            continue;
        }
        let span = part.trim();
        if span.is_empty() {
            continue;
        }
        for piece in span.split(',') {
            let piece = piece.trim();
            if piece.is_empty() {
                continue;
            }
            let range = piece
                .split_once('–')
                .or_else(|| piece.split_once(" - "))
                .or_else(|| piece.split_once('-'));
            if let Some((left, right)) = range {
                let left = left.trim();
                let right = right.trim();
                if let Some((prefix, start)) = left.rsplit_once('.') {
                    let lead: String = start.chars().take_while(|c| !c.is_ascii_digit()).collect();
                    let digits: String = start.chars().skip(lead.len()).collect();
                    let end_digits: String = right
                        .chars()
                        .rev()
                        .take_while(|c| c.is_ascii_digit())
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    let end_lead: String =
                        right.chars().take_while(|c| !c.is_ascii_digit()).collect();
                    if !digits.is_empty()
                        && !end_digits.is_empty()
                        && (end_lead.is_empty() || end_lead == lead)
                    {
                        if let (Ok(a), Ok(b)) = (digits.parse::<u32>(), end_digits.parse::<u32>()) {
                            if a <= b && b - a <= 100 {
                                for n in a..=b {
                                    ids.push(format!("{prefix}.{lead}{n}"));
                                }
                                continue;
                            }
                        }
                    }
                }
            }
            ids.extend(formula_ids_in(piece));
        }
    }
    ids
}

fn split_cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().to_string()).collect()
}

fn is_separator(row: &[String]) -> bool {
    !row.is_empty()
        && row
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
}

fn extract_file_refs(cell: &str) -> Vec<(String, String)> {
    let mut refs = Vec::new();
    for (i, part) in cell.split('`').enumerate() {
        if i % 2 == 0 {
            continue;
        }
        if let Some((file, func)) = part.trim().split_once("::") {
            let file = file.trim();
            let func = func.trim();
            if file.ends_with(".rs") && !func.is_empty() {
                refs.push((file.to_string(), func.to_string()));
            }
        }
    }
    refs
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut paths: Vec<_> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if matches!(name, "target" | ".git" | "node_modules" | "redline-tools") {
            // redline-tools is the audit tool itself; its test fixtures live in string literals.
            continue;
        }
        if path.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn fn_names(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in text.lines() {
        let t = line.trim();
        let rest = t
            .strip_prefix("pub fn ")
            .or_else(|| t.strip_prefix("fn "))
            .or_else(|| {
                // Methods/associated functions: `pub const fn` / `pub async fn`.
                t.strip_prefix("pub const fn ")
                    .or_else(|| t.strip_prefix("const fn "))
            });
        if let Some(rest) = rest {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                out.insert(name);
            }
        }
    }
    out
}

struct Row {
    ids: Vec<String>,
    fixture: String,
}

fn parse_rows(text: &str, errors: &mut Vec<String>) -> Vec<Row> {
    let mut rows = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        if !lines[i].trim_start().starts_with('|') {
            i += 1;
            continue;
        }
        let mut block: Vec<Vec<String>> = Vec::new();
        while i < lines.len() && lines[i].trim_start().starts_with('|') {
            block.push(split_cells(lines[i]));
            i += 1;
        }
        if block.len() < 2 {
            continue;
        }
        let header: Vec<String> = block[0].iter().map(|c| c.to_ascii_lowercase()).collect();
        let Some(id_col) = header.iter().position(|h| h == "formulaid") else {
            continue;
        };
        if header.len() < 5 {
            errors.push(format!(
                "provenance table has {} columns; expected FormulaId, Formula/constant, Value, Source, Fixture",
                header.len()
            ));
            continue;
        }
        let fixture_col = header
            .iter()
            .position(|h| h.starts_with("fixture"))
            .unwrap_or(header.len() - 1);
        for row in block.iter().skip(1) {
            if is_separator(row) {
                continue;
            }
            let mut cells = row.clone();
            cells.resize(header.len().max(cells.len()), String::new());
            let id_cell = cells.get(id_col).cloned().unwrap_or_default();
            let ids = parse_id_cell(&id_cell);
            if ids.is_empty() {
                errors.push(format!("provenance row has no FormulaId: {row:?}"));
            }
            for (idx, header_name) in header.iter().enumerate().skip(1) {
                let empty = cells.get(idx).map(|c| c.trim().is_empty()).unwrap_or(true);
                if empty {
                    errors.push(format!(
                        "provenance row {:?}: empty {} column",
                        ids.first().cloned().unwrap_or_else(|| id_cell.clone()),
                        header_name
                    ));
                }
            }
            let fixture = cells.get(fixture_col).cloned().unwrap_or_default();
            rows.push(Row { ids, fixture });
        }
    }
    rows
}

/// Run the provenance audit. Returns a human summary on success or a list of errors.
pub fn check(provenance_path: &Path, code_dir: &Path) -> Result<String, Vec<String>> {
    let text = match fs::read_to_string(provenance_path) {
        Ok(t) => t,
        Err(e) => return Err(vec![format!("{}: {e}", provenance_path.display())]),
    };
    let mut errors = Vec::new();
    let rows = parse_rows(&text, &mut errors);
    if rows.is_empty() {
        errors.push(format!(
            "{}: no provenance table with a FormulaId column found",
            provenance_path.display()
        ));
    }

    let mut documented = BTreeSet::new();
    for row in &rows {
        for id in &row.ids {
            if !documented.insert(id.clone()) {
                errors.push(format!("duplicate FormulaId row {id}"));
            }
        }
    }

    // References in the provenance document itself (prose) must be documented.
    let mut refs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for id in formula_ids_in(&text) {
        refs.entry(id)
            .or_default()
            .insert(provenance_path.display().to_string());
    }

    // References in Rust comments under the code directory.
    let mut files = Vec::new();
    if let Err(e) = collect_rs_files(code_dir, &mut files) {
        errors.push(e);
    }
    let mut by_name: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in &files {
        let source = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                errors.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        by_name.entry(name).or_default().push(source.clone());
        for (line_no, line) in source.lines().enumerate() {
            let Some(comment) = line.find("//").map(|idx| &line[idx..]) else {
                continue;
            };
            for id in formula_ids_in(comment) {
                refs.entry(id)
                    .or_default()
                    .insert(format!("{}:{}", path.display(), line_no + 1));
            }
        }
    }

    for (id, locations) in &refs {
        if !documented.contains(id) {
            let where_text: Vec<&str> = locations.iter().take(3).map(String::as_str).collect();
            errors.push(format!(
                "FormulaId {id} is referenced but has no provenance row ({})",
                where_text.join(", ")
            ));
        }
    }

    // Every fixture pointer file.rs::fn must resolve in a scanned .rs file.
    let fn_index: BTreeMap<&str, Vec<BTreeSet<String>>> = by_name
        .iter()
        .map(|(k, sources)| (k.as_str(), sources.iter().map(|s| fn_names(s)).collect()))
        .collect();
    let mut fixture_pointers = 0usize;
    for row in &rows {
        for (file, func) in extract_file_refs(&row.fixture) {
            fixture_pointers += 1;
            let label = row
                .ids
                .first()
                .cloned()
                .unwrap_or_else(|| row.fixture.clone());
            let Some(files) = fn_index.get(file.as_str()) else {
                errors.push(format!(
                    "provenance row {label}: fixture file {file} not found in {}",
                    code_dir.display()
                ));
                continue;
            };
            let wildcard = func.strip_suffix('*');
            let found = files.iter().any(|fns| match wildcard {
                Some(prefix) => fns.iter().any(|n| n.starts_with(prefix)),
                None => fns.contains(&func),
            });
            if !found {
                errors.push(format!(
                    "provenance row {label}: fixture {file}::{func} is not a function in that file"
                ));
            }
        }
    }

    errors.sort();
    errors.dedup();
    if errors.is_empty() {
        Ok(format!(
            "provenance check ok: {} FormulaIds across {} rows, {} code/doc references, {} fixture pointers verified",
            documented.len(),
            rows.len(),
            refs.len(),
            fixture_pointers
        ))
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "redline-provenance-test-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        dir
    }

    const SAMPLE_DOC: &str = "\
# Provenance

| FormulaId | Formula / constant | Value | Source | Fixture |
|---|---|---|---|---|
| `TEST.ALPHA` | alpha rule | 1 | authored | `parity_x.rs::test_alpha` |
| `TEST.RANGE1–RANGE3` | ranged rows | 3 | authored | `parity_x.rs::test_alpha` |
";

    fn write_fixture(dir: &Path) {
        fs::write(
            dir.join("src").join("rules.rs"),
            "/// TEST.ALPHA — documented formula.\n/// TEST.RANGE2 — covered by the range row.\npub fn alpha() {}\n",
        )
        .unwrap();
        fs::create_dir_all(dir.join("tests")).unwrap();
        fs::write(
            dir.join("tests").join("parity_x.rs"),
            "#[test]\nfn test_alpha() {}\n",
        )
        .unwrap();
    }

    #[test]
    fn id_scanner_extracts_dotted_formula_ids_only() {
        assert_eq!(
            formula_ids_in(
                "/// INFL.POOL — pool; see ECON.INTEREST_RATE, not phase.economy or a.b"
            ),
            vec!["INFL.POOL".to_string(), "ECON.INTEREST_RATE".to_string()]
        );
        assert_eq!(formula_ids_in("FIXED.* and INFL.*"), Vec::<String>::new());
        assert_eq!(
            parse_id_cell("`FIXED.O1–O5`"),
            vec![
                "FIXED.O1".to_string(),
                "FIXED.O2".to_string(),
                "FIXED.O3".to_string(),
                "FIXED.O4".to_string(),
                "FIXED.O5".to_string()
            ]
        );
        assert_eq!(
            parse_id_cell("`ECON.A`, `ECON.B`"),
            vec!["ECON.A".to_string(), "ECON.B".to_string()]
        );
    }

    #[test]
    fn valid_doc_and_code_pass() {
        let dir = temp_dir("ok");
        write_fixture(&dir);
        let doc = dir.join("provenance.md");
        fs::write(&doc, SAMPLE_DOC).unwrap();
        let msg = check(&doc, &dir).unwrap();
        assert!(msg.contains("provenance check ok: 4 FormulaIds"), "{msg}");
        assert!(msg.contains("2 fixture pointers"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_row_missing_fixture_and_empty_column_fail() {
        let dir = temp_dir("fail");
        write_fixture(&dir);
        let doc = dir.join("provenance.md");
        fs::write(&doc, SAMPLE_DOC).unwrap();

        // Reference in a comment with no row.
        fs::write(
            dir.join("src").join("rules.rs"),
            "/// TEST.ALPHA ok.\n/// TEST.MISSING — undocumented.\npub fn alpha() {}\n",
        )
        .unwrap();
        let errs = check(&doc, &dir).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.contains("TEST.MISSING") && e.contains("no provenance row")),
            "{errs:?}"
        );

        // Stale fixture pointer.
        fs::write(
            dir.join("src").join("rules.rs"),
            "/// TEST.ALPHA ok.\npub fn alpha() {}\n",
        )
        .unwrap();
        let stale = SAMPLE_DOC.replacen("parity_x.rs::test_alpha", "parity_x.rs::gone", 1);
        fs::write(&doc, stale).unwrap();
        let errs = check(&doc, &dir).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("fixture parity_x.rs::gone")),
            "{errs:?}"
        );

        // Empty source cell.
        fs::write(&doc, SAMPLE_DOC).unwrap();
        let blank = fs::read_to_string(&doc)
            .unwrap()
            .replacen("| 1 | authored |", "| 1 |  |", 1);
        fs::write(&doc, blank).unwrap();
        let errs = check(&doc, &dir).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("empty source column")),
            "{errs:?}"
        );

        // Wildcard fixture pointers prefix-match.
        let wild = SAMPLE_DOC.replacen("parity_x.rs::test_alpha", "parity_x.rs::test_*", 1);
        fs::write(&doc, wild).unwrap();
        assert!(check(&doc, &dir).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_provenance_doc_and_crates_pass() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let msg = check(&root.join("docs/provenance.md"), &root.join("crates")).unwrap();
        assert!(msg.contains("provenance check ok"));
    }
}
