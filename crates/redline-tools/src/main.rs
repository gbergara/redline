//! `redline-tools` — dev-only Redline utilities (paper §11, §14; AGENTS commands).
//!
//!   redline-tools i18n check [--loc DIR]     enforce en / es / en-XA parity
//!   redline-tools i18n build [--loc DIR]     regenerate en-XA.json from en.json
//!   redline-tools bench publish [--reports DIR] [--paper FILE]
//!   redline-tools pack validate [DIR]
//!   redline-tools pack build [DIR] --out DIR

mod bench;
mod i18n;
mod pack;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
usage:
  redline-tools i18n check [--loc DIR]
  redline-tools i18n build [--loc DIR]
  redline-tools bench publish [--reports DIR] [--paper FILE]
  redline-tools pack validate [DIR]
  redline-tools pack build [DIR] --out DIR";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(errors) => {
            for e in errors {
                eprintln!("redline-tools: {e}");
            }
            ExitCode::from(1)
        }
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn run(args: &[String]) -> Result<(), Vec<String>> {
    let Some(cmd) = args.first().map(String::as_str) else {
        return Err(vec![format!("missing subcommand\n{USAGE}")]);
    };
    match cmd {
        "i18n" => {
            let Some(action) = args.get(1).map(String::as_str) else {
                return Err(vec![format!("missing i18n action\n{USAGE}")]);
            };
            let dir =
                PathBuf::from(flag(args, "--loc").unwrap_or_else(|| "web/src/i18n/loc".into()));
            match action {
                "check" => match i18n::check_dir(&dir) {
                    Ok(msg) => {
                        println!("{msg}");
                        Ok(())
                    }
                    Err(errors) => Err(errors),
                },
                "build" => match i18n::build_dir(&dir) {
                    Ok(msg) => {
                        println!("{msg}");
                        Ok(())
                    }
                    Err(errors) => Err(errors),
                },
                other => Err(vec![format!("unknown i18n action {other}\n{USAGE}")]),
            }
        }
        "bench" => {
            if args.get(1).map(String::as_str) != Some("publish") {
                return Err(vec![format!("unknown bench action\n{USAGE}")]);
            }
            let reports =
                PathBuf::from(flag(args, "--reports").unwrap_or_else(|| "bench/reports".into()));
            let paper = PathBuf::from(
                flag(args, "--paper").unwrap_or_else(|| "docs/initial-design/index.html".into()),
            );
            match bench::publish(&reports, &paper) {
                Ok(msg) => {
                    println!("{msg}");
                    Ok(())
                }
                Err(e) => Err(vec![e]),
            }
        }
        "pack" => {
            let action = args.get(1).map(String::as_str);
            let dir = Path::new(
                args.get(2)
                    .filter(|a| !a.starts_with("--"))
                    .map(String::as_str)
                    .unwrap_or("content"),
            );
            match action {
                Some("validate") => match pack::validate_dir(dir) {
                    Ok(msg) => {
                        println!("{msg}");
                        Ok(())
                    }
                    Err(errors) => Err(errors),
                },
                Some("build") => {
                    let out = PathBuf::from(flag(args, "--out").unwrap_or_else(|| "packs".into()));
                    match pack::build_dir(dir, &out) {
                        Ok(msg) => {
                            println!("{msg}");
                            Ok(())
                        }
                        Err(errors) => Err(errors),
                    }
                }
                _ => Err(vec![format!("unknown pack action\n{USAGE}")]),
            }
        }
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(())
        }
        other => Err(vec![format!("unknown subcommand {other}\n{USAGE}")]),
    }
}
