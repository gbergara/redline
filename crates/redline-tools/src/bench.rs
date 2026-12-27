//! `redline-tools bench publish` — regenerate the Appendix C ledger between
//! `<!-- BENCH:START -->` and `<!-- BENCH:END -->` in the design paper from every JSON report
//! under `bench/reports/`. Nothing outside the markers is touched.

use std::fs;
use std::path::Path;

use serde_json::Value;

pub const BENCH_START: &str = "<!-- BENCH:START -->";
pub const BENCH_END: &str = "<!-- BENCH:END -->";
const RUNG_ORDER: [&str; 5] = ["S", "M", "L", "XL", "E"];
const RUNG_COUNTS: [&str; 5] = [
    "193 / 1,268 / 96 / 50,000",
    "2,000 / 12,000 / 1,000 / 500,000",
    "20,000 / 120,000 / 10,000 / 5,000,000",
    "100,000 / 1,000,000 / 50,000 / 25,000,000",
    "entity micro · 10⁶ – 10⁸ rows",
];

#[derive(Clone, Debug)]
pub(crate) struct ReportRow {
    date: String,
    commit: String,
    rung: String,
    counts_text: String,
    mean_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
    hot_bytes: u64,
    snapshot_zstd: u64,
    snapshot_raw: u64,
    micro_rows: Option<u64>,
}

fn num(v: &Value, key: &str) -> Result<f64, String> {
    v.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("missing numeric field {key}"))
}

