//! Coverage floors that only rise. `coverage/floors.json` holds, per crate, a line floor and a second
//! floor (`branch_metric` says what it measures: `region` on stable, `branch` on nightly), each
//! `floor(measured) - MARGIN`, never below 0. Everything here is pure (strings in, values out) so it is
//! tested on fixtures; `coverage.rs` does the tool and git calls.
use std::collections::BTreeMap;

use serde_json::{Value, json};

/// A floor sits this many points below the measurement, so noise does not fail a build.
pub const MARGIN: f64 = 2.0;

/// One crate's floors, in whole percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Floor {
    pub line: u32,
    pub branch: u32,
}

/// A dated step on the way to the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Milestone {
    pub date: String,
    pub target: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Crate name -> floors.
    pub floors: BTreeMap<String, Floor>,
    /// False until real numbers are recorded from CI.
    pub measured: bool,
    /// The goal for every metric.
    pub target: u32,
    pub milestones: Vec<Milestone>,
    /// What the second floor measures: "region" (stable llvm-cov) or "branch" (nightly `--branch`).
    pub branch_metric: String,
}

/// (covered, total) for one metric.
pub type Ratio = (u64, u64);

/// One crate's measurement.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cov {
    pub line: Ratio,
    pub branch: Ratio,
}

pub type Measured = BTreeMap<String, Cov>;

pub fn percent((covered, count): Ratio) -> f64 {
    if count == 0 { 100.0 } else { covered as f64 * 100.0 / count as f64 }
}

/// The floor for a measurement: `floor(pct) - 2`, clamped to 0.
pub fn floor_for(pct: f64) -> u32 {
    (pct.floor() - MARGIN).max(0.0) as u32
}

fn floor_of(c: &Cov) -> Floor {
    Floor { line: floor_for(percent(c.line)), branch: floor_for(percent(c.branch)) }
}

/// The empty record the repo starts with: nothing measured, no floors.
#[cfg(test)]
pub fn bootstrap_record() -> Record {
    let milestones = [("2026-12-31", 70), ("2027-02-28", 78), ("2027-04-30", 85)];
    Record {
        floors: BTreeMap::new(),
        measured: false,
        target: 85,
        milestones: milestones.iter().map(|(d, t)| Milestone { date: (*d).to_string(), target: *t }).collect(),
        branch_metric: "region".into(),
    }
}

fn parse_floor(name: &str, v: &Value) -> Result<Floor, String> {
    let get = |k: &str| {
        v.get(k).and_then(Value::as_u64).filter(|n| *n <= 100).map(|n| n as u32).ok_or_else(|| format!("{name}.{k} must be an integer 0..=100"))
    };
    Ok(Floor { line: get("line")?, branch: get("branch")? })
}

fn parse_milestones(v: &Value) -> Result<Vec<Milestone>, String> {
    let list = v.get("milestones").and_then(Value::as_array).ok_or("floors.json has no \"milestones\" list")?;
    list.iter()
        .map(|m| {
            let date = m.get("date").and_then(Value::as_str).ok_or("a milestone has no \"date\"")?.to_string();
            let target = m.get("target").and_then(Value::as_u64).filter(|n| *n <= 100).ok_or("a milestone needs an integer \"target\" 0..=100")?;
            Ok(Milestone { date, target: target as u32 })
        })
        .collect()
}

pub fn parse_record(json: &str) -> Result<Record, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("floors.json is not JSON: {e}"))?;
    let floors = v.get("floors").and_then(Value::as_object).ok_or("floors.json has no \"floors\" object")?;
    let floors = floors.iter().map(|(k, f)| Ok((k.clone(), parse_floor(k, f)?))).collect::<Result<BTreeMap<_, _>, String>>()?;
    let target = v.get("target").and_then(Value::as_u64).filter(|n| *n <= 100).ok_or("floors.json has no integer \"target\"")? as u32;
    let branch_metric = v.get("branch_metric").and_then(Value::as_str).ok_or("floors.json has no \"branch_metric\"")?.to_string();
    Ok(Record {
        floors,
        measured: v.get("measured").and_then(Value::as_bool).unwrap_or(false),
        target,
        milestones: parse_milestones(&v)?,
        branch_metric,
    })
}

