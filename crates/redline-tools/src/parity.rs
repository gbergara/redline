//! `redline-tools parity report` — parse `docs/parity.md` and every parity fixture under the
//! scan root (`crates/**/tests/parity_*.rs`, currently redline-rules and redline-ai), verify
//! every evidence pointer resolves to a real `#[test]` function, and report green/pending
//! coverage per release tier and formula card.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

pub const EXPECTED_V1_0: usize = 35;
pub const EXPECTED_V1_0_CORE: usize = 3;
pub const EXPECTED_V1_X: usize = 13;
pub const EXPECTED_CARDS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestRef {
    pub file: String,
    pub func: String,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub family: String,
    pub mechanic: String,
    pub tier: String,
    pub parity: String,
    pub rule: String,
    pub status: String,
    pub evidence: String,
    pub notes: String,
    pub refs: Vec<TestRef>,
}

#[derive(Clone, Debug)]
pub struct Card {
    pub card: String,
    pub name: String,
    pub status: String,
    pub evidence: String,
    pub notes: String,
    pub refs: Vec<TestRef>,
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Coverage {
    pub green: usize,
    pub pending: usize,
    pub spec: usize,
}

impl Coverage {
    pub fn total(&self) -> usize {
        self.green + self.pending + self.spec
    }

    fn add(&mut self, status: &str) {
        match status {
            "green" => self.green += 1,
            "pending" => self.pending += 1,
            "spec" => self.spec += 1,
            _ => {}
        }
    }
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub v1_0: Coverage,
    pub v1_0_core: Coverage,
    pub v1_x: Coverage,
    pub cards: Coverage,
}

impl Summary {
    /// v1.0 scope = the 35 v1.0 rows + the 3 split-row v1.0 cores.
    pub fn v1_0_scope(&self) -> Coverage {
        Coverage {
            green: self.v1_0.green + self.v1_0_core.green,
            pending: self.v1_0.pending + self.v1_0_core.pending,
            spec: self.v1_0.spec + self.v1_0_core.spec,
        }
    }

    pub fn pending_v1_0(&self) -> usize {
        self.v1_0.pending + self.v1_0.spec + self.v1_0_core.pending + self.v1_0_core.spec
    }
}

pub struct Report {
    pub rows: Vec<Row>,
    pub cards: Vec<Card>,
    pub tests: BTreeMap<String, BTreeSet<String>>,
    pub errors: Vec<String>,
}

impl Report {
    pub fn summary(&self) -> Summary {
        let mut s = Summary::default();
        for r in &self.rows {
            let bucket = match r.tier.as_str() {
                "v1.0" => &mut s.v1_0,
                "v1.0-core" => &mut s.v1_0_core,
                "v1.x" => &mut s.v1_x,
                _ => continue,
            };
            bucket.add(&r.status);
        }
        for c in &self.cards {
            s.cards.add(&c.status);
        }
        s
    }

    pub fn pending_v1_0_rows(&self) -> Vec<&Row> {
        self.rows
            .iter()
            .filter(|r| matches!(r.tier.as_str(), "v1.0" | "v1.0-core") && r.status != "green")
            .collect()
    }
}

fn split_cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().to_string()).collect()
}

