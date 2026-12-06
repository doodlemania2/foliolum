//! `cargo xtask size [--update-grandfather]`: the size caps on our non-test Rust source: a file of at
//! most 500 lines, a function of at most 80 lines, cognitive complexity at most 10. Function length and
//! complexity come from clippy (`too_many_lines`, `cognitive_complexity`; thresholds in clippy.toml).
//!
//! Code that broke a cap before the gate existed is listed in `size-grandfather.txt`, one key per line:
//! `file <path>`, `fn <path>::<name>` or `complexity <path>::<name>`. The list only shrinks: a new
//! offender fails, and so does an entry that no longer offends, until it is removed (or
//! `--update-grandfather` removes it). Nothing here ever adds an entry.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};

use crate::quality::{cargo, finish};
use crate::{changed, clippy_json, root, testcode};

pub const MAX_FILE_LINES: usize = 500;
pub const MAX_FN_LINES: u32 = 80;
pub const MAX_COMPLEXITY: u32 = 10;
const GRANDFATHER: &str = "size-grandfather.txt";
const API_DIR: &str = "services/foliolum-api";

pub type Keys = BTreeSet<String>;

/// Parses the grandfather file: blank lines and `#` comments are skipped; every other line must be a key.
pub fn parse_grandfather(text: &str) -> Result<Keys, String> {
    let mut out = Keys::new();
    for (i, line) in text.lines().enumerate().map(|(i, l)| (i + 1, l.trim())).filter(|(_, l)| !l.is_empty() && !l.starts_with('#')) {
        let ok = ["file ", "fn ", "complexity "].iter().any(|p| line.starts_with(p));
        if !ok || !out.insert(line.to_string()) {
            return Err(format!(
                "{GRANDFATHER}:{i}: `{line}` is not a unique `file <path>`, `fn <path>::<name>` or `complexity <path>::<name>` entry"
            ));
        }
    }
    Ok(out)
}

pub fn render_grandfather(keys: &Keys) -> String {
    let header = format!(
        "# Code that broke a size cap (file {MAX_FILE_LINES} lines, function {MAX_FN_LINES} lines, cognitive complexity {MAX_COMPLEXITY}) before the gate\n\
         # existed. This list only shrinks: `cargo xtask size` fails on a new offender and on an entry that no longer\n\
         # offends; `cargo xtask size --update-grandfather` removes the fixed ones. Never add a line: split the code.\n"
    );
    format!("{header}{}", keys.iter().map(|k| format!("{k}\n")).collect::<String>())
}

/// The result of comparing today's offenders with the grandfather list.
#[derive(Debug, PartialEq, Eq)]
pub struct Verdict {
    /// Offending and not listed: a failure.
    pub new: Vec<String>,
    /// Listed and no longer offending: a failure until removed.
    pub stale: Vec<String>,
}

pub fn judge(current: &Keys, grandfather: &Keys) -> Verdict {
    Verdict { new: current.difference(grandfather).cloned().collect(), stale: grandfather.difference(current).cloned().collect() }
}

/// `file <path>` keys for files over the cap, given each file's non-test line count.
pub fn file_offenders(files: &[(String, usize)]) -> Keys {
    files.iter().filter(|(_, n)| *n > MAX_FILE_LINES).map(|(p, _)| format!("file {p}")).collect()
}

/// Our non-test source files: `crates/*/src`, `apps/*/src`, `xtask/src` and the API service's `src`.
fn source_files(root: &Path) -> Vec<PathBuf> {
    let mut stack: Vec<PathBuf> = vec![root.join("xtask/src"), root.join(API_DIR).join("src")];
    for group in ["crates", "apps"] {
        stack.extend(std::fs::read_dir(root.join(group)).into_iter().flatten().flatten().map(|e| e.path().join("src")));
    }
    let mut out = Vec::new();
    while let Some(p) = stack.pop() {
        if p.is_dir() {
            stack.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
        } else if p.extension().is_some_and(|e| e == "rs") && !changed::is_test_file(&p.to_string_lossy()) {
            out.push(p);
        }
    }
    out.sort();
    out
}