pub fn render_record(record: &Record) -> String {
    let note = if record.measured {
        "Per-crate floors: floor(measured) - 2, never below 0. They only rise (guard tests in xtask). Raise with `cargo xtask coverage --update`; the raise rides the next real change."
    } else {
        "Not measured yet: CI measures once, `cargo xtask coverage` prints the floors to paste, and measured becomes true."
    };
    let floors: BTreeMap<&String, Value> = record.floors.iter().map(|(k, f)| (k, json!({ "line": f.line, "branch": f.branch }))).collect();
    let milestones: Vec<Value> = record.milestones.iter().map(|m| json!({ "date": m.date, "target": m.target })).collect();
    let v = json!({
        "note": note,
        "measured": record.measured,
        "target": record.target,
        "branch_metric": record.branch_metric,
        "milestones": milestones,
        "floors": floors,
    });
    format!("{}\n", serde_json::to_string_pretty(&v).expect("a JSON value serialises"))
}

/// What a measured but unrecorded run would record: `floor(measured) - 2` for every crate.
pub fn proposed(record: &Record, measured: &Measured) -> Record {
    let floors = measured.iter().map(|(k, c)| (k.clone(), floor_of(c))).collect();
    Record { floors, measured: true, ..record.clone() }
}

/// Failures of a measurement against the record: below a floor, a recorded crate that was not measured,
/// or a measured crate with no floor. `branch_metric` must be what the run measured.
pub fn compare(record: &Record, measured: &Measured, metric: &str) -> Vec<String> {
    let mut bad = Vec::new();
    if record.branch_metric != metric {
        bad.push(format!("the record's second floor is {} coverage but this run measured {metric}", record.branch_metric));
    }
    for (name, f) in &record.floors {
        let Some(m) = measured.get(name) else {
            bad.push(format!("{name}: has a floor but is missing from the coverage report"));
            continue;
        };
        for (what, got, floor) in [("line", m.line, f.line), (metric, m.branch, f.branch)] {
            if percent(got) < f64::from(floor) {
                bad.push(format!("{name}: {what} coverage {:.1}% is below the floor of {floor}%", percent(got)));
            }
        }
    }
    bad.extend(
        measured.keys().filter(|n| !record.floors.contains_key(*n)).map(|n| format!("{n}: measured but has no floor in coverage/floors.json")),
    );
    bad
}

/// Crates whose floor a `--update` would raise by at least 1: the record is behind. Not a failure.
pub fn behind(record: &Record, measured: &Measured) -> Vec<String> {
    let mut out = Vec::new();
    for (name, f) in &record.floors {
        let Some(m) = measured.get(name) else { continue };
        let now = floor_of(m);
        if now.line > f.line || now.branch > f.branch {
            out.push(format!("{name}: floors {}/{} could rise to {}/{}", f.line, f.branch, now.line, now.branch));
        }
    }
    out
}

/// The record after `--update`: each floor is the larger of the old one and the new `floor_for`.
pub fn raised(record: &Record, measured: &Measured) -> Record {
    let mut floors = record.floors.clone();
    for (name, m) in measured {
        let now = floor_of(m);
        let e = floors.entry(name.clone()).or_insert(Floor { line: 0, branch: 0 });
        *e = Floor { line: e.line.max(now.line), branch: e.branch.max(now.branch) };
    }
    Record { floors, measured: true, ..record.clone() }
}

/// Floors in `current` lower than on the base ref, and crates dropped from the record. Going from
/// unmeasured (no floors) to measured is fine; so is a crate that is new.
pub fn dropped(base: &Record, current: &Record) -> Vec<String> {
    let mut bad = Vec::new();
    for (name, was) in &base.floors {
        match current.floors.get(name) {
            Some(now) if now.line < was.line || now.branch < was.branch => {
                bad.push(format!("{name}: floors fell from {}/{} to {}/{}", was.line, was.branch, now.line, now.branch));
            }
            None => bad.push(format!("{name}: its floors were removed")),
            _ => {}
        }
    }
    if base.measured && !current.measured {
        bad.push("the record went from measured to not measured".into());
    }
    if current.target < base.target {
        bad.push(format!("the target fell from {} to {}", base.target, current.target));
    }
    bad
}

