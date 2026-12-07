//! `cargo xtask changed-lines --base REV [--lcov FILE]`: git and file plumbing around the pure logic
//! in `changed.rs`. Reads the lcov file `cargo xtask coverage` writes.
use std::process::ExitCode;

use crate::coverage::{DEFAULT_BASE, lcov_path};
use crate::quality::{finish, git_checked};
use crate::{changed, root};

/// Fails with a clear message when `base` is not a commit here (CI checks out with full history, so
/// `origin/<base>` exists there; a shallow checkout is the usual cause).
pub fn require_ref(base: &str) -> Result<(), String> {
    git_checked(&["rev-parse", "--verify", "--quiet", &format!("{base}^{{commit}}")]).map(|_| ()).map_err(|e| {
        format!("base ref `{base}` does not resolve ({e}); fetch it (`git fetch origin`), check out with full history, or pass --base REV")
    })
}

/// The changed lines of our Rust source since the merge base with `base`, working tree included.
fn changed_since(base: &str) -> Result<changed::Changed, String> {
    require_ref(base)?;
    let merge_base = git_checked(&["merge-base", base, "HEAD"])?;
    let diff = git_checked(&["diff", "--no-color", "--no-renames", "-U0", merge_base.trim(), "--", "crates", "apps", "services/foliolum-api"])?;
    Ok(changed::parse_diff(&diff))
}

/// The changed executable lines that no test ran, per file, for the failure message.
fn uncovered(candidates: &changed::Changed, lcov: &changed::Lcov) -> Vec<String> {
    let mut out = Vec::new();
    for (file, lines) in candidates {
        let missed: Vec<String> = lines.iter().filter(|n| lcov.lines.get(file).and_then(|m| m.get(n)) == Some(&0)).map(u32::to_string).collect();
        if !missed.is_empty() {
            out.push(format!("not covered: {file}: {}", missed.join(", ")));
        }
    }
    out
}

pub fn run(mut args: pico_args::Arguments) -> Result<ExitCode, String> {
    let base: String = args.opt_value_from_str("--base").map_err(|e| e.to_string())?.unwrap_or_else(|| DEFAULT_BASE.to_string());
    let lcov_file = args.opt_value_from_str::<_, std::path::PathBuf>("--lcov").map_err(|e| e.to_string())?.map_or_else(lcov_path, |f| root().join(f));
    let text =
        std::fs::read_to_string(&lcov_file).map_err(|e| format!("cannot read {}: {e} (run `cargo xtask coverage` first)", lcov_file.display()))?;
    let lcov = changed::parse_lcov(&text, &root().to_string_lossy());
    changed::require_data(&lcov)?;
    let candidates = changed::executable_candidates(&changed_since(&base)?, |f| std::fs::read_to_string(root().join(f)).ok());
    let report = changed::evaluate(&candidates, &lcov);
    let (mut bad, notes) = changed::verdict(&report);
    notes.iter().for_each(|n| eprintln!("note: {n}"));
    eprintln!("changed executable lines covered: {}/{}; changed branches: {:?}", report.lines.0, report.lines.1, report.branches);
    if !bad.is_empty() {
        bad.extend(uncovered(&candidates, &lcov));
    }
    Ok(finish("changed-lines", if bad.is_empty() { Ok(()) } else { Err(bad) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unresolvable_base_is_named_in_the_error() {
        let e = require_ref("origin/no-such-branch-xyz").unwrap_err();
        assert!(e.contains("origin/no-such-branch-xyz") && e.contains("--base"), "{e}");
        assert!(require_ref("HEAD").is_ok());
    }

    #[test]
    fn uncovered_lines_are_listed_per_file() {
        let lcov = changed::parse_lcov("SF:crates/a/x.rs\nDA:1,0\nDA:2,3\nDA:4,0\nend_of_record\n", "/w");
        let c = changed::Changed::from([("crates/a/x.rs".to_string(), [1, 2, 3, 4].into_iter().collect())]);
        assert_eq!(uncovered(&c, &lcov), ["not covered: crates/a/x.rs: 1, 4"]);
    }

    #[test]
    fn changes_since_head_are_empty_for_countable_files_only_when_nothing_changed_there() {
        let c = changed_since("HEAD").unwrap();
        // The working tree may hold edits (this very change), but never lines of a file we do not count.
        let candidates = changed::executable_candidates(&c, |_| Some(String::new()));
        assert!(candidates.keys().all(|f| changed::is_countable(f)));
    }
}