fn table_blocks(text: &str) -> Vec<Vec<Vec<String>>> {
    let mut blocks = Vec::new();
    let mut current: Vec<Vec<String>> = Vec::new();
    for line in text.lines() {
        if line.trim_start().starts_with('|') {
            current.push(split_cells(line));
        } else if !current.is_empty() {
            blocks.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }
    blocks
}

fn is_separator(row: &[String]) -> bool {
    !row.is_empty()
        && row
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
}

fn col(header: &[String], pred: impl Fn(&str) -> bool) -> Option<usize> {
    header.iter().position(|h| pred(&h.to_ascii_lowercase()))
}

fn extract_backticked_refs(cell: &str) -> Vec<TestRef> {
    let mut refs = Vec::new();
    for (i, part) in cell.split('`').enumerate() {
        if i % 2 == 0 {
            continue;
        }
        let span = part.trim();
        if let Some((file, func)) = span.split_once("::") {
            let file = file.trim();
            let func = func.trim();
            if file.ends_with(".rs") && !func.is_empty() {
                refs.push(TestRef {
                    file: file.to_string(),
                    func: func.to_string(),
                });
            }
        }
    }
    refs
}

fn extract_fn_name(line: &str) -> Option<String> {
    let t = line.trim();
    let rest = t
        .strip_prefix("pub fn ")
        .or_else(|| t.strip_prefix("fn "))?;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if name.is_empty() { None } else { Some(name) }
}

fn collect_parity_files(root: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let mut paths: Vec<_> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if matches!(name, "target" | ".git" | "node_modules") {
            continue;
        }
        if path.is_dir() {
            collect_parity_files(&path, out)?;
        } else if name.starts_with("parity_") && name.ends_with(".rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn test_fns_in(text: &str) -> BTreeSet<String> {
    let mut fns = BTreeSet::new();
    let mut pending_test = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("#[test]") {
            pending_test = true;
            continue;
        }
        if let Some(fn_name) = extract_fn_name(trimmed) {
            if pending_test {
                fns.insert(fn_name);
            }
            pending_test = false;
        } else if trimmed.starts_with("fn ") || trimmed.starts_with("pub fn ") {
            pending_test = false;
        }
    }
    fns
}

/// Collect `#[test] fn ...` names from every `parity_*.rs` file found under `tests_root`.
/// `tests_root` may be a single tests directory (`crates/redline-rules/tests`) or a tree root
/// (`crates`) spanning multiple crates such as `redline-rules` and `redline-ai`.
pub fn collect_parity_tests(
    tests_root: &Path,
) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    if !tests_root.is_dir() {
        return Err(format!(
            "{}: tests directory not found",
            tests_root.display()
        ));
    }
    let mut files = Vec::new();
    collect_parity_files(tests_root, &mut files)?;
    let mut out = BTreeMap::new();
    for path in files {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let fns = test_fns_in(&text);
        if out.insert(name.to_string(), fns).is_some() {
            return Err(format!(
                "{}: duplicate parity fixture file name {name} (evidence pointers use basenames)",
                path.display()
            ));
        }
    }
    Ok(out)
}

fn validate_refs(
    label: &str,
    refs: &[TestRef],
    tests: &BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<String>,
) -> usize {
    let mut valid = 0;
    for r in refs {
        match tests.get(&r.file) {
            None => errors.push(format!(
                "{label}: evidence {}::{} points at an unknown parity fixture file",
                r.file, r.func
            )),
            Some(fns) if !fns.contains(&r.func) => errors.push(format!(
                "{label}: evidence {}::{} is not a #[test] in that file",
                r.file, r.func
            )),
            Some(_) => valid += 1,
        }
    }
    valid
}

