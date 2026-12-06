//! Plumbing shared by the quality-gate subcommands (`coverage`, `changed-lines`, `tests-ran`, `size`):
//! running tools, git, and reporting a result as an exit code.
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

use crate::{changed_lines, coverage, root, size, tests_ran};

/// Runs the quality subcommand `cmd`; `args` are what follows it.
pub fn dispatch(cmd: &str, args: pico_args::Arguments) -> ExitCode {
    let result = match cmd {
        "coverage" => coverage::run(args),
        "changed-lines" => changed_lines::run(args),
        "tests-ran" => tests_ran::run(args),
        _ => size::run(args),
    };
    match result {
        Ok(code) => code,
        Err(why) => {
            eprintln!("xtask {cmd}: {why}");
            ExitCode::from(1)
        }
    }
}

/// A cargo command in the workspace root.
pub fn cargo(args: &[&str]) -> Command {
    let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    c.args(args).current_dir(root());
    c
}

/// Runs `cmd` to completion, echoing its output (stdout and stderr merged) as it arrives, and returns
/// that output. An unsuccessful exit is an `Err`.
pub fn run_capture(mut cmd: Command) -> Result<String, String> {
    let (reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    // Plain output keeps the log readable and the test-count parser exact.
    cmd.env("CARGO_TERM_COLOR", "never");
    cmd.stdout(Stdio::from(writer.try_clone().map_err(|e| e.to_string())?)).stderr(Stdio::from(writer));
    let shown = format!("{cmd:?}");
    let mut child = cmd.spawn().map_err(|e| format!("could not start {shown}: {e}"))?;
    drop(cmd); // closes the parent's copies of the write end so the reader sees EOF
    let mut all = String::new();
    for line in BufReader::new(reader).lines() {
        let line = line.map_err(|e| e.to_string())?;
        eprintln!("{line}");
        all.push_str(&line);
        all.push('\n');
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() { Ok(all) } else { Err(format!("{shown} exited with {status}")) }
}

/// Runs a command with inherited output; an unsuccessful exit is an `Err`.
pub fn check(mut cmd: Command) -> Result<(), String> {
    let status = cmd.status().map_err(|e| format!("could not start {cmd:?}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{cmd:?} exited with {status}")) }
}

/// Runs git in the workspace root; the error carries the command and git's own message.
pub fn git_checked(args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").args(args).current_dir(root()).output().map_err(|e| format!("could not start `git {}`: {e}", args.join(" ")))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("`git {}` exited with {}: {}", args.join(" "), out.status, String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Where this run's coverage output goes: `<target>/llvm-cov` (`$CARGO_TARGET_DIR` when set, as CI does).
pub fn llvm_cov_dir() -> PathBuf {
    let target = match std::env::var_os("CARGO_TARGET_DIR").filter(|v| !v.is_empty()) {
        Some(v) => root().join(v),
        None => root().join("target"),
    };
    target.join("llvm-cov")
}

/// Fails with a clear message unless `cargo <sub> --version` runs.
pub fn require_cargo_tool(tool: &str, sub: &str, install: &str) -> Result<(), String> {
    let probe = cargo(&[sub, "--version"]).output();
    match probe {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(format!(
            "{tool} is not available: `cargo {sub} --version` failed ({}). Install it with `{install}`",
            String::from_utf8_lossy(&o.stderr).trim()
        )),
        Err(e) => Err(format!("{tool} is not available: could not start cargo: {e}. Install it with `{install}`")),
    }
}

/// Turns a result into the exit code: 0 on success, 2 with the reasons printed on failure.
pub fn finish(what: &str, r: Result<(), Vec<String>>) -> ExitCode {
    match r {
        Ok(()) => {
            eprintln!("{what}: ok");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{what}: FAILED:");
            why.iter().for_each(|w| eprintln!("  {w}"));
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_exits_2_and_success_exits_0() {
        assert_eq!(format!("{:?}", finish("x", Ok(()))), format!("{:?}", ExitCode::SUCCESS));
        assert_eq!(format!("{:?}", finish("x", Err(vec!["bad".into()]))), format!("{:?}", ExitCode::from(2)));
    }

    #[test]
    fn captured_output_is_returned_and_a_failing_command_is_an_error() {
        let ok = run_capture({
            let mut c = Command::new("git");
            c.arg("--version");
            c
        })
        .unwrap();
        assert!(ok.starts_with("git version"), "{ok}");
        let mut bad = Command::new("git");
        bad.arg("no-such-subcommand-xyz");
        assert!(run_capture(bad).unwrap_err().contains("exited with"));
    }

    #[test]
    fn git_errors_name_the_command() {
        let e = git_checked(&["rev-parse", "--verify", "--quiet", "no-such-ref-xyz^{commit}"]).unwrap_err();
        assert!(e.contains("rev-parse"), "{e}");
        assert!(git_checked(&["rev-parse", "HEAD"]).is_ok());
    }

    #[test]
    fn a_missing_cargo_tool_says_how_to_install_it() {
        let e = require_cargo_tool("cargo-nonesuch", "nonesuch-subcommand", "cargo install cargo-nonesuch").unwrap_err();
        assert!(e.contains("cargo-nonesuch") && e.contains("cargo install cargo-nonesuch"), "{e}");
    }
}
