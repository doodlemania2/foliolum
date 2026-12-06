//! Reads `cargo clippy --message-format=json` output for the two size lints and names each offending
//! function by file and name, not by line, so an entry survives edits above it.
use std::collections::BTreeSet;

use serde_json::Value;

/// `fn parse_with_budget(...)` -> `parse_with_budget`, from the source line a lint points at.
pub fn fn_name(source_line: &str) -> Option<String> {
    let after = source_line.split("fn ").nth(1)?;
    let name: String = after.trim_start().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    (!name.is_empty()).then_some(name)
}

/// The grandfather key for one lint message, or `None` for any other message. `prefix` is put before
/// the file name (the API service is linted from its own directory, so its paths are relative to it).
fn key_of(message: &Value, prefix: &str) -> Option<Result<String, String>> {
    let kind = match message.pointer("/code/code").and_then(Value::as_str)? {
        "clippy::too_many_lines" => "fn",
        "clippy::cognitive_complexity" => "complexity",
        _ => return None,
    };
    let span = message.get("spans")?.as_array()?.iter().find(|s| s.get("is_primary").and_then(Value::as_bool) == Some(true))?;
    let file = span.get("file_name").and_then(Value::as_str)?;
    if file.starts_with("upstream/") || file.starts_with('/') || file.starts_with("..") {
        return None; // not ours: DesignCraft, the registry, the standard library
    }
    let text = span.pointer("/text/0/text").and_then(Value::as_str).unwrap_or_default();
    let line = span.get("line_start").and_then(Value::as_u64).unwrap_or(0);
    Some(match fn_name(text) {
        Some(name) => Ok(format!("{kind} {prefix}{file}::{name}")),
        None => Err(format!("{prefix}{file}:{line}: cannot name the function in `{}`", text.trim())),
    })
}

/// Every size offender in clippy's JSON lines. Fails when the build did not finish successfully: a
/// run that never compiled has no offenders to report, and silence would pass the gate.
pub fn offenders(stdout: &str, prefix: &str) -> Result<BTreeSet<String>, String> {
    let (mut out, mut finished, mut unnamed) = (BTreeSet::new(), false, Vec::new());
    for line in stdout.lines().filter(|l| l.starts_with('{')) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        match v.get("reason").and_then(Value::as_str) {
            Some("build-finished") => finished = v.get("success").and_then(Value::as_bool) == Some(true),
            Some("compiler-message") => match v.get("message").and_then(|m| key_of(m, prefix)) {
                Some(Ok(key)) => {
                    out.insert(key);
                }
                Some(Err(why)) => unnamed.push(why),
                None => {}
            },
            _ => {}
        }
    }
    if !finished {
        return Err("clippy did not finish a successful build, so its size report is not trustworthy".into());
    }
    if unnamed.is_empty() { Ok(out) } else { Err(unnamed.join("\n")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(code: &str, file: &str, text: &str) -> String {
        format!(
            r#"{{"reason":"compiler-message","message":{{"code":{{"code":"{code}"}},"spans":[{{"is_primary":true,"file_name":"{file}","line_start":7,"text":[{{"text":"{text}"}}]}}]}}}}"#
        )
    }

    const DONE: &str = r#"{"reason":"build-finished","success":true}"#;

    #[test]
    fn names_come_from_the_function_header() {
        assert_eq!(fn_name("fn parse_with_budget(b: &[u8]) -> R {").as_deref(), Some("parse_with_budget"));
        assert_eq!(fn_name("    pub(crate) async fn go<T>(x: T) {").as_deref(), Some("go"));
        assert_eq!(fn_name("let x = 1;"), None);
    }

    #[test]
    fn both_lints_become_keys_and_other_lints_and_foreign_files_are_ignored() {
        let out = [
            msg("clippy::too_many_lines", "crates/a/src/x.rs", "fn long() {"),
            msg("clippy::cognitive_complexity", "crates/a/src/x.rs", "    pub fn tangled(&self) {"),
            msg("clippy::needless_return", "crates/a/src/x.rs", "fn other() {"),
            msg("clippy::too_many_lines", "upstream/designcraft/x.rs", "fn theirs() {"),
            msg("clippy::too_many_lines", "/home/u/.cargo/registry/y.rs", "fn dep() {"),
            DONE.to_string(),
        ]
        .join("\n");
        let got = offenders(&out, "").unwrap();
        assert_eq!(got.into_iter().collect::<Vec<_>>(), ["complexity crates/a/src/x.rs::tangled", "fn crates/a/src/x.rs::long"]);
    }

    #[test]
    fn the_prefix_places_a_nested_workspace_s_paths_in_the_repo() {
        let out = [msg("clippy::too_many_lines", "src/db.rs", "fn big() {"), DONE.to_string()].join("\n");
        assert!(offenders(&out, "services/foliolum-api/").unwrap().contains("fn services/foliolum-api/src/db.rs::big"));
    }

    #[test]
    fn a_build_that_did_not_finish_is_an_error_not_an_empty_report() {
        assert!(offenders("", "").is_err());
        assert!(offenders(r#"{"reason":"build-finished","success":false}"#, "").is_err());
        assert!(offenders(&msg("clippy::too_many_lines", "crates/a/src/x.rs", "fn f() {"), "").is_err());
    }

    #[test]
    fn a_lint_that_cannot_be_named_is_an_error() {
        let out = [msg("clippy::too_many_lines", "crates/a/src/x.rs", "let c = || {"), DONE.to_string()].join("\n");
        assert!(offenders(&out, "").unwrap_err().contains("cannot name"));
    }
}
