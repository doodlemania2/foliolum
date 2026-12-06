//! The zero-test guard: a green test run that executed no tests verified nothing. `cargo xtask tests-ran
//! --min N FILE` reads the output of `cargo test` or `cargo llvm-cov` and fails when fewer than N tests
//! ran (and always when none did), or when any test binary reported a failure.
use std::path::PathBuf;
use std::process::ExitCode;

/// What a test run's output says.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// Tests executed: passed plus failed, over every `test result:` line (ignored tests did not run).
    pub executed: u64,
    /// `test result:` lines that were not `ok`.
    pub failed_binaries: u64,
    /// `test result:` lines seen at all.
    pub result_lines: u64,
}

/// Drops ANSI escape sequences, so a log with colour forced on parses like a plain one.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
        } else if chars.next_if_eq(&'[').is_some() {
            while chars.next_if(|n| ('\x20'..='\x3f').contains(n)).is_some() {}
            chars.next();
        }
    }
    out
}

/// The number written just before `word` in `s`: `"2 passed; 1 failed"` and `"failed"` give 1.
fn number_before(s: &str, word: &str) -> Option<u64> {
    let head = s.split(word).next().filter(|_| s.contains(word))?;
    head.trim_end().rsplit(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// Reads libtest's summary lines: `test result: ok. 2 passed; 0 failed; 0 ignored; ...`.
pub fn parse(output: &str) -> Run {
    let mut run = Run::default();
    for line in output.lines() {
        let line = strip_ansi(line);
        let Some(rest) = line.trim().strip_prefix("test result:") else { continue };
        run.result_lines += 1;
        if !rest.trim_start().starts_with("ok") {
            run.failed_binaries += 1;
        }
        run.executed += number_before(rest, "passed").unwrap_or(0) + number_before(rest, "failed").unwrap_or(0);
    }
    run
}

/// Ok with a one-line summary, or the reason the run proves nothing.
pub fn verdict(run: &Run, min: u64) -> Result<String, String> {
    if run.result_lines == 0 {
        return Err("no `test result:` line in the output: the tests did not run, or this is not test output".into());
    }
    if run.executed == 0 {
        return Err(format!("the run executed 0 tests ({} test binaries reported)", run.result_lines));
    }
    if run.failed_binaries > 0 {
        return Err(format!("{} test binaries reported failures ({} tests executed)", run.failed_binaries, run.executed));
    }
    if run.executed < min {
        return Err(format!("the run executed {} tests, below the minimum of {min}", run.executed));
    }
    Ok(format!("{} tests executed (minimum {min})", run.executed))
}

/// The guard over a whole output text. `min` below 1 is raised to 1: zero tests never passes.
pub fn check(output: &str, min: u64) -> Result<String, String> {
    verdict(&parse(output), min.max(1))
}

/// `cargo xtask tests-ran --min N FILE`.
pub fn run(mut args: pico_args::Arguments) -> Result<ExitCode, String> {
    let min: u64 = args.opt_value_from_str("--min").map_err(|e| e.to_string())?.unwrap_or(1);
    let file: PathBuf = args.free_from_str().map_err(|_| "usage: cargo xtask tests-ran --min N FILE".to_string())?;
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    match check(&text, min) {
        Ok(summary) => {
            println!("tests-ran: {summary}");
            Ok(ExitCode::SUCCESS)
        }
        Err(why) => {
            eprintln!("tests-ran: FAILED: {why}");
            Ok(ExitCode::from(2))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "     Running unittests src/lib.rs (target/debug/deps/a-01)\nrunning 2 tests\ntest result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\
   Doc-tests a\nrunning 1 test\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";

    #[test]
    fn counts_passed_and_failed_but_not_ignored() {
        assert_eq!(parse(GOOD), Run { executed: 3, failed_binaries: 0, result_lines: 2 });
        assert!(check(GOOD, 3).unwrap().contains("3 tests"));
    }

    #[test]
    fn zero_passed_goes_red() {
        let zero = "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
        let e = check(zero, 1).unwrap_err();
        assert!(e.contains("0 tests"), "{e}");
        assert!(check(zero, 0).is_err(), "a minimum of 0 must not let an empty run through");
    }

    #[test]
    fn an_empty_file_and_non_test_output_go_red() {
        assert!(check("", 1).unwrap_err().contains("no `test result:`"));
        assert!(check("   Compiling x v0.1.0\n    Finished dev\n", 1).is_err());
    }

    #[test]
    fn fewer_than_the_minimum_goes_red_and_the_count_is_printed() {
        let e = check(GOOD, 4).unwrap_err();
        assert!(e.contains("3 tests") && e.contains("minimum of 4"), "{e}");
        assert!(check(GOOD, 3).is_ok());
    }

    #[test]
    fn a_failing_binary_goes_red_even_when_the_count_is_high() {
        let bad = GOOD.replace("test result: ok. 2 passed; 0 failed", "test result: FAILED. 1 passed; 1 failed");
        let e = check(&bad, 1).unwrap_err();
        assert!(e.contains("failures"), "{e}");
    }

    #[test]
    fn coloured_output_counts_the_same() {
        let coloured = GOOD.replace("test result: ok.", "test result: \x1b[32mok\x1b[0m.");
        assert_eq!(parse(&coloured), parse(GOOD));
    }

    #[test]
    fn the_command_reads_a_file_and_sets_the_exit_code() {
        // nosemgrep: rust.lang.security.temp-dir.temp-dir -- unit test scratch dir, removed at the end; no secrets.
        let dir = std::env::temp_dir().join(format!("foliolum-tests-ran-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (good, empty) = (dir.join("good.txt"), dir.join("empty.txt"));
        std::fs::write(&good, GOOD).unwrap();
        std::fs::write(&empty, "").unwrap();
        let args = |f: &std::path::Path, min: &str| pico_args::Arguments::from_vec(vec!["--min".into(), min.into(), f.into()]);
        assert_eq!(run(args(&good, "2")).unwrap(), ExitCode::SUCCESS);
        assert_eq!(run(args(&good, "9")).unwrap(), ExitCode::from(2));
        assert_eq!(run(args(&empty, "1")).unwrap(), ExitCode::from(2));
        assert!(run(args(&dir.join("missing.txt"), "1")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
