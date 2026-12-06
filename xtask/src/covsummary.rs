//! Reads `cargo llvm-cov report --json --summary-only` and sums it per crate.
use serde_json::Value;

use crate::floors::{Cov, Measured};

/// The `--ignore-filename-regex` for every llvm-cov call: DesignCraft (`upstream/`), xtask, and test,
/// bench and example sources are not what the floors are about.
pub const IGNORE_FILENAME_REGEX: &str = r"(^|/)(upstream|xtask|tests|benches|examples)/|/(tests|[^/]+_tests?)\.rs$";

/// The crate a source file belongs to, from its path (absolute or relative to `root`): `crates/<x>/src/`
/// and `apps/<x>/src/` give `x`, `services/foliolum-api/src/` gives `foliolum-api`. Anything else
/// (xtask, upstream, dependencies, files outside `src`) is not ours to measure.
pub fn crate_of(path: &str, root: &str) -> Option<String> {
    let rel = path.strip_prefix(root.trim_end_matches('/')).map_or(path, |r| r.trim_start_matches('/'));
    let parts: Vec<&str> = rel.split('/').collect();
    match parts.as_slice() {
        ["crates" | "apps", name, "src", _, ..] => Some((*name).to_string()),
        ["services", "foliolum-api", "src", _, ..] => Some("foliolum-api".to_string()),
        _ => None,
    }
}

fn ratio(v: Option<&Value>) -> (u64, u64) {
    let get = |k: &str| v.and_then(|v| v.get(k)).and_then(Value::as_u64).unwrap_or(0);
    (get("covered"), get("count"))
}

/// Sums the per-file summaries per crate. `branch_metric` is the llvm-cov summary key for the second
/// metric: `regions` on stable, `branches` with `--branch` on nightly.
pub fn measured_from_summary(json: &str, root: &str, branch_metric: &str) -> Result<Measured, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("llvm-cov summary is not JSON: {e}"))?;
    let files = v.pointer("/data/0/files").and_then(Value::as_array).ok_or("llvm-cov summary has no data[0].files")?;
    let mut out = Measured::new();
    for f in files {
        let Some(name) = f.get("filename").and_then(Value::as_str) else { continue };
        let Some(krate) = crate_of(name, root) else { continue };
        let (lines, other) = (ratio(f.pointer("/summary/lines")), ratio(f.pointer(&format!("/summary/{branch_metric}"))));
        let e: &mut Cov = out.entry(krate).or_default();
        e.line = (e.line.0 + lines.0, e.line.1 + lines.1);
        e.branch = (e.branch.0 + other.0, e.branch.1 + other.1);
    }
    if out.is_empty() {
        return Err("llvm-cov summary has no files of ours: the coverage run measured nothing".into());
    }
    Ok(out)
}

/// Adds the crates of `other` into `into`; a crate in both is a bug in the run, not data to merge.
pub fn merge(into: &mut Measured, other: Measured) -> Result<(), String> {
    for (k, v) in other {
        if into.insert(k.clone(), v).is_some() {
            return Err(format!("crate {k} was measured by two workspaces"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMMARY: &str = r#"{"data":[{"files":[
      {"filename":"/w/crates/a/src/x.rs","summary":{"lines":{"count":10,"covered":9},"regions":{"count":20,"covered":10},"branches":{"count":0,"covered":0}}},
      {"filename":"/w/crates/a/src/y/z.rs","summary":{"lines":{"count":10,"covered":5},"regions":{"count":10,"covered":10},"branches":{"count":4,"covered":3}}},
      {"filename":"/w/apps/b/src/main.rs","summary":{"lines":{"count":4,"covered":4},"regions":{"count":4,"covered":2},"branches":{"count":0,"covered":0}}},
      {"filename":"/w/services/foliolum-api/src/lib.rs","summary":{"lines":{"count":2,"covered":1},"regions":{"count":2,"covered":1}}},
      {"filename":"/w/xtask/src/main.rs","summary":{"lines":{"count":9,"covered":0}}},
      {"filename":"/w/upstream/designcraft/crates/x/src/lib.rs","summary":{"lines":{"count":9,"covered":0}}},
      {"filename":"/w/crates/a/tests/it.rs","summary":{"lines":{"count":9,"covered":9}}}
    ]}]}"#;

    #[test]
    fn files_are_summed_per_crate_and_foreign_files_ignored() {
        let m = measured_from_summary(SUMMARY, "/w", "regions").unwrap();
        assert_eq!(m.keys().map(String::as_str).collect::<Vec<_>>(), ["a", "b", "foliolum-api"]);
        assert_eq!(m["a"].line, (14, 20));
        assert_eq!(m["a"].branch, (20, 30));
        assert_eq!(m["foliolum-api"].line, (1, 2));
    }

    #[test]
    fn the_branch_metric_picks_the_other_key() {
        let m = measured_from_summary(SUMMARY, "/w", "branches").unwrap();
        assert_eq!(m["a"].branch, (3, 4));
        assert_eq!(m["foliolum-api"].branch, (0, 0), "a file with no such key counts as nothing instrumented");
    }

    #[test]
    fn crate_of_handles_relative_paths_and_non_src_files() {
        assert_eq!(crate_of("crates/a/src/lib.rs", "/w").as_deref(), Some("a"));
        assert_eq!(crate_of("/w/crates/a/build.rs", "/w"), None);
        assert_eq!(crate_of("/w/services/other/src/x.rs", "/w"), None);
        assert_eq!(crate_of("/home/.cargo/registry/src/x/src/lib.rs", "/w"), None);
    }

    #[test]
    fn a_summary_with_nothing_of_ours_or_broken_json_is_an_error() {
        assert!(measured_from_summary(r#"{"data":[{"files":[]}]}"#, "/w", "regions").unwrap_err().contains("measured nothing"));
        assert!(measured_from_summary("nope", "/w", "regions").is_err());
        assert!(measured_from_summary("{}", "/w", "regions").is_err());
    }

    #[test]
    fn two_workspaces_cannot_claim_the_same_crate() {
        let one = measured_from_summary(SUMMARY, "/w", "regions").unwrap();
        let mut all = Measured::new();
        merge(&mut all, one.clone()).unwrap();
        assert!(merge(&mut all, one).unwrap_err().contains("two workspaces"));
    }
}
