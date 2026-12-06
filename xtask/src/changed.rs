//! The changed-line gate: of the executable lines a change adds or modifies, at least 85% must be
//! covered, and at least 80% of their branches. Inputs are `git diff -U0` and an llvm-cov lcov file
//! with repo-relative paths; the logic is pure.
use std::collections::{BTreeMap, BTreeSet};

use crate::testcode;

pub const LINE_MIN: f64 = 85.0;
pub const BRANCH_MIN: f64 = 80.0;

/// File -> changed (added or modified) line numbers in the new version.
pub type Changed = BTreeMap<String, BTreeSet<u32>>;

/// Parses `git diff -U0`: `+++ b/<path>` names the file, `@@ -a,b +c,d @@` the new range.
pub fn parse_diff(diff: &str) -> Changed {
    let mut out = Changed::new();
    let mut file: Option<String> = None;
    for line in diff.lines() {
        if let Some(p) = line.strip_prefix("+++ ") {
            file = p.strip_prefix("b/").map(str::to_string);
        } else if let (Some(h), Some(f)) = (line.strip_prefix("@@ "), file.as_ref()) {
            let Some(new) = h.split_whitespace().find_map(|t| t.strip_prefix('+')) else { continue };
            let (start, len) = new.split_once(',').unwrap_or((new, "1"));
            let (Ok(start), Ok(len)) = (start.parse::<u32>(), len.parse::<u32>()) else { continue };
            if len > 0 {
                out.entry(f.clone()).or_default().extend(start..start + len);
            }
        }
    }
    out
}

/// Whether coverage is demanded of this file: Rust source of our crates, not tests, not xtask, not
/// DesignCraft, not scripts or config.
pub fn is_countable(path: &str) -> bool {
    let ours = ["crates/", "apps/", "services/foliolum-api/"].iter().any(|p| path.starts_with(p));
    let name = path.rsplit('/').next().unwrap_or(path);
    ours && path.ends_with(".rs") && !is_test_file(path) && name != "build.rs"
}

/// Test sources by name or place: `tests.rs`, `*_test.rs`, `*_tests.rs`, and anything under `tests/`,
/// `benches/` or `examples/`.
pub fn is_test_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let test_file = name == "tests.rs" || name.ends_with("_test.rs") || name.ends_with("_tests.rs");
    test_file || path.split('/').any(|c| matches!(c, "tests" | "benches" | "examples"))
}

/// Keeps only the countable files and drops lines inside `#[cfg(test)]` items. `source` returns a
/// file's text in the working tree (None for a deleted file).
pub fn executable_candidates(changed: &Changed, source: impl Fn(&str) -> Option<String>) -> Changed {
    let mut out = Changed::new();
    for (file, lines) in changed.iter().filter(|(f, _)| is_countable(f)) {
        let Some(text) = source(file) else { continue };
        let ranges = testcode::test_ranges(&text);
        let kept: BTreeSet<u32> = lines.iter().copied().filter(|n| !testcode::in_ranges(&ranges, *n)).collect();
        if !kept.is_empty() {
            out.insert(file.clone(), kept);
        }
    }
    out
}

/// Per file: line -> hit count, and line -> one `taken` flag per branch.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Lcov {
    pub lines: BTreeMap<String, BTreeMap<u32, u64>>,
    pub branches: BTreeMap<String, BTreeMap<u32, Vec<bool>>>,
}

/// Parses lcov. Paths are made repo-relative by stripping `root` (a no-op for paths already relative).
pub fn parse_lcov(text: &str, root: &str) -> Lcov {
    let mut out = Lcov::default();
    let mut file = String::new();
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("SF:") {
            file = rebase(p, root);
        } else if let Some(d) = line.strip_prefix("DA:") {
            let mut it = d.split(',');
            if let (Some(Ok(n)), Some(Ok(c))) = (it.next().map(str::parse::<u32>), it.next().map(str::parse::<u64>)) {
                *out.lines.entry(file.clone()).or_default().entry(n).or_default() += c;
            }
        } else if let Some(b) = line.strip_prefix("BRDA:") {
            let f: Vec<&str> = b.split(',').collect();
            if let (Some(Ok(n)), Some(taken)) = (f.first().map(|s| s.parse::<u32>()), f.get(3)) {
                let hit = taken.parse::<u64>().is_ok_and(|t| t > 0);
                out.branches.entry(file.clone()).or_default().entry(n).or_default().push(hit);
            }
        }
    }
    out
}