fn parse_doc(text: &str, tests: &BTreeMap<String, BTreeSet<String>>) -> Report {
    let mut rows = Vec::new();
    let mut cards = Vec::new();
    let mut errors = Vec::new();

    for block in table_blocks(text) {
        if block.len() < 2 {
            continue;
        }
        let header: Vec<String> = block[0].iter().map(|c| c.to_ascii_lowercase()).collect();
        let data_rows: Vec<&Vec<String>> = block[1..].iter().filter(|r| !is_separator(r)).collect();
        let has_mechanic = header.iter().any(|h| h.contains("mechanic"));
        let has_tier = header.iter().any(|h| h == "tier");
        let has_formula_card = header.iter().any(|h| h.contains("formula card"));

        if has_mechanic && has_tier {
            let (
                Some(family_i),
                Some(mechanic_i),
                Some(tier_i),
                Some(parity_i),
                Some(rule_i),
                Some(status_i),
                Some(evidence_i),
            ) = (
                col(&header, |h| h == "family"),
                col(&header, |h| h == "mechanic"),
                col(&header, |h| h == "tier"),
                col(&header, |h| h == "parity"),
                col(&header, |h| h.contains("parity rule")),
                col(&header, |h| h == "status"),
                col(&header, |h| h == "evidence"),
            )
            else {
                errors.push(
                    "parity matrix table is missing a required column (Family, Mechanic, Tier, Parity, Parity rule, Status, Evidence)"
                        .into(),
                );
                continue;
            };
            let notes_i = col(&header, |h| h == "notes");
            let cell = |r: &Vec<String>, i: usize| r.get(i).cloned().unwrap_or_default();
            for r in data_rows {
                let mechanic = cell(r, mechanic_i);
                let label = if mechanic.is_empty() {
                    "parity row with empty mechanic".to_string()
                } else {
                    format!("parity row {mechanic:?}")
                };
                let tier = cell(r, tier_i).to_ascii_lowercase();
                if !matches!(tier.as_str(), "v1.0" | "v1.0-core" | "v1.x") {
                    errors.push(format!("{label}: unknown tier {tier:?}"));
                }
                let parity = cell(r, parity_i).to_ascii_uppercase();
                if !matches!(parity.as_str(), "FULL" | "EQUIV") {
                    errors.push(format!("{label}: unknown parity badge {parity:?}"));
                }
                let status = cell(r, status_i).to_ascii_lowercase();
                if !matches!(status.as_str(), "green" | "pending" | "spec") {
                    errors.push(format!("{label}: unknown status {status:?}"));
                }
                for (name, value) in [
                    ("family", cell(r, family_i)),
                    ("parity rule", cell(r, rule_i)),
                    ("evidence", cell(r, evidence_i)),
                ] {
                    if value.is_empty() {
                        errors.push(format!("{label}: empty {name} column"));
                    }
                }
                let evidence = cell(r, evidence_i);
                let refs = extract_backticked_refs(&evidence);
                let valid = validate_refs(&label, &refs, tests, &mut errors);
                if status == "green" && valid == 0 {
                    errors.push(format!(
                        "{label}: green row must cite at least one passing parity fixture"
                    ));
                }
                rows.push(Row {
                    family: cell(r, family_i),
                    mechanic,
                    tier,
                    parity,
                    rule: cell(r, rule_i),
                    status,
                    evidence,
                    notes: notes_i.map(|i| cell(r, i)).unwrap_or_default(),
                    refs,
                });
            }
        } else if has_formula_card {
            let (Some(card_i), Some(name_i), Some(status_i), Some(evidence_i)) = (
                col(&header, |h| h == "card"),
                col(&header, |h| h.contains("formula card")),
                col(&header, |h| h == "status"),
                col(&header, |h| h == "evidence"),
            ) else {
                errors.push(
                    "formula-card table is missing a required column (Card, Formula card, Status, Evidence)"
                        .into(),
                );
                continue;
            };
            let notes_i = col(&header, |h| h == "notes");
            let cell = |r: &Vec<String>, i: usize| r.get(i).cloned().unwrap_or_default();
            for r in data_rows {
                let card = cell(r, card_i);
                let name = cell(r, name_i);
                let label = format!("formula card {card:?}");
                let status = cell(r, status_i).to_ascii_lowercase();
                if !matches!(status.as_str(), "green" | "pending" | "spec") {
                    errors.push(format!("{label}: unknown status {status:?}"));
                }
                if name.is_empty() {
                    errors.push(format!("{label}: empty formula card name"));
                }
                let evidence = cell(r, evidence_i);
                let refs = extract_backticked_refs(&evidence);
                let valid = validate_refs(&label, &refs, tests, &mut errors);
                if status == "green" && valid == 0 {
                    errors.push(format!(
                        "{label}: green card must cite at least one passing parity fixture"
                    ));
                }
                cards.push(Card {
                    card,
                    name,
                    status,
                    evidence,
                    notes: notes_i.map(|i| cell(r, i)).unwrap_or_default(),
                    refs,
                });
            }
        }
    }

    if rows.is_empty() {
        errors
            .push("no parity matrix table found (expected columns Mechanic, Tier, Status)".into());
    }
    if cards.is_empty() {
        errors.push("no formula-card table found (expected column Formula card)".into());
    }

    // Duplicate mechanics are a copy/paste smell.
    let mut seen = BTreeSet::new();
    for r in &rows {
        if !seen.insert(r.mechanic.clone()) {
            errors.push(format!("duplicate mechanic row {:?}", r.mechanic));
        }
    }

    let count_tier = |tier: &str| rows.iter().filter(|r| r.tier == tier).count();
    let n_v1_0 = count_tier("v1.0");
    let n_core = count_tier("v1.0-core");
    let n_v1_x = count_tier("v1.x");
    if n_v1_0 != EXPECTED_V1_0 || n_core != EXPECTED_V1_0_CORE || n_v1_x != EXPECTED_V1_X {
        errors.push(format!(
            "parity matrix counts must be {EXPECTED_V1_0} v1.0 + {EXPECTED_V1_0_CORE} v1.0-core + {EXPECTED_V1_X} v1.x; found {n_v1_0} + {n_core} + {n_v1_x}"
        ));
    }
    if cards.len() != EXPECTED_CARDS {
        errors.push(format!(
            "formula-card table must have {EXPECTED_CARDS} cards; found {}",
            cards.len()
        ));
    }
    let mut card_ids = BTreeSet::new();
    for c in &cards {
        let n: Result<u32, _> = c.card.parse();
        match n {
            Ok(n) if (1..=EXPECTED_CARDS as u32).contains(&n) => {
                if !card_ids.insert(n) {
                    errors.push(format!("duplicate formula card number {n}"));
                }
            }
            _ => errors.push(format!("invalid formula card number {:?}", c.card)),
        }
    }

    let mut report = Report {
        rows,
        cards,
        tests: tests.clone(),
        errors,
    };
    // Stable output ordering by tier then original document order (already preserved).
    report.errors.sort();
    report.errors.dedup();
    report
}

