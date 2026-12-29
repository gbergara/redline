//! `redline-bench` — the only home of wall-clock timing and native dev tooling (paper Appendix C).
//!
//! Reports are append-only JSON under `bench/reports/` and feed the ledger published into the
//! paper by `redline-tools bench publish`.

use std::process::ExitCode;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use dzygar_core::rng::{PURP_AI_TIEBREAK, substream};
use dzygar_core::{Bps, div_round, mul_bps, mul_q32};
use dzygar_flow::{CommandQueue, Scheduler, advance_tick_with_delta};
use dzygar_snapshot::{SnapshotMeta, decode_snapshot, encode_snapshot};
use dzygar_world::write_hash;
use redline_rules::{
    Cmd, Counts, PHASE_KEYS, RULE_VERSION, RedlineRules, Rung, SYNTHETIC_PACK_HASH, World,
    decode_world, encode_world, hash_hex, synthetic_config,
};

mod soak;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("redline-bench: {msg}");
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

const USAGE: &str = "\
usage:
  redline-bench bench [<N>y] [--rung S|M|L|XL|E] [--years N] [--seed N] [--rows N] [--passes N] [--out FILE]
  redline-bench soak --seed N --years Y [--budget-ms 12] [--rung S] [--out FILE]
  redline-bench replay --seed N --years N [--rung S|M|L|XL] [--start-tick N] [--ticks N]
  redline-bench report --rung S|M|L|XL|E [--seed N] [--years N] [--rows N] [--passes N] --out FILE";

fn run(args: &[String]) -> Result<(), String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        return Err("missing subcommand".into());
    };
    let rest = &args[1..];
    match cmd {
        "bench" => cmd_bench(rest),
        "soak" => cmd_soak(rest),
        "replay" => cmd_replay(rest),
        "report" => cmd_report(rest),
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown subcommand {other}")),
    }
}

struct Options {
    rung: Rung,
    seed: u64,
    years: u32,
    rows: u32,
    passes: u32,
    start_tick: u64,
    ticks: Option<u32>,
    budget_ms: Option<u32>,
    out: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            rung: Rung::S,
            seed: 42,
            years: 20,
            rows: 1_000_000,
            passes: 5,
            start_tick: 0,
            ticks: None,
            budget_ms: None,
            out: None,
        }
    }
}

fn parse_options(args: &[String], default_years: u32) -> Result<Options, String> {
    let mut o = Options {
        years: default_years,
        ..Options::default()
    };
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--rung" => {
                i += 1;
                let v = args.get(i).ok_or("--rung needs a value")?;
                o.rung = Rung::parse(v).ok_or_else(|| format!("unknown rung {v}"))?;
            }
            "--seed" => {
                i += 1;
                o.seed = args
                    .get(i)
                    .ok_or("--seed needs a value")?
                    .parse()
                    .map_err(|_| "bad --seed")?;
            }
            "--years" => {
                i += 1;
                o.years = args
                    .get(i)
                    .ok_or("--years needs a value")?
                    .parse()
                    .map_err(|_| "bad --years")?;
            }
            "--rows" => {
                i += 1;
                o.rows = args
                    .get(i)
                    .ok_or("--rows needs a value")?
                    .parse()
                    .map_err(|_| "bad --rows")?;
            }
            "--passes" => {
                i += 1;
                o.passes = args
                    .get(i)
                    .ok_or("--passes needs a value")?
                    .parse()
                    .map_err(|_| "bad --passes")?;
            }
            "--start-tick" => {
                i += 1;
                o.start_tick = args
                    .get(i)
                    .ok_or("--start-tick needs a value")?
                    .parse()
                    .map_err(|_| "bad --start-tick")?;
            }
            "--ticks" => {
                i += 1;
                o.ticks = Some(
                    args.get(i)
                        .ok_or("--ticks needs a value")?
                        .parse()
                        .map_err(|_| "bad --ticks")?,
                );
            }
            "--budget-ms" => {
                i += 1;
                o.budget_ms = Some(
                    args.get(i)
                        .ok_or("--budget-ms needs a value")?
                        .parse()
                        .map_err(|_| "bad --budget-ms")?,
                );
            }
            "--out" => {
                i += 1;
                o.out = Some(args.get(i).ok_or("--out needs a value")?.clone());
            }
            "--warmup" => {
                i += 1; // accepted for CLI compatibility; warm-up is folded into the first tick
                let _: u32 = args
                    .get(i)
                    .ok_or("--warmup needs a value")?
                    .parse()
                    .map_err(|_| "bad --warmup")?;
            }
            other
                if other.ends_with('y')
                    && other[..other.len() - 1].chars().all(|c| c.is_ascii_digit()) =>
            {
                // `bench 20y` shorthand for `--years 20`.
                o.years = other[..other.len() - 1].parse().map_err(|_| "bad years")?;
            }
            other => return Err(format!("unknown flag {other}")),
        }
        i += 1;
    }
    Ok(o)
}