fn long_files(root: &Path) -> Result<Keys, String> {
    let mut counted = Vec::new();
    for p in source_files(root) {
        let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().into_owned();
        counted.push((rel, testcode::non_test_lines(&text)));
    }
    Ok(file_offenders(&counted))
}

/// Runs clippy with only the two size lints on, in the root workspace or (with `dir`) in a nested one,
/// and returns the offenders.
fn clippy_offenders(dir: Option<&str>, prefix: &str) -> Result<Keys, String> {
    let scope: &[&str] = if dir.is_some() { &[] } else { &["--workspace"] };
    let lints = ["-A", "clippy::all", "-W", "clippy::too_many_lines", "-W", "clippy::cognitive_complexity"];
    let mut cmd = cargo(&[&["clippy"], scope, &["--message-format=json", "--"], &lints].concat());
    if let Some(d) = dir {
        cmd.current_dir(root().join(d));
    }
    let out = cmd.stdout(Stdio::piped()).stderr(Stdio::inherit()).output().map_err(|e| format!("could not start {cmd:?}: {e}"))?;
    clippy_json::offenders(&String::from_utf8_lossy(&out.stdout), prefix)
}

fn all_offenders(root: &Path) -> Result<Keys, String> {
    let mut keys = long_files(root)?;
    keys.extend(clippy_offenders(None, "")?);
    keys.extend(clippy_offenders(Some(API_DIR), &format!("{API_DIR}/"))?);
    Ok(keys)
}

/// The failures to print for a verdict. With `removing`, stale entries are being removed, not reported.
fn failures(v: &Verdict, removing: bool) -> Vec<String> {
    let mut out: Vec<String> = v.new.iter().map(|k| format!("new offender (split the code, do not list it): {k}")).collect();
    if !removing {
        out.extend(v.stale.iter().map(|k| format!("fixed, remove it from {GRANDFATHER}: {k} (or run `cargo xtask size --update-grandfather`)")));
    }
    out
}

/// Removes the stale entries from the file. It cannot add: it only subtracts from what was read.
fn remove_stale(path: &Path, grandfather: &Keys, stale: &[String]) -> Result<(), String> {
    let kept: Keys = grandfather.iter().filter(|k| !stale.contains(k)).cloned().collect();
    std::fs::write(path, render_grandfather(&kept)).map_err(|e| format!("cannot write {GRANDFATHER}: {e}"))?;
    eprintln!("removed {} fixed entries from {GRANDFATHER}; commit it", stale.len());
    Ok(())
}