pub fn build_report(doc_path: &Path, tests_dir: &Path) -> Report {
    let tests = match collect_parity_tests(tests_dir) {
        Ok(t) => t,
        Err(e) => {
            return Report {
                rows: Vec::new(),
                cards: Vec::new(),
                tests: BTreeMap::new(),
                errors: vec![e],
            };
        }
    };
    match fs::read_to_string(doc_path) {
        Ok(text) => parse_doc(&text, &tests),
        Err(e) => Report {
            rows: Vec::new(),
            cards: Vec::new(),
            tests,
            errors: vec![format!("{}: {e}", doc_path.display())],
        },
    }
}

fn coverage_json(c: &Coverage) -> Value {
    json!({
        "green": c.green,
        "pending": c.pending,
        "spec": c.spec,
        "total": c.total(),
    })
}

pub fn report_json(report: &Report) -> String {
    let s = report.summary();
    let scope = s.v1_0_scope();
    let value = json!({
        "schema": 1,
        "rows": report.rows.len(),
        "formula_cards": report.cards.len(),
        "tiers": {
            "v1.0": coverage_json(&s.v1_0),
            "v1.0-core": coverage_json(&s.v1_0_core),
            "v1.x": coverage_json(&s.v1_x),
            "cards": coverage_json(&s.cards),
        },
        "v1_0_scope": {
            "green": scope.green,
            "pending": scope.pending,
            "spec": scope.spec,
            "total": scope.total(),
        },
        "strict_ok": s.pending_v1_0() == 0,
        "errors": report.errors,
        "mechanic_rows": report.rows.iter().map(|r| json!({
            "family": r.family,
            "mechanic": r.mechanic,
            "tier": r.tier,
            "parity": r.parity,
            "rule": r.rule,
            "status": r.status,
            "evidence": r.evidence,
            "notes": r.notes,
            "refs": r.refs.iter().map(|x| format!("{}::{}", x.file, x.func)).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "formula_card_rows": report.cards.iter().map(|c| json!({
            "card": c.card,
            "name": c.name,
            "status": c.status,
            "evidence": c.evidence,
            "notes": c.notes,
            "refs": c.refs.iter().map(|x| format!("{}::{}", x.file, x.func)).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    });
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
}

pub fn report_text(report: &Report) -> String {
    let s = report.summary();
    let scope = s.v1_0_scope();
    let mut out = String::new();
    out.push_str(&format!(
        "parity report: {} rows, {} formula cards, {} fixture files scanned\n",
        report.rows.len(),
        report.cards.len(),
        report.tests.len()
    ));
    let line = |name: &str, c: &Coverage| {
        let pct = if c.total() == 0 {
            0.0
        } else {
            100.0 * c.green as f64 / c.total() as f64
        };
        format!(
            "  {name:<10} green {:>2}/{:<2}  pending {:>2}  spec {:>2}  ({pct:.1}%)\n",
            c.green,
            c.total(),
            c.pending,
            c.spec
        )
    };
    out.push_str(&line("v1.0", &s.v1_0));
    out.push_str(&line("v1.0-core", &s.v1_0_core));
    out.push_str(&line("v1.x", &s.v1_x));
    out.push_str(&line("cards", &s.cards));
    out.push_str(&format!(
        "  v1.0 scope (35 rows + 3 split cores): green {}/{} pending {} — {}\n",
        scope.green,
        scope.total(),
        scope.pending,
        if scope.pending == 0 {
            "READY"
        } else {
            "PENDING"
        }
    ));
    if !report.errors.is_empty() {
        out.push_str(&format!("  {} error(s):\n", report.errors.len()));
        for e in &report.errors {
            out.push_str(&format!("    - {e}\n"));
        }
    }
    out
}

pub fn strict_errors(report: &Report) -> Vec<String> {
    report
        .pending_v1_0_rows()
        .into_iter()
        .map(|r| {
            format!(
                "strict: v1.0 row {:?} ({}) is {} not green",
                r.mechanic, r.tier, r.status
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("redline-parity-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("tests")).unwrap();
        dir
    }

    fn sample_doc() -> String {
        let mut doc = String::from(
            "# parity\n\n## Matrix\n\n| Family | Mechanic | Tier | Parity | Parity rule (testable) | Status | Evidence | Notes |\n|---|---|---|---|---|---|---|---|\n",
        );
        for i in 0..EXPECTED_V1_0 {
            if i == 0 {
                doc.push_str(&format!(
                    "| Eco | Row {i} | v1.0 | FULL | rule {i} | green | `parity_sample.rs::test_ok` | note |\n"
                ));
            } else {
                doc.push_str(&format!(
                    "| Eco | Row {i} | v1.0 | EQUIV | rule {i} | pending | — | note |\n"
                ));
            }
        }
        for i in 0..EXPECTED_V1_0_CORE {
            doc.push_str(&format!(
                "| Dip | Core {i} | v1.0-core | FULL | rule | pending | — | split core |\n"
            ));
        }
        for i in 0..EXPECTED_V1_X {
            doc.push_str(&format!(
                "| Dip | Pack {i} | v1.x | EQUIV | rule | spec | — | pack |\n"
            ));
        }
        doc.push_str(
            "\n## Cards\n\n| Card | Formula card | Status | Evidence | Notes |\n|---|---|---|---|---|\n",
        );
        for i in 1..=EXPECTED_CARDS {
            if i == 1 {
                doc.push_str(&format!(
                    "| {i} | Card {i} | green | `parity_sample.rs::test_two` | ok |\n"
                ));
            } else {
                doc.push_str(&format!("| {i} | Card {i} | pending | — | spec |\n"));
            }
        }
        doc
    }

    fn write_fixture(dir: &Path) {
        fs::write(
            dir.join("tests").join("parity_sample.rs"),
            "#[test]\nfn test_ok() {}\n\n#[test]\nfn test_two() {}\n\nfn helper() {}\n",
        )
        .unwrap();
    }

    #[test]
    fn parses_tables_validates_evidence_and_counts() {
        let dir = temp_dir("parse");
        write_fixture(&dir);
        let doc = dir.join("parity.md");
        fs::write(&doc, sample_doc()).unwrap();

        let report = build_report(&doc, &dir.join("tests"));
        assert_eq!(report.errors, Vec::<String>::new());
        let s = report.summary();
        assert_eq!(s.v1_0.total(), EXPECTED_V1_0);
        assert_eq!(s.v1_0.green, 1);
        assert_eq!(s.v1_0.pending, EXPECTED_V1_0 - 1);
        assert_eq!(s.v1_0_core.total(), EXPECTED_V1_0_CORE);
        assert_eq!(s.v1_x.total(), EXPECTED_V1_X);
        assert_eq!(s.cards.total(), EXPECTED_CARDS);
        assert_eq!(s.cards.green, 1);
        assert_eq!(s.v1_0_scope().total(), 38);
        assert_eq!(s.pending_v1_0(), EXPECTED_V1_0 - 1 + EXPECTED_V1_0_CORE);
        assert_eq!(strict_errors(&report).len(), s.pending_v1_0());

        let json: Value = serde_json::from_str(&report_json(&report)).unwrap();
        assert_eq!(json["tiers"]["v1.0"]["green"], 1);
        assert_eq!(json["tiers"]["cards"]["total"], 8);
        assert_eq!(json["strict_ok"], false);
        assert_eq!(json["errors"].as_array().unwrap().len(), 0);
        let text = report_text(&report);
        assert!(text.contains("v1.0-core"));
        assert!(text.contains("green  1/35"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_stale_evidence_unknown_status_and_wrong_counts() {
        let dir = temp_dir("reject");
        write_fixture(&dir);
        let doc = dir.join("parity.md");

        // Stale evidence pointer on a green row.
        let stale = sample_doc().replacen("parity_sample.rs::test_ok", "parity_sample.rs::nope", 1);
        fs::write(&doc, stale).unwrap();
        let report = build_report(&doc, &dir.join("tests"));
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("nope") && e.contains("not a #[test]")),
            "{:?}",
            report.errors
        );

        // Missing fixture file pointer.
        let absent =
            sample_doc().replacen("parity_sample.rs::test_ok", "parity_ghost.rs::test_ok", 1);
        fs::write(&doc, absent).unwrap();
        let report = build_report(&doc, &dir.join("tests"));
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("unknown parity fixture file")),
            "{:?}",
            report.errors
        );

        // Unknown status.
        let bad_status = sample_doc().replacen("| pending | — | note |", "| done | — | note |", 1);
        fs::write(&doc, bad_status).unwrap();
        let report = build_report(&doc, &dir.join("tests"));
        assert!(
            report.errors.iter().any(|e| e.contains("unknown status")),
            "{:?}",
            report.errors
        );

        // Wrong row count (drop one v1.x row).
        let short = sample_doc().replace(
            "| Dip | Pack 0 | v1.x | EQUIV | rule | spec | — | pack |\n",
            "",
        );
        fs::write(&doc, short).unwrap();
        let report = build_report(&doc, &dir.join("tests"));
        assert!(
            report.errors.iter().any(|e| e.contains("counts must be")),
            "{:?}",
            report.errors
        );

        // Green with no evidence is rejected.
        let no_evidence = sample_doc().replacen(
            "| green | `parity_sample.rs::test_ok` |",
            "| green | — |",
            1,
        );
        fs::write(&doc, no_evidence).unwrap();
        let report = build_report(&doc, &dir.join("tests"));
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("must cite at least one passing parity fixture")),
            "{:?}",
            report.errors
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_docs_parity_md_parses_with_complete_matrix_and_resolvable_evidence() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let report = build_report(&root.join("docs/parity.md"), &root.join("crates"));
        assert_eq!(report.errors, Vec::<String>::new(), "{:?}", report.errors);
        let s = report.summary();
        assert_eq!(s.v1_0.total(), EXPECTED_V1_0);
        assert_eq!(s.v1_0_core.total(), EXPECTED_V1_0_CORE);
        assert_eq!(s.v1_x.total(), EXPECTED_V1_X);
        assert_eq!(s.cards.total(), EXPECTED_CARDS);
        assert!(s.v1_0.green > 0, "at least one v1.0 row must be green");
        assert!(
            report.tests.contains_key("parity_ai.rs"),
            "crates/redline-ai/tests/parity_ai.rs must be discovered from the crates root"
        );
        assert!(
            report.tests.contains_key("parity_politics.rs")
                && report.tests.contains_key("parity_diplomacy.rs")
                && report.tests.contains_key("parity_nuclear.rs")
        );
        // The 3 split rows are the v1.0 cores for coups, NATO membership and nuclear deterrence.
        for mech in [
            "Coups, civil war, regime change",
            "NATO & joint programs",
            "Missiles, drones & nuclear deterrence",
        ] {
            assert!(
                report
                    .rows
                    .iter()
                    .any(|r| r.mechanic == mech && r.tier == "v1.0-core"),
                "missing split core row {mech}"
            );
        }
        // Strict mode reports pending v1.0 rows while Phase 1 is still in progress.
        assert!(!strict_errors(&report).is_empty());
        let json: Value = serde_json::from_str(&report_json(&report)).unwrap();
        assert_eq!(json["rows"], 51);
        assert_eq!(json["formula_cards"], 8);
    }
}