/// `/abs/root/crates/a/x.rs` -> `crates/a/x.rs`; an already relative path is unchanged.
pub fn rebase(path: &str, root: &str) -> String {
    let root = root.trim_end_matches('/');
    path.strip_prefix(root).filter(|r| r.starts_with('/')).map_or(path, |r| r.trim_start_matches('/')).to_string()
}

/// Rewrites every `SF:` line of an lcov text to a repo-relative path.
pub fn rebase_lcov(text: &str, root: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        match line.strip_prefix("SF:") {
            Some(p) => out.push_str(&format!("SF:{}", rebase(p, root))),
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

#[derive(Debug, PartialEq)]
pub struct Report {
    pub lines: (u64, u64),
    /// None when no changed line has branch data (stable llvm-cov has none), so the branch gate cannot
    /// be evaluated; the standard then asks for 85% of the changed statements, which `lines` already is.
    pub branches: Option<(u64, u64)>,
}

/// Counts instrumented changed lines and their branches. Lines with no `DA` entry (comments, blank
/// lines, signatures) are not executable and are ignored.
pub fn evaluate(changed: &Changed, lcov: &Lcov) -> Report {
    let (mut cov, mut total, mut bcov, mut btotal) = (0, 0, 0, 0);
    for (file, nums) in changed {
        for n in nums {
            if let Some(hits) = lcov.lines.get(file).and_then(|m| m.get(n)) {
                total += 1;
                cov += u64::from(*hits > 0);
            }
            if let Some(bs) = lcov.branches.get(file).and_then(|m| m.get(n)) {
                btotal += bs.len() as u64;
                bcov += bs.iter().filter(|b| **b).count() as u64;
            }
        }
    }
    Report { lines: (cov, total), branches: (btotal > 0).then_some((bcov, btotal)) }
}

fn pct((c, t): (u64, u64)) -> f64 {
    if t == 0 { 100.0 } else { c as f64 * 100.0 / t as f64 }
}

/// Failures and notes for a report. Notes are printed but do not fail.
pub fn verdict(r: &Report) -> (Vec<String>, Vec<String>) {
    let (mut bad, mut notes) = (Vec::new(), Vec::new());
    if r.lines.1 == 0 {
        notes.push("no executable changed lines: nothing to cover, gate passes".to_string());
    } else if pct(r.lines) < LINE_MIN {
        bad.push(format!("changed lines: {}/{} covered ({:.1}%), need {LINE_MIN}%", r.lines.0, r.lines.1, pct(r.lines)));
    }
    match r.branches {
        Some(b) if pct(b) < BRANCH_MIN => bad.push(format!("changed branches: {}/{} covered ({:.1}%), need {BRANCH_MIN}%", b.0, b.1, pct(b))),
        Some(_) => {}
        None if r.lines.1 > 0 => notes.push("no branch data for the changed lines (stable llvm-cov has none): judged on changed lines alone".into()),
        None => {}
    }
    (bad, notes)
}

/// A coverage file with no records at all means the run measured nothing, so a pass would be vacuous.
pub fn require_data(lcov: &Lcov) -> Result<(), String> {
    if lcov.lines.is_empty() { Err("the lcov file has no line records: the coverage run measured nothing".into()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/crates/a/src/x.rs b/crates/a/src/x.rs\n--- a/crates/a/src/x.rs\n+++ b/crates/a/src/x.rs\n@@ -1,0 +2,3 @@ fn f\n+a\n+b\n+c\n@@ -10 +12 @@\n-old\n+new\n@@ -20,2 +22,0 @@\n-gone\n-gone\ndiff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-a\n+b\n--- a/crates/a/src/old.rs\n+++ /dev/null\n@@ -1,2 +0,0 @@\n";

    const LCOV: &str =
        "TN:\nSF:/w/crates/a/src/x.rs\nDA:2,1\nDA:3,0\nDA:4,5\nDA:12,0\nDA:99,0\nBRDA:3,0,0,1\nBRDA:3,0,1,-\nBRDA:12,0,0,0\nend_of_record\n";

    fn changed(lines: &[u32]) -> Changed {
        Changed::from([("crates/a/src/x.rs".to_string(), lines.iter().copied().collect())])
    }

    #[test]
    fn diff_gives_new_side_line_numbers() {
        let c = parse_diff(DIFF);
        assert_eq!(c["crates/a/src/x.rs"], BTreeSet::from([2, 3, 4, 12]));
        assert_eq!(c["README.md"], BTreeSet::from([1]));
        assert_eq!(c.len(), 2, "pure deletions and deleted files add nothing: {c:?}");
    }

    #[test]
    fn test_scripts_config_xtask_and_upstream_are_not_countable() {
        for yes in ["crates/a/src/x.rs", "apps/foliolum-web/src/main.rs", "services/foliolum-api/src/db.rs"] {
            assert!(is_countable(yes), "{yes}");
        }
        for no in [
            "crates/a/tests/it.rs",
            "services/foliolum-api/tests/api.rs",
            "crates/a/src/tests.rs",
            "crates/a/src/x_test.rs",
            "crates/a/src/x_tests.rs",
            "crates/a/benches/b.rs",
            "crates/a/build.rs",
            "xtask/src/main.rs",
            "upstream/designcraft/crates/x/src/lib.rs",
            "scripts/tool.rs",
            "crates/a/Cargo.toml",
            "crates/a/src/data.json",
            "README.md",
        ] {
            assert!(!is_countable(no), "{no}");
        }
    }

    #[test]
    fn lines_in_cfg_test_modules_and_missing_files_are_dropped() {
        let src = "fn a() {}\nfn b() {}\n#[cfg(test)]\nmod tests {\n    fn t() {}\n}\n";
        let c = Changed::from([
            ("crates/a/src/x.rs".to_string(), BTreeSet::from([1, 5])),
            ("crates/a/src/gone.rs".to_string(), BTreeSet::from([1])),
            ("xtask/src/x.rs".to_string(), BTreeSet::from([1])),
        ]);
        let kept = executable_candidates(&c, |f| (f == "crates/a/src/x.rs").then(|| src.to_string()));
        assert_eq!(kept, changed(&[1]));
    }

    #[test]
    fn lcov_paths_are_made_repo_relative() {
        let l = parse_lcov(LCOV, "/w");
        assert_eq!(l.lines["crates/a/src/x.rs"][&4], 5);
        assert_eq!(l.branches["crates/a/src/x.rs"][&3], vec![true, false]);
        assert_eq!(rebase("/w/crates/a.rs", "/w/"), "crates/a.rs");
        assert_eq!(rebase("/wx/crates/a.rs", "/w"), "/wx/crates/a.rs");
        assert_eq!(rebase("crates/a.rs", "/w"), "crates/a.rs");
        assert_eq!(parse_lcov(&rebase_lcov(LCOV, "/w"), "/elsewhere"), l);
    }

    #[test]
    fn evaluate_counts_only_changed_executable_lines() {
        let r = evaluate(&changed(&[2, 3, 4, 12, 50]), &parse_lcov(LCOV, "/w"));
        // 2, 3, 4 and 12 are instrumented; 2 and 4 are covered. 50 is not executable.
        assert_eq!(r.lines, (2, 4));
        assert_eq!(r.branches, Some((1, 3)));
        assert_eq!(verdict(&r).0.len(), 2);
    }

    #[test]
    fn a_change_below_the_line_or_branch_minimum_goes_red() {
        assert!(verdict(&Report { lines: (17, 20), branches: Some((4, 5)) }).0.is_empty());
        let line = verdict(&Report { lines: (84, 100), branches: Some((8, 10)) }).0;
        assert_eq!(line.len(), 1);
        assert!(line[0].contains("84.0%"), "{line:?}");
        let branch = verdict(&Report { lines: (100, 100), branches: Some((79, 100)) }).0;
        assert_eq!(branch.len(), 1);
        assert!(branch[0].contains("branches"), "{branch:?}");
    }

    #[test]
    fn exactly_the_minimums_pass() {
        assert!(verdict(&Report { lines: (85, 100), branches: Some((80, 100)) }).0.is_empty());
    }

    #[test]
    fn no_executable_changed_lines_pass_and_say_so() {
        let (bad, notes) = verdict(&Report { lines: (0, 0), branches: None });
        assert!(bad.is_empty());
        assert!(notes.iter().any(|n| n.contains("no executable changed lines")), "{notes:?}");
        let (bad, notes) = verdict(&evaluate(&Changed::new(), &parse_lcov(LCOV, "/w")));
        assert!(bad.is_empty() && notes.len() == 1);
    }

    #[test]
    fn without_branch_data_the_line_gate_alone_decides() {
        let (bad, notes) = verdict(&Report { lines: (9, 10), branches: None });
        assert!(bad.is_empty());
        assert!(notes.iter().any(|n| n.contains("no branch data")), "{notes:?}");
        assert_eq!(verdict(&Report { lines: (1, 10), branches: None }).0.len(), 1);
    }

    #[test]
    fn an_lcov_with_no_records_is_an_error_not_a_pass() {
        assert!(require_data(&parse_lcov("", "/w")).is_err());
        assert!(require_data(&parse_lcov("TN:\nend_of_record\n", "/w")).is_err());
        assert!(require_data(&parse_lcov(LCOV, "/w")).is_ok());
    }
}