pub fn run(mut args: pico_args::Arguments) -> Result<ExitCode, String> {
    let update = args.contains("--update-grandfather");
    let path = root().join(GRANDFATHER);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {GRANDFATHER}: {e}"))?;
    let grandfather = parse_grandfather(&text)?;
    let current = all_offenders(&root())?;
    let verdict = judge(&current, &grandfather);
    if update && !verdict.stale.is_empty() {
        remove_stale(&path, &grandfather, &verdict.stale)?;
    }
    eprintln!("size: {} offenders now, {} grandfathered", current.len(), grandfather.len());
    let bad = failures(&verdict, update);
    Ok(finish("size", if bad.is_empty() { Ok(()) } else { Err(bad) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(items: &[&str]) -> Keys {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn a_new_offender_fails_and_a_listed_one_does_not() {
        let gf = keys(&["fn crates/a/src/x.rs::old"]);
        let v = judge(&keys(&["fn crates/a/src/x.rs::old", "fn crates/a/src/x.rs::fresh"]), &gf);
        assert_eq!(v, Verdict { new: vec!["fn crates/a/src/x.rs::fresh".into()], stale: vec![] });
        assert_eq!(failures(&v, false).len(), 1);
        assert!(judge(&gf, &gf).new.is_empty());
    }

    #[test]
    fn a_fixed_entry_fails_until_it_is_removed() {
        let v = judge(&Keys::new(), &keys(&["file crates/a/src/x.rs"]));
        assert_eq!(v.stale, ["file crates/a/src/x.rs"]);
        assert!(failures(&v, false)[0].contains("remove it"));
        assert!(failures(&v, true).is_empty(), "--update-grandfather removes it, so it is not a failure");
    }

    #[test]
    fn removing_never_hides_a_new_offender() {
        let v = judge(&keys(&["fn a.rs::n"]), &keys(&["fn a.rs::gone"]));
        assert_eq!(failures(&v, true).len(), 1, "an update removes the stale entry but the new offender still fails");
    }

    #[test]
    fn the_update_only_ever_removes_entries() {
        // nosemgrep: rust.lang.security.temp-dir.temp-dir -- unit test scratch dir, removed at the end; no secrets.
        let dir = std::env::temp_dir().join(format!("foliolum-size-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(GRANDFATHER);
        let before = keys(&["file a.rs", "fn a.rs::f", "complexity a.rs::f"]);
        remove_stale(&file, &before, &["fn a.rs::f".to_string(), "fn never/listed.rs::x".to_string()]).unwrap();
        let after = parse_grandfather(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(after, keys(&["file a.rs", "complexity a.rs::f"]));
        assert!(after.is_subset(&before));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn files_over_the_cap_are_keyed_by_path_and_the_cap_itself_passes() {
        let files = vec![("a.rs".to_string(), 500), ("b.rs".to_string(), 501)];
        assert_eq!(file_offenders(&files), keys(&["file b.rs"]));
    }

    #[test]
    fn the_grandfather_file_round_trips_and_rejects_junk() {
        let k = keys(&["file a.rs", "fn a.rs::f", "complexity a.rs::f"]);
        assert_eq!(parse_grandfather(&render_grandfather(&k)).unwrap(), k);
        assert!(parse_grandfather("function a.rs::f\n").is_err());
        assert!(parse_grandfather("file a.rs\nfile a.rs\n").is_err(), "a duplicate entry is a mistake");
        assert!(parse_grandfather("# only a comment\n\n").unwrap().is_empty());
    }

    #[test]
    fn clippy_toml_holds_the_caps_this_gate_names() {
        let value = |text: &str, key: &str| -> u32 {
            let line = text.lines().find(|l| l.starts_with(key)).unwrap_or_else(|| panic!("no {key}"));
            line.split('=').nth(1).unwrap().trim().parse().unwrap()
        };
        let root_toml = std::fs::read_to_string(root().join("clippy.toml")).unwrap();
        let api_toml = std::fs::read_to_string(root().join(API_DIR).join("clippy.toml")).unwrap();
        for text in [&root_toml, &api_toml] {
            assert_eq!(value(text, "too-many-lines-threshold"), MAX_FN_LINES);
            assert_eq!(value(text, "cognitive-complexity-threshold"), MAX_COMPLEXITY);
        }
    }

    #[test]
    fn the_committed_grandfather_file_parses_and_names_only_our_source() {
        let gf = parse_grandfather(&std::fs::read_to_string(root().join(GRANDFATHER)).unwrap()).unwrap();
        for k in &gf {
            let path = k.split_once(' ').unwrap().1.split("::").next().unwrap();
            assert!(path.ends_with(".rs") && !path.starts_with("upstream/") && !changed::is_test_file(path), "{k}");
        }
    }

    #[test]
    fn our_own_files_are_found_and_upstream_is_not() {
        let files = source_files(&root());
        assert!(files.iter().any(|p| p.ends_with("xtask/src/size.rs")));
        assert!(files.iter().all(|p| !p.to_string_lossy().contains("/upstream/")));
    }
}