fn cmd_bench(args: &[String]) -> Result<(), String> {
    let o = parse_options(args, 20)?;
    let report = measure(&o)?;
    println!("{}", report.summary());
    if let Some(out) = &o.out {
        report.write(out)?;
        println!("wrote {out}");
    }
    Ok(())
}

fn cmd_soak(args: &[String]) -> Result<(), String> {
    let o = parse_options(args, 50)?;
    if o.rung == Rung::E {
        return Err("rung E is a raw micro bench; soak needs a world rung".into());
    }
    let budget_ms = o.budget_ms.unwrap_or(12);
    let report = soak::run_soak(soak::SoakOptions {
        rung: o.rung,
        seed: o.seed,
        years: o.years,
        budget_ms,
    });
    println!("{}", report.summary());
    if let Some(out) = &o.out {
        report.write(out)?;
        println!("wrote {out}");
    }
    if report.violations.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "soak violated {} invariant(s): {}",
            report.violations.len(),
            report.violations.join("; ")
        ))
    }
}

fn cmd_report(args: &[String]) -> Result<(), String> {
    let o = parse_options(args, 20)?;
    let out = o.out.clone().ok_or("report needs --out FILE")?;
    let report = measure(&o)?;
    report.write(&out)?;
    println!("{}", report.summary());
    println!("wrote {out}");
    Ok(())
}

fn cmd_replay(args: &[String]) -> Result<(), String> {
    let o = parse_options(args, 10)?;
    if o.rung == Rung::E {
        return Err("rung E is a raw micro bench; replay needs a world rung".into());
    }
    let ticks = o.ticks.unwrap_or_else(|| o.years.saturating_mul(365));
    let hash = redline_rules::replay_hash(o.rung, o.seed, o.start_tick, ticks);
    println!(
        "rung={} seed={} start_tick={} ticks={} hash={}",
        o.rung.name(),
        o.seed,
        o.start_tick,
        ticks,
        hash_hex(&hash)
    );
    Ok(())
}

struct Report {
    rung: &'static str,
    seed: u64,
    counts: Counts,
    ticks: u64,
    mean_ns: f64,
    p50_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
    max_ms: f64,
    phases_ms: [f64; 8],
    hot_world: usize,
    snapshot_raw: usize,
    snapshot_zstd: usize,
    snapshot_ms: f64,
    delta_bytes_typical: u32,
    hash: String,
    rows: Option<(u32, u32)>,
}

impl Report {
    fn summary(&self) -> String {
        let mut s = if let Some((rows, passes)) = self.rows {
            format!(
                "rung={} seed={} rows={} passes={} row-ops={} per-pass mean={:.3}ms p50={:.3}ms p95={:.3}ms max={:.3}ms hot={}B hash={}",
                self.rung,
                self.seed,
                rows,
                passes,
                self.ticks,
                self.mean_ns / 1e6,
                self.p50_ms,
                self.p95_ms,
                self.max_ms,
                self.hot_world,
                self.hash,
            )
        } else {
            format!(
                "rung={} seed={} ticks={} ticks/s={:.0} mean={:.3}ms p50={:.3}ms p95={:.3}ms p99={:.3}ms max={:.3}ms hot={}B hash={}",
                self.rung,
                self.seed,
                self.ticks,
                if self.mean_ns > 0.0 {
                    1e9 / self.mean_ns
                } else {
                    0.0
                },
                self.mean_ns / 1e6,
                self.p50_ms,
                self.p95_ms,
                self.p99_ms,
                self.max_ms,
                self.hot_world,
                self.hash,
            )
        };
        s.push_str(&format!(
            "\ndelta_typical={}B snapshot={}B->{}B ({:.2}ms)",
            self.delta_bytes_typical, self.snapshot_raw, self.snapshot_zstd, self.snapshot_ms
        ));
        s.push_str("\nphases(ms/tick):");
        for (i, name) in PHASE_KEYS.iter().enumerate() {
            s.push_str(&format!(
                " {}={:.4}",
                name.trim_start_matches("phase."),
                self.phases_ms[i]
            ));
        }
        s
    }