fn parse_report(path: &Path) -> Result<ReportRow, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{}: invalid JSON: {e}", path.display()))?;
    let rung = v
        .get("rung")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{}: missing rung", path.display()))?
        .to_string();
    let date = v
        .get("date")
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(10)
        .collect::<String>();
    let commit = v
        .get("commit")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let mut counts = Vec::new();
    let counts_obj = v.get("counts").and_then(Value::as_object);
    for key in ["nations", "states", "fronts", "event_cards"] {
        let n = counts_obj
            .and_then(|o| o.get(key))
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("{}: missing counts.{key}", path.display()))?;
        counts.push(n);
    }
    let micro_rows = v
        .get("micro")
        .and_then(|m| m.get("rows"))
        .and_then(Value::as_u64);
    let counts_text = if let Some(rows) = micro_rows {
        format!("entity micro · {} rows", group(rows))
    } else {
        format!(
            "{} / {} / {} / {}",
            group(counts[0]),
            group(counts[1]),
            group(counts[2]),
            group(counts[3])
        )
    };
    let wall = v
        .get("wall_ms")
        .ok_or_else(|| format!("{}: missing wall_ms", path.display()))?;
    let memory = v.get("memory_bytes").and_then(Value::as_object);
    let snapshot = v.get("snapshot").and_then(Value::as_object);
    Ok(ReportRow {
        date,
        commit,
        rung,
        counts_text,
        mean_ms: num(wall, "mean")?,
        p95_ms: num(wall, "p95")?,
        p99_ms: num(wall, "p99")?,
        hot_bytes: memory
            .and_then(|m| m.get("hot_world"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
        snapshot_zstd: snapshot
            .and_then(|s| s.get("zstd"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
        snapshot_raw: snapshot
            .and_then(|s| s.get("raw"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
        micro_rows,
    })
}

fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn fmt_ms(v: f64) -> String {
    if v >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    }
}

fn rung_index(rung: &str) -> Option<usize> {
    RUNG_ORDER.iter().position(|r| *r == rung)
}

/// Collect the newest report per rung (newest date; tie broken by later file name).
fn latest_rows(reports_dir: &Path) -> Result<[Option<ReportRow>; 5], String> {
    let mut latest: [Option<ReportRow>; 5] = [None, None, None, None, None];
    if !reports_dir.is_dir() {
        return Err(format!(
            "{}: reports directory not found",
            reports_dir.display()
        ));
    }
    let mut files: Vec<_> = fs::read_dir(reports_dir)
        .map_err(|e| format!("{}: {e}", reports_dir.display()))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    files.sort();
    for file in files {
        let row = parse_report(&file)?;
        let Some(idx) = rung_index(&row.rung) else {
            return Err(format!("{}: unknown rung {}", file.display(), row.rung));
        };
        let replace = match &latest[idx] {
            None => true,
            Some(cur) => {
                (row.date.as_str(), row.commit.as_str()) >= (cur.date.as_str(), cur.commit.as_str())
            }
        };
        if replace {
            latest[idx] = Some(row);
        }
    }
    Ok(latest)
}

fn render_block(latest: &[Option<ReportRow>; 5]) -> String {
    let mut out = String::new();
    out.push_str(BENCH_START);
    out.push_str("\n  <div class=\"table-wrap\">\n    <table class=\"tight\">\n");
    out.push_str("      <thead><tr><th>Date</th><th>Commit</th><th>Rung</th><th class=\"num\">Nations / states / fronts / cards</th><th class=\"num\">Mean ms</th><th class=\"num\">p95 ms</th><th class=\"num\">p99 ms</th><th class=\"num\">Hot MB</th><th class=\"num\">Snapshot KB</th><th>Status</th></tr></thead>\n      <tbody>\n");
    for (idx, rung) in RUNG_ORDER.iter().enumerate() {
        let status = if *rung == "XL" {
            "<span class=\"pill c\">BREAK TEST</span>"
        } else {
            "<span class=\"pill a\">PHASE 0</span>"
        };
        match &latest[idx] {
            Some(r) => {
                let hot_mb = r.hot_bytes as f64 / (1024.0 * 1024.0);
                let snap_kb = if r.snapshot_zstd > 0 {
                    format!("{:.1}", r.snapshot_zstd as f64 / 1024.0)
                } else if r.snapshot_raw > 0 {
                    format!("{:.1}", r.snapshot_raw as f64 / 1024.0)
                } else {
                    "—".to_string()
                };
                let counts = if r.micro_rows.is_some() {
                    // For the micro rung, p50/p95 are the per-pass timings reported by the bench.
                    format!(
                        "{}, {}",
                        group(r.micro_rows.unwrap_or(0)),
                        if r.micro_rows.unwrap_or(0) == 1 {
                            "row"
                        } else {
                            "rows"
                        }
                    )
                } else {
                    r.counts_text.clone()
                };
                out.push_str(&format!(
                    "        <tr><td>{}</td><td><code>{}</code></td><td><strong>{}</strong></td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"num\">{:.2}</td><td class=\"num\">{}</td><td>{}</td></tr>\n",
                    r.date,
                    r.commit,
                    rung,
                    counts,
                    fmt_ms(r.mean_ms),
                    fmt_ms(r.p95_ms),
                    fmt_ms(r.p99_ms),
                    hot_mb,
                    snap_kb,
                    status
                ));
            }
            None => {
                out.push_str(&format!(
                    "        <tr><td>pending</td><td>—</td><td><strong>{}</strong></td><td class=\"num\">{}</td><td class=\"num\">—</td><td class=\"num\">—</td><td class=\"num\">—</td><td class=\"num\">—</td><td class=\"num\">—</td><td>{}</td></tr>\n",
                    rung, RUNG_COUNTS[idx], status
                ));
            }
        }
    }
    out.push_str("      </tbody>\n    </table>\n  </div>\n  ");
    out.push_str(BENCH_END);
    out
}

/// Rewrite the ledger block in `paper` from `latest`; returns the new paper text and a summary.
pub(crate) fn publish_in_text(
    paper: &str,
    latest: &[Option<ReportRow>; 5],
) -> Result<(String, Vec<String>), String> {
    let start = paper
        .find(BENCH_START)
        .ok_or("paper has no <!-- BENCH:START --> marker")?;
    let end = paper
        .find(BENCH_END)
        .ok_or("paper has no <!-- BENCH:END --> marker")?;
    let end = end + BENCH_END.len();
    if end <= start {
        return Err("BENCH markers are out of order".into());
    }
    let block = render_block(latest);
    let mut out = String::with_capacity(paper.len() + block.len());
    out.push_str(&paper[..start]);
    out.push_str(&block);
    out.push_str(&paper[end..]);
    let summary = RUNG_ORDER
        .iter()
        .enumerate()
        .map(|(i, r)| match &latest[i] {
            Some(row) => format!(
                "{r}: {} {} p95={}ms",
                row.date,
                row.commit,
                fmt_ms(row.p95_ms)
            ),
            None => format!("{r}: pending"),
        })
        .collect();
    Ok((out, summary))
}

/// CLI entry: read reports, rewrite the paper in place if the block changed.
pub fn publish(reports_dir: &Path, paper_path: &Path) -> Result<String, String> {
    let latest = latest_rows(reports_dir)?;
    let paper =
        fs::read_to_string(paper_path).map_err(|e| format!("{}: {e}", paper_path.display()))?;
    let (updated, summary) = publish_in_text(&paper, &latest)?;
    let changed = updated != paper;
    if changed {
        fs::write(paper_path, &updated).map_err(|e| format!("{}: {e}", paper_path.display()))?;
    }
    Ok(format!(
        "bench publish: {} ({} rows: {})",
        if changed { "updated" } else { "unchanged" },
        summary.iter().filter(|s| !s.ends_with("pending")).count(),
        summary.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_report(dir: &Path, name: &str, rung: &str, date: &str, commit: &str, p95: f64) {
        let json = format!(
            r#"{{"schema":1,"commit":"{commit}","date":"{date}T10:00:00Z","rung":"{rung}","seed":42,"counts":{{"nations":193,"states":1268,"fronts":96,"event_cards":50000,"influence_edges":4632}},"ticks":7300,"wall_ms":{{"mean":0.043,"p50":0.040,"p95":{p95},"p99":0.069,"max":0.16}},"phases_ms":{{}},"memory_bytes":{{"hot_world":182125,"rss_peak":0}},"snapshot":{{"raw":154279,"zstd":61773,"ms":1.05}},"delta_bytes_typical":694,"hash":"bb"}}"#
        );
        fs::write(dir.join(name), json).unwrap();
    }

    #[test]
    fn publish_rewrites_only_between_markers_and_picks_latest_per_rung() {
        let dir = std::env::temp_dir().join(format!("redline-bench-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        write_report(&dir, "a.json", "S", "2026-12-20", "aaaaaaa", 0.070);
        write_report(&dir, "b.json", "S", "2026-12-27", "bbbbbbb", 0.065);
        write_report(&dir, "c.json", "Q", "2026-12-27", "ccccccc", 1.0); // unknown rung
        let paper = format!("header\n{BENCH_START}\nold junk\n{BENCH_END}\nfooter untouched");

        // Unknown rung is a hard error, not silent garbage.
        assert!(latest_rows(&dir).is_err());
        fs::remove_file(dir.join("c.json")).unwrap();

        let latest = latest_rows(&dir).unwrap();
        let (updated, summary) = publish_in_text(&paper, &latest).unwrap();
        assert!(updated.starts_with("header\n"));
        assert!(updated.ends_with("\nfooter untouched"));
        assert!(!updated.contains("old junk"));
        assert!(updated.contains("2026-12-27"));
        assert!(updated.contains("bbbbbbb"));
        assert!(!updated.contains("aaaaaaa"));
        assert!(updated.contains("0.065"));
        assert!(updated.contains("60.3")); // snapshot zstd KB
        assert_eq!(updated.matches("<td>pending</td>").count(), 4);
        assert!(updated.contains("XL") && updated.contains("BREAK TEST"));
        assert!(
            summary
                .iter()
                .any(|s| s.starts_with("S: 2026-12-27 bbbbbbb"))
        );
        // Publishing again is idempotent.
        let (again, _) = publish_in_text(&updated, &latest).unwrap();
        assert_eq!(again, updated);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn grouping_and_number_formatting() {
        assert_eq!(group(0), "0");
        assert_eq!(group(999), "999");
        assert_eq!(group(1_268), "1,268");
        assert_eq!(group(1_000_000), "1,000,000");
        assert_eq!(fmt_ms(0.0651), "0.065");
        assert_eq!(fmt_ms(19.0382), "19.0");
    }
}
