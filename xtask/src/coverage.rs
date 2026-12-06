//! `cargo xtask coverage [--update] [--branch]`: per-crate line and branch coverage over the root
//! workspace and `services/foliolum-api` (its own workspace), compared with `coverage/floors.json`.
//! The tool plumbing is here; the arithmetic is in `floors.rs` and `covsummary.rs`.
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::covsummary::{self, IGNORE_FILENAME_REGEX};
use crate::quality::{cargo, check, finish, git_checked, llvm_cov_dir, require_cargo_tool, run_capture};
use crate::{changed, floors, root, tests_ran};

pub const DEFAULT_BASE: &str = "origin/main";
const RECORD: &str = "coverage/floors.json";
const API_MANIFEST: &str = "services/foliolum-api/Cargo.toml";
const INSTALL: &str = "cargo install --locked cargo-llvm-cov (and rustup component add llvm-tools-preview)";

fn read_record() -> Result<floors::Record, String> {
    let text = std::fs::read_to_string(root().join(RECORD)).map_err(|e| format!("cannot read {RECORD}: {e}"))?;
    floors::parse_record(&text)
}

/// The floors on the base ref, or `None` when there is no base to compare with.
pub fn base_record(base: &str) -> Result<Option<floors::Record>, String> {
    match git_checked(&["show", &format!("{base}:{RECORD}")]) {
        Ok(text) => floors::parse_record(&text).map(Some),
        Err(_) => Ok(None),
    }
}

/// Every crate that should have a floor: members under `crates/` and `apps/`, and the API service.
fn expected_crates(root: &Path) -> Vec<String> {
    let mut v = vec!["foliolum-api".to_string()];
    for group in ["crates", "apps"] {
        let dirs = std::fs::read_dir(root.join(group)).into_iter().flatten().flatten();
        v.extend(dirs.filter(|e| e.path().join("Cargo.toml").exists()).map(|e| e.file_name().to_string_lossy().into_owned()));
    }
    v.sort();
    v
}

/// One cargo workspace to measure.
struct Workspace {
    label: &'static str,
    manifest: Option<&'static str>,
}

const WORKSPACES: [Workspace; 2] = [Workspace { label: "root", manifest: None }, Workspace { label: "api", manifest: Some(API_MANIFEST) }];

/// Runs the tests of one workspace under coverage, guards the test count, and returns the per-crate
/// numbers and the workspace's lcov text.
fn measure_workspace(ws: &Workspace, branch: bool, out: &Path) -> Result<(floors::Measured, String), String> {
    let manifest: Vec<&str> = ws.manifest.map(|m| vec!["--manifest-path", m]).unwrap_or_default();
    let flag: &[&str] = if branch { &["--branch"] } else { &[] };
    let run = [&["llvm-cov", "--no-report", "--workspace"][..], flag, &manifest].concat();
    let output = run_capture(cargo(&run))?;
    let ran = tests_ran::check(&output, 1).map_err(|e| format!("{} workspace: {e}", ws.label))?;
    eprintln!("{} workspace: {ran}", ws.label);
    let (summary, lcov) = (out.join(format!("summary-{}.json", ws.label)), out.join(format!("lcov-{}.info", ws.label)));
    for (kind, path) in [("--json", &summary), ("--lcov", &lcov)] {
        let extra: &[&str] = if kind == "--json" { &["--summary-only"] } else { &[] };
        let out_path = path.to_string_lossy();
        let args = [
            &["llvm-cov", "report", kind][..],
            extra,
            &["--output-path", &out_path, "--ignore-filename-regex", IGNORE_FILENAME_REGEX],
            flag,
            &manifest,
        ]
        .concat();
        check(cargo(&args))?;
    }
    let metric = if branch { "branches" } else { "regions" };
    let text = std::fs::read_to_string(&summary).map_err(|e| format!("cannot read {}: {e}", summary.display()))?;
    let lcov_text = std::fs::read_to_string(&lcov).map_err(|e| format!("cannot read {}: {e}", lcov.display()))?;
    Ok((covsummary::measured_from_summary(&text, &root().to_string_lossy(), metric)?, lcov_text))
}