/// The milestones ascend in date and in target, and the last one reaches the target.
pub fn milestones_ascend(record: &Record) -> Result<(), String> {
    let ok_date = |d: &str| d.len() == 10 && d.chars().enumerate().all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() });
    let mut prev: Option<&Milestone> = None;
    for m in &record.milestones {
        if !ok_date(&m.date) {
            return Err(format!("milestone date {:?} is not YYYY-MM-DD", m.date));
        }
        if let Some(p) = prev.filter(|p| p.date >= m.date || p.target >= m.target) {
            return Err(format!("milestones must ascend in date and target: {} ({}) then {} ({})", p.date, p.target, m.date, m.target));
        }
        prev = Some(m);
    }
    match prev {
        Some(last) if last.target == record.target => Ok(()),
        Some(last) => Err(format!("the last milestone is {} but the target is {}", last.target, record.target)),
        None => Err("floors.json has no milestones".into()),
    }
}

/// Every crate must have a floor once measured, so adding a crate cannot dodge the gate.
pub fn missing_crates(record: &Record, crates: &[String]) -> Vec<String> {
    if !record.measured {
        return Vec::new();
    }
    crates.iter().filter(|c| !record.floors.contains_key(*c)).map(|c| format!("{c}: no floor in coverage/floors.json")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(pairs: &[(&str, u32, u32)]) -> Record {
        let floors = pairs.iter().map(|(k, l, b)| (k.to_string(), Floor { line: *l, branch: *b })).collect();
        Record { floors, measured: true, ..bootstrap_record() }
    }

    fn meas(pairs: &[(&str, Ratio, Ratio)]) -> Measured {
        pairs.iter().map(|(k, l, b)| (k.to_string(), Cov { line: *l, branch: *b })).collect()
    }

    #[test]
    fn floor_is_measured_minus_two_and_never_negative() {
        assert_eq!(floor_for(87.4), 85);
        assert_eq!(floor_for(87.0), 85);
        assert_eq!(floor_for(100.0), 98);
        assert_eq!(floor_for(1.5), 0);
        assert_eq!(floor_for(0.0), 0);
    }

    #[test]
    fn a_crate_with_nothing_instrumented_counts_as_full() {
        assert_eq!(percent((0, 0)), 100.0);
    }

    #[test]
    fn the_committed_record_is_valid_and_its_milestones_ascend() {
        let text = std::fs::read_to_string(crate::root().join("coverage/floors.json")).expect("coverage/floors.json exists");
        let r = parse_record(&text).expect("floors.json parses");
        assert_eq!(r.target, 85);
        milestones_ascend(&r).unwrap();
        assert_eq!(render_record(&r), text, "floors.json is not in the canonical form `cargo xtask coverage` writes");
    }

    #[test]
    fn milestones_that_do_not_ascend_are_rejected() {
        let mut r = bootstrap_record();
        assert!(milestones_ascend(&r).is_ok());
        r.milestones.swap(0, 1);
        assert!(milestones_ascend(&r).unwrap_err().contains("ascend"));
        let mut flat = bootstrap_record();
        flat.milestones[1].target = flat.milestones[0].target;
        assert!(milestones_ascend(&flat).is_err());
        let mut short = bootstrap_record();
        short.milestones.pop();
        assert!(milestones_ascend(&short).unwrap_err().contains("target"));
        let mut bad_date = bootstrap_record();
        bad_date.milestones[0].date = "Dec 2026".into();
        assert!(milestones_ascend(&bad_date).is_err());
        let mut none = bootstrap_record();
        none.milestones.clear();
        assert!(milestones_ascend(&none).is_err());
    }

    #[test]
    fn compare_flags_low_missing_and_unrecorded_crates() {
        let m = meas(&[("a", (9, 10), (9, 10)), ("b", (5, 10), (10, 10)), ("c", (4, 4), (4, 4))]);
        assert!(compare(&rec(&[("a", 90, 90), ("b", 50, 100), ("c", 98, 98)]), &m, "region").is_empty());
        let bad = compare(&rec(&[("a", 91, 90), ("b", 50, 100), ("gone", 10, 10)]), &m, "region");
        assert_eq!(bad.len(), 3, "{bad:?}");
        assert!(bad.iter().any(|b| b.starts_with("a:") && b.contains("line") && b.contains("below")));
        assert!(bad.iter().any(|b| b.starts_with("gone:") && b.contains("missing")));
        assert!(bad.iter().any(|b| b.starts_with("c:") && b.contains("no floor")));
        let wrong = compare(&rec(&[("a", 0, 0), ("b", 0, 0), ("c", 0, 0)]), &m, "branch");
        assert!(wrong.iter().any(|b| b.contains("region") && b.contains("branch")), "{wrong:?}");
    }

    #[test]
    fn update_only_raises() {
        let m = meas(&[("a", (7, 10), (95, 100)), ("b", (4, 4), (4, 4))]);
        let r = raised(&rec(&[("a", 90, 10), ("b", 10, 10)]), &m);
        assert_eq!(r.floors["a"], Floor { line: 90, branch: 93 }, "70% measured must not lower a 90 floor");
        assert_eq!(r.floors["b"], Floor { line: 98, branch: 98 });
        assert!(r.measured);
    }

    /// The guard behind "floors only rise": whatever a run measures, `raised` never writes a lower floor.
    #[test]
    fn raised_never_writes_a_lower_floor_for_any_measurement() {
        let start = rec(&[("a", 40, 30)]);
        for covered in 0..=20u64 {
            let r = raised(&start, &meas(&[("a", (covered, 20), (covered, 20))]));
            assert!(dropped(&start, &r).is_empty(), "covered {covered}: {:?}", dropped(&start, &r));
        }
    }

    #[test]
    fn drops_against_base_are_found() {
        let base = rec(&[("a", 50, 40), ("b", 40, 40), ("c", 0, 0)]);
        assert!(dropped(&base, &rec(&[("a", 50, 40), ("b", 60, 40), ("c", 0, 0), ("d", 0, 0)])).is_empty());
        let bad = dropped(&base, &rec(&[("a", 50, 39), ("c", 0, 0)]));
        assert_eq!(bad.len(), 2, "{bad:?}");
        assert!(bad[0].contains("fell from 50/40 to 50/39"));
        assert!(bad[1].contains("removed"));
        let unmeasured = Record { measured: false, ..base.clone() };
        assert!(dropped(&base, &unmeasured).iter().any(|b| b.contains("not measured")));
        let lowered_target = Record { target: 80, ..base.clone() };
        assert!(dropped(&base, &lowered_target).iter().any(|b| b.contains("target")));
    }

    #[test]
    fn the_record_is_behind_when_an_update_would_raise_a_floor() {
        let m = meas(&[("a", (90, 100), (90, 100))]);
        assert!(behind(&rec(&[("a", 88, 88)]), &m).is_empty());
        let b = behind(&rec(&[("a", 87, 88)]), &m);
        assert_eq!(b.len(), 1, "{b:?}");
        assert!(b[0].contains("87/88") && b[0].contains("88/88"));
    }

    #[test]
    fn bootstrap_proposes_floor_minus_two() {
        let p = proposed(&bootstrap_record(), &meas(&[("a", (87, 100), (50, 100))]));
        assert!(p.measured);
        assert_eq!(p.floors["a"], Floor { line: 85, branch: 48 });
    }

    #[test]
    fn an_unmeasured_record_does_not_demand_floors_but_a_measured_one_does() {
        let crates = vec!["a".to_string(), "b".to_string()];
        assert!(missing_crates(&bootstrap_record(), &crates).is_empty());
        assert_eq!(missing_crates(&rec(&[("a", 0, 0)]), &crates), ["b: no floor in coverage/floors.json"]);
    }

    #[test]
    fn record_round_trips_and_rejects_bad_values() {
        let r = rec(&[("a", 12, 3), ("b", 0, 0)]);
        assert_eq!(parse_record(&render_record(&r)).unwrap(), r);
        let with = |floor: &str| format!(r#"{{"target":85,"branch_metric":"region","milestones":[],"floors":{{"a":{floor}}}}}"#);
        assert!(parse_record(&with(r#"{"line":1,"branch":2}"#)).is_ok());
        assert!(parse_record(&with(r#"{"line":101,"branch":2}"#)).is_err());
        assert!(parse_record(&with(r#"{"line":-1,"branch":2}"#)).is_err());
        assert!(parse_record(&with(r#"{"line":1}"#)).is_err());
        assert!(parse_record("{}").is_err());
        assert!(parse_record("nope").is_err());
        assert!(!parse_record(&with("{\"line\":1,\"branch\":1}")).unwrap().measured);
    }
}