    fn write(&self, path: &str) -> Result<(), String> {
        let json = self.to_json();
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
            }
        }
        std::fs::write(path, json).map_err(|e| format!("write {path}: {e}"))
    }

    fn to_json(&self) -> String {
        let phases: Vec<String> = PHASE_KEYS
            .iter()
            .enumerate()
            .map(|(i, k)| {
                format!(
                    "\"{}\": {:.4}",
                    k.trim_start_matches("phase."),
                    self.phases_ms[i]
                )
            })
            .collect();
        let mut extra = String::new();
        if let Some((rows, passes)) = self.rows {
            extra.push_str(&format!(
                ",\n  \"micro\": {{\"rows\": {rows}, \"passes\": {passes}}}"
            ));
        }
        format!(
            "{{\n  \"schema\": 1,\n  \"commit\": \"{}\",\n  \"date\": \"{}\",\n  \"rung\": \"{}\",\n  \"seed\": {},\n  \"counts\": {{\"nations\": {}, \"states\": {}, \"fronts\": {}, \"event_cards\": {}, \"influence_edges\": {}}},\n  \"ticks\": {},\n  \"wall_ms\": {{\"mean\": {:.4}, \"p50\": {:.4}, \"p95\": {:.4}, \"p99\": {:.4}, \"max\": {:.4}}},\n  \"phases_ms\": {{{}}},\n  \"memory_bytes\": {{\"hot_world\": {}, \"rss_peak\": 0}},\n  \"snapshot\": {{\"raw\": {}, \"zstd\": {}, \"ms\": {:.2}}},\n  \"delta_bytes_typical\": {},\n  \"hash\": \"{}\",\n  \"target\": \"{}\",\n  \"flags\": \"{}\",\n  \"machine\": \"{}-{}\"{}\n}}\n",
            git_commit(),
            utc_now(),
            self.rung,
            self.seed,
            self.counts.nations,
            self.counts.states,
            self.counts.fronts,
            self.counts.event_cards,
            self.counts.influence_edges,
            self.ticks,
            self.mean_ns / 1e6,
            self.p50_ms,
            self.p95_ms,
            self.p99_ms,
            self.max_ms,
            phases.join(", "),
            self.hot_world,
            self.snapshot_raw,
            self.snapshot_zstd,
            self.snapshot_ms,
            self.delta_bytes_typical,
            self.hash,
            env!("BUILD_TARGET"),
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release lto=thin"
            },
            std::env::consts::OS,
            std::env::consts::ARCH,
            extra,
        )
    }
}

fn measure(o: &Options) -> Result<Report, String> {
    if o.rung == Rung::E {
        return Ok(measure_micro(o));
    }
    Ok(measure_world(o))
}

fn measure_world(o: &Options) -> Report {
    let counts = o.rung.counts().expect("world rung");
    let mut world = World::synthetic(counts, o.seed);
    let hot_world = world.hot_bytes();
    let mut sched = Scheduler::new(o.start_tick);
    let mut cmds = CommandQueue::<Cmd>::new();
    let cfg = synthetic_config(o.seed);
    let ticks = o.ticks.unwrap_or_else(|| o.years.saturating_mul(365));

    let mut samples: Vec<u64> = Vec::with_capacity(ticks as usize);
    let mut delta_sizes: Vec<u32> = Vec::with_capacity(ticks as usize);
    let mut phase_nanos = [0u64; 8];
    let mut hash = [0u8; 16];

    for _ in 0..ticks {
        let t0 = Instant::now();
        let (report, delta) =
            advance_tick_with_delta::<RedlineRules>(&mut world, &mut sched, &mut cmds, &cfg)
                .expect("synthetic tick cannot fail");
        samples.push(t0.elapsed().as_nanos() as u64);
        delta_sizes.push(delta.len() as u32);
        for (i, c) in report.phases.iter().enumerate() {
            phase_nanos[i] = phase_nanos[i].saturating_add(c.nanos);
        }
        hash = report.hash;
    }
    delta_sizes.sort_unstable();
    let delta_bytes_typical = if delta_sizes.is_empty() {
        0
    } else {
        delta_sizes[delta_sizes.len() / 2]
    };

    // Snapshot the final state (Zstd when compiled in), verify the round trip and record sizes.
    let raw = encode_world(&world);
    let meta = SnapshotMeta::synthetic(
        RULE_VERSION,
        SYNTHETIC_PACK_HASH,
        o.seed,
        sched.tick(),
        sched.rev(),
    );
    let snap_t0 = Instant::now();
    let (manifest, chunks) = encode_snapshot(&raw, &meta, 3).expect("snapshot encodes");
    let snapshot_ms = snap_t0.elapsed().as_nanos() as f64 / 1e6;
    let restored_raw = decode_snapshot(&manifest, &chunks).expect("snapshot verifies");
    let restored = decode_world(&restored_raw).expect("world decodes");
    assert_eq!(
        write_hash(&restored),
        write_hash(&world),
        "snapshot restore must be lossless"
    );
    let snapshot_raw = raw.len();
    let snapshot_zstd = manifest.zstd_len as usize;

    let n = samples.len().max(1) as u64;
    let total: u64 = samples.iter().sum();
    let mean_ns = total as f64 / ticks.max(1) as f64;
    let mut sorted = samples;
    sorted.sort_unstable();
    let pct_ms = |p: u64| -> f64 {
        if sorted.is_empty() {
            return 0.0;
        }
        let rank = ((p * sorted.len() as u64).div_ceil(100)).max(1) as usize - 1;
        sorted[rank.min(sorted.len() - 1)] as f64 / 1e6
    };
    let mut phases_ms = [0.0f64; 8];
    for (i, v) in phase_nanos.iter().enumerate() {
        phases_ms[i] = *v as f64 / n as f64 / 1e6;
    }

    Report {
        rung: o.rung.name(),
        seed: o.seed,
        counts: world.live_counts(),
        ticks: ticks as u64,
        mean_ns,
        p50_ms: pct_ms(50),
        p95_ms: pct_ms(95),
        p99_ms: pct_ms(99),
        max_ms: sorted.last().copied().unwrap_or(0) as f64 / 1e6,
        phases_ms,
        hot_world,
        snapshot_raw,
        snapshot_zstd,
        snapshot_ms,
        delta_bytes_typical,
        hash: hash_hex(&hash),
        rows: None,
    }
}