/// Measures both workspaces and writes the merged, repo-relative `lcov.info` that `changed-lines` reads.
fn measure(branch: bool) -> Result<floors::Measured, String> {
    require_cargo_tool("cargo-llvm-cov", "llvm-cov", INSTALL)?;
    let out = llvm_cov_dir();
    std::fs::create_dir_all(&out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let (mut all, mut lcov) = (floors::Measured::new(), String::new());
    for ws in &WORKSPACES {
        let (m, l) = measure_workspace(ws, branch, &out)?;
        covsummary::merge(&mut all, m)?;
        lcov.push_str(&changed::rebase_lcov(&l, &root().to_string_lossy()));
    }
    let path = lcov_path();
    std::fs::write(&path, lcov).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    eprintln!("lcov (repo-relative paths): {}", path.display());
    Ok(all)
}

/// Where `coverage` writes the lcov file and `changed-lines` reads it.
pub fn lcov_path() -> PathBuf {
    llvm_cov_dir().join("lcov.info")
}

fn print_table(measured: &floors::Measured, metric: &str) {
    for (name, c) in measured {
        eprintln!(
            "{name}: {:.1}% lines ({}/{}), {:.1}% {metric} ({}/{})",
            floors::percent(c.line),
            c.line.0,
            c.line.1,
            floors::percent(c.branch),
            c.branch.0,
            c.branch.1
        );
    }
}

fn write_record(record: &floors::Record) -> Result<(), String> {
    std::fs::write(root().join(RECORD), floors::render_record(record)).map_err(|e| format!("cannot write {RECORD}: {e}"))
}

/// The unmeasured record: print the floors to paste (or write them with `--update`); never a failure.
fn bootstrap(record: &floors::Record, measured: &floors::Measured, update: bool) -> Result<(), String> {
    let proposed = floors::proposed(record, measured);
    if update {
        write_record(&proposed)?;
        eprintln!("measured floors written to {RECORD}; commit it");
    } else {
        eprintln!("coverage/floors.json is not measured yet (bootstrap). Paste this in:\n{}", floors::render_record(&proposed));
    }
    for c in expected_crates(&root()).iter().filter(|c| !measured.contains_key(*c)) {
        eprintln!("note: {c} is not in the coverage report; it would get no floor");
    }
    Ok(())
}

/// What to do with a measurement, given the record. Returns the failures (empty when fine).
fn judge(record: &floors::Record, measured: &floors::Measured, metric: &str, update: bool) -> Result<Vec<String>, String> {
    if !record.measured {
        return bootstrap(record, measured, update).map(|()| Vec::new());
    }
    let mut bad = floors::compare(record, measured, metric);
    bad.extend(floors::missing_crates(record, &expected_crates(&root())));
    if !update {
        if bad.is_empty() {
            floors::behind(record, measured)
                .iter()
                .for_each(|b| eprintln!("notice: the record is behind: {b}. `cargo xtask coverage --update` raises it"));
        }
        return Ok(bad);
    }
    if record.branch_metric != metric {
        return Ok(bad);
    }
    // A raise records every measured crate, so "no floor" is fixed by it; a low crate is still a failure.
    write_record(&floors::raised(record, measured))?;
    eprintln!("floors raised in {RECORD}; they ride the next real change");
    Ok(bad.into_iter().filter(|b| !b.contains("no floor")).collect())
}

/// `cargo xtask coverage [--update] [--branch]`.
pub fn run(mut args: pico_args::Arguments) -> Result<ExitCode, String> {
    let update = args.contains("--update");
    let branch = args.contains("--branch");
    let metric = if branch { "branch" } else { "region" };
    let record = read_record()?;
    floors::milestones_ascend(&record)?;
    if let Some(base) = base_record(DEFAULT_BASE)? {
        let lowered = floors::dropped(&base, &record);
        if !lowered.is_empty() {
            return Ok(finish("coverage", Err(lowered)));
        }
    }
    let measured = measure(branch)?;
    print_table(&measured, metric);
    let bad = judge(&record, &measured, metric, update)?;
    Ok(finish("coverage", if bad.is_empty() { Ok(()) } else { Err(bad) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The guard test: the committed floors must not be lower than the ones on the base ref.
    #[test]
    fn floors_do_not_drop_below_the_base_ref() {
        let current = read_record().expect("coverage/floors.json is valid");
        match base_record(DEFAULT_BASE).expect("the base record parses") {
            Some(base) => {
                let bad = floors::dropped(&base, &current);
                assert!(bad.is_empty(), "floors dropped against {DEFAULT_BASE}:\n{}", bad.join("\n"));
            }
            None => eprintln!("note: no {DEFAULT_BASE}:{RECORD} here; floor-drop guard skipped (nothing to compare with)"),
        }
    }

    #[test]
    fn the_committed_record_covers_every_crate_once_measured() {
        let record = read_record().unwrap();
        let crates = expected_crates(&root());
        assert!(crates.contains(&"foliolum-pub".to_string()) && crates.contains(&"foliolum-api".to_string()), "{crates:?}");
        let bad = floors::missing_crates(&record, &crates);
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    fn measured_one(line: (u64, u64)) -> floors::Measured {
        floors::Measured::from([("a".to_string(), floors::Cov { line, branch: line })])
    }

    #[test]
    fn a_measured_record_fails_below_its_floor_and_an_unmeasured_one_does_not() {
        let mut record = floors::bootstrap_record();
        assert!(judge(&record, &measured_one((1, 10)), "region", false).unwrap().is_empty());
        record.measured = true;
        record.floors.insert("a".into(), floors::Floor { line: 50, branch: 50 });
        let bad = judge(&record, &measured_one((1, 10)), "region", false).unwrap();
        assert!(bad.iter().any(|b| b.contains("below the floor")), "{bad:?}");
        let wrong = judge(&record, &measured_one((9, 10)), "branch", false).unwrap();
        assert!(wrong.iter().any(|b| b.contains("second floor")), "{wrong:?}");
    }
}