/// Raw entity-micro rung E: fixed point, RNG substreams and canonical hashing over packed rows.
fn measure_micro(o: &Options) -> Report {
    let rows = o.rows.max(1);
    let passes = o.passes.max(1);
    let n = rows as usize;
    let mut amounts: Vec<i64> = Vec::with_capacity(n);
    let mut rates: Vec<i32> = Vec::with_capacity(n);
    let mut qs: Vec<i64> = Vec::with_capacity(n);
    for i in 0..rows {
        let mut rng = substream(o.seed, i as u64, 0, PURP_AI_TIEBREAK);
        amounts.push(1_000_000_000_000 + rng.next_below(1_000_000_000_000) as i64);
        rates.push(rng.next_below(20_001) as i32 - 10_000);
        qs.push(((rng.next_below(4_000) as i64) << 32) / 10_000);
    }

    let mut samples: Vec<u64> = Vec::with_capacity(passes as usize);
    let mut checksum = [0u8; 16];
    for _ in 0..passes {
        let t0 = Instant::now();
        let mut hasher = dzygar_core::hash::CanonicalHasher::new();
        for i in 0..n {
            let t1 = mul_bps(amounts[i], Bps(rates[i]));
            let t2 = mul_q32(t1, qs[i]);
            let t3 = div_round(t2, 365);
            // Keep the column inside the design envelope for the next pass.
            amounts[i] = t3.checked_abs().unwrap_or(0) % 1_000_000_000_000 + 1_000_000_000_000;
            hasher.write_i64(t3);
        }
        checksum = hasher.finish();
        samples.push(t0.elapsed().as_nanos() as u64);
    }

    let total: u64 = samples.iter().sum();
    let mut sorted = samples;
    sorted.sort_unstable();
    let pct_ms = |p: u64| -> f64 {
        let rank = ((p * sorted.len() as u64).div_ceil(100)).max(1) as usize - 1;
        sorted[rank.min(sorted.len() - 1)] as f64 / 1e6
    };
    let mean_pass_ms = total as f64 / passes as f64 / 1e6;
    // For the micro rung the report's wall clock is the mean/p50/p95 of one full pass over
    // `rows` rows; `ticks` counts individual row-ops.
    let mean_ns = mean_pass_ms * 1e6;
    Report {
        rung: "E",
        seed: o.seed,
        counts: Counts {
            nations: rows,
            states: 0,
            fronts: 0,
            event_cards: 0,
            influence_edges: 0,
        },
        ticks: rows as u64 * passes as u64,
        mean_ns,
        p50_ms: pct_ms(50),
        p95_ms: pct_ms(95),
        p99_ms: pct_ms(99),
        max_ms: sorted.last().copied().unwrap_or(0) as f64 / 1e6,
        phases_ms: [
            mean_pass_ms / 3.0,
            mean_pass_ms / 3.0,
            mean_pass_ms / 3.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ],
        hot_world: n * (8 + 4 + 8),
        snapshot_raw: 0,
        snapshot_zstd: 0,
        snapshot_ms: 0.0,
        delta_bytes_typical: 0,
        hash: hash_hex(&checksum),
        rows: Some((rows, passes)),
    }
}

fn git_commit() -> String {
    if let Ok(sha) = std::env::var("GITHUB_SHA") {
        return sha.chars().take(7).collect();
    }
    std::process::Command::new("git")
        .args(["rev-parse", "--short=7", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}

fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = dzygar_core::calendar::civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}
