//! `idealis mutate`: enumerate mutants of a finite model and report how many of them a driver's
//! check kills. Killing an artificial mutant measures how much a check can distinguish; it is not
//! a bug found in the implementation behind the driver.

use serde_json::Value as Json;
use std::process::Command;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests");

fn spec(name: &str) -> String {
    format!("{DIR}/specs/stdio-driver/{name}.json")
}

fn driver(name: &str) -> String {
    format!("{DIR}/drivers/{name}.pl")
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn idealis(args: &[&str], env: &[(&str, &str)]) -> Run {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_idealis"));
    cmd.arg("mutate").args(args);
    cmd.env_remove("IDEALIS_EXAMPLE_BUG")
        .env_remove("IDEALIS_DRIVER_FAIL")
        .env_remove("IDEALIS_DRIVER_OBSERVE");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    Run {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into(),
        stderr: String::from_utf8_lossy(&out.stderr).into(),
    }
}

fn list(model: &str, extra: &[&str]) -> Json {
    let path = spec(model);
    let mut args = vec!["list", path.as_str()];
    args.extend_from_slice(extra);
    let r = idealis(&args, &[]);
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    json(&r)
}

/// `idealis mutate run <model> [args] -- perl <driver>`.
fn run(model: &str, drv: &str, args: &[&str], env: &[(&str, &str)]) -> Run {
    let path = spec(model);
    let drv = driver(drv);
    let mut all = vec!["run", path.as_str()];
    all.extend_from_slice(args);
    all.extend_from_slice(&["--", "perl", drv.as_str()]);
    idealis(&all, env)
}

fn json(r: &Run) -> Json {
    serde_json::from_str(&r.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}\n{}", r.stdout, r.stderr))
}

fn mutants(report: &Json) -> &Vec<Json> {
    report["mutants"].as_array().expect("mutants")
}

fn find<'a>(report: &'a Json, id: &str) -> &'a Json {
    mutants(report)
        .iter()
        .find(|m| m["id"] == id)
        .unwrap_or_else(|| panic!("no mutant {id}"))
}

fn count(report: &Json, key: &str, value: &str) -> usize {
    mutants(report).iter().filter(|m| m[key] == value).count()
}

#[test]
fn list_enumerates_every_operator_with_stable_ids() {
    let a = list("counter", &[]);
    let b = list("counter", &[]);
    assert_eq!(a, b, "the listing is deterministic");
    assert_eq!(a["format"], "idealis.mutants");
    assert_eq!(a["model"], "bounded-counter");
    for op in ["initial", "drop", "redirect", "observation", "swap"] {
        assert!(count(&a, "operator", op) > 0, "no {op} mutant");
    }
    // One drop per transition.
    assert_eq!(count(&a, "operator", "drop"), 10);
    let drop = find(&a, "drop:s0.t0");
    assert!(
        drop["description"].as_str().unwrap().contains("inc"),
        "{drop}"
    );
    let ids: std::collections::BTreeSet<_> =
        mutants(&a).iter().map(|m| m["id"].to_string()).collect();
    assert_eq!(ids.len(), mutants(&a).len(), "ids are unique");
}

#[test]
fn list_classifies_mutants_against_the_check_semantics() {
    let a = list("counter", &["--witnesses"]);
    // A changed observation on a reachable transition: some trace of the original model is a
    // mismatch for the mutant, and the listing shows it.
    let m = find(&a, "observation:s0.t0#0");
    assert_eq!(m["class"], "distinguishable");
    let w = &m["witness"];
    assert_eq!(w["steps"][0]["action"]["value"], "inc");
    assert_eq!(m["witnessSteps"], 1);
    // Without --witnesses only the length is listed.
    let plain = list("counter", &[]);
    assert_eq!(find(&plain, "observation:s0.t0#0")["witness"], Json::Null);
    assert_eq!(find(&plain, "observation:s0.t0#0")["witnessSteps"], 1);
    // Dropping the only transition of an action from a state only makes the model refuse the
    // action, and the host never sends an action the model refuses: no driver that conforms to
    // the original model can kill it.
    assert_eq!(find(&a, "drop:s0.t0")["class"], "undetectable");
    // The coin model has an orphan state no initial state reaches: changing it is equivalent.
    let coin = list("coin", &[]);
    assert_eq!(find(&coin, "drop:s3.t0")["class"], "equivalent");
    // Dropping one branch of a nondeterministic flip is distinguishable (a SUT that lands tails).
    assert_eq!(find(&coin, "drop:s0.t1")["class"], "distinguishable");
}

#[test]
fn list_can_select_operators_and_bound_candidates() {
    let a = list(
        "counter",
        &["--operators", "redirect,initial", "--max-candidates", "1"],
    );
    let ops: std::collections::BTreeSet<_> = mutants(&a)
        .iter()
        .map(|m| m["operator"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ops.into_iter().collect::<Vec<_>>(), ["initial", "redirect"]);
    assert_eq!(count(&a, "operator", "redirect"), 10, "one target per edge");
    assert_eq!(count(&a, "operator", "initial"), 1);
}

#[test]
fn an_exhausted_classification_budget_is_unknown_not_equivalent() {
    let a = list("counter", &["--max-pairs", "1"]);
    assert!(count(&a, "class", "unknown") > 0);
    assert_eq!(count(&a, "class", "equivalent"), 0);
}

#[test]
fn show_prints_a_mutant_model_that_drive_accepts() {
    let path = spec("counter");
    let r = idealis(&["show", &path, "observation:s0.t0#0"], &[]);
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    let mutant = json(&r);
    assert_eq!(mutant["format"], "modelt.finite-model");
    assert_ne!(
        mutant["states"][0]["transitions"][0]["observation"]["value"],
        "1"
    );
    let dir = std::env::temp_dir().join(format!("idealis-mutate-show-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("mutant.json");
    std::fs::write(&file, &r.stdout).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_idealis"))
        .args(["drive", "--model"])
        .arg(&file)
        .args(["--", "perl", &driver("counter")])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "the correct driver kills it");
    let missing = idealis(&["show", &path, "drop:s99.t0"], &[]);
    assert_eq!(missing.code, Some(2));
    assert!(missing.stderr.contains("no mutant"), "{}", missing.stderr);
}

#[test]
fn edge_cover_on_a_correct_driver_kills_every_changed_observation() {
    let r = run("counter", "counter", &[], &[]);
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    let rep = json(&r);
    assert_eq!(rep["format"], "idealis.mutation-report");
    assert_eq!(rep["status"], "complete");
    assert_eq!(rep["baseline"]["status"], "matched");
    assert_eq!(rep["check"]["mode"], "edge-cover");
    for m in mutants(&rep) {
        let op = m["operator"].as_str().unwrap();
        match m["class"].as_str().unwrap() {
            "distinguishable" if op != "redirect" => {
                assert_eq!(m["outcome"], "killed", "{m}")
            }
            "equivalent" | "undetectable" => assert_eq!(m["outcome"], "excluded", "{m}"),
            _ => {}
        }
    }
    // Edge-cover builds its paths on the mutant graph and stops at the redirected edge, so a
    // redirect is only caught when a later path happens to run through it.
    assert!(
        mutants(&rep)
            .iter()
            .any(|m| m["operator"] == "redirect" && m["outcome"] == "survived"),
        "{rep}"
    );
    let t = &rep["totals"];
    let sum: u64 = ["killed", "survived", "invalid", "notRun", "excluded"]
        .iter()
        .map(|k| t[k].as_u64().unwrap())
        .sum();
    assert_eq!(sum, t["mutants"].as_u64().unwrap());
    assert_eq!(t["notRun"], 0);
    let killed = t["killed"].as_f64().unwrap();
    let survived = t["survived"].as_f64().unwrap();
    assert_eq!(rep["score"], killed / (killed + survived));
    // A killed mutant carries the mismatch that killed it.
    let k = find(&rep, "observation:s0.t0#0");
    assert_eq!(k["outcome"], "killed");
    assert_eq!(k["mismatch"]["checkedSteps"], 1);
}

#[test]
fn property_kills_what_edge_cover_lets_survive() {
    let edge = json(&run(
        "counter",
        "counter",
        &["--operators", "redirect"],
        &[],
    ));
    let prop = run(
        "counter",
        "counter",
        &[
            "--operators",
            "redirect",
            "--property",
            "--seed",
            "1",
            "--cases",
            "64",
            "--max-length",
            "16",
        ],
        &[],
    );
    assert_eq!(prop.code, Some(0), "{}{}", prop.stdout, prop.stderr);
    let prop = json(&prop);
    assert_eq!(prop["check"]["mode"], "property");
    assert!(
        prop["totals"]["killed"].as_u64() > edge["totals"]["killed"].as_u64(),
        "edge {} property {}",
        edge["totals"],
        prop["totals"]
    );
}

/// Short property runs, where the granularity of each observation matters.
const SHORT_PROPERTY: [&str; 7] = [
    "--property",
    "--seed",
    "1",
    "--cases",
    "64",
    "--max-length",
    "4",
];

#[test]
fn an_acknowledging_driver_lets_more_mutants_survive() {
    // The same SUT, but inc and dec only acknowledge: the count shows on read alone.
    let full = run("counter", "counter", &SHORT_PROPERTY, &[]);
    assert_eq!(full.code, Some(0), "{}{}", full.stdout, full.stderr);
    let full = json(&full);
    let r = run(
        "counter-acked",
        "counter",
        &SHORT_PROPERTY,
        &[("IDEALIS_DRIVER_OBSERVE", "ack")],
    );
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    let acked = json(&r);
    assert_eq!(acked["status"], "complete");
    assert_eq!(acked["classes"], full["classes"]);
    assert!(
        acked["totals"]["survived"].as_u64() > full["totals"]["survived"].as_u64(),
        "acked {} full {}",
        acked["totals"],
        full["totals"]
    );
}

#[test]
fn a_driver_that_never_reaches_a_branch_leaves_it_alive() {
    // The coin SUT always lands heads. Mutants of the tails branch are distinguishable (a SUT
    // that lands tails would kill them), but this driver never shows tails.
    let r = run("coin", "coin", &[], &[]);
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    let rep = json(&r);
    for id in ["drop:s0.t1", "observation:s0.t1#0", "observation:s2.t0#0"] {
        let m = find(&rep, id);
        assert_eq!(m["class"], "distinguishable", "{m}");
        assert_eq!(m["outcome"], "survived", "{m}");
    }
    assert_eq!(find(&rep, "drop:s0.t0")["outcome"], "killed");
    // The orphan state is unreachable: its mutants are equivalent and excluded.
    assert_eq!(find(&rep, "drop:s3.t0")["outcome"], "excluded");
}

#[test]
fn min_score_fails_when_too_many_mutants_survive() {
    let r = run("counter", "counter", &["--min-score", "1"], &[]);
    assert_eq!(r.code, Some(1), "{}{}", r.stdout, r.stderr);
    assert_eq!(json(&r)["status"], "complete");
}

#[test]
fn a_mutant_budget_reports_bounded_and_not_run() {
    let args = ["--max-mutants", "3", "--mutant-seed", "5"];
    let a = run("counter", "counter", &args, &[]);
    let b = run("counter", "counter", &args, &[]);
    assert_eq!(a.code, Some(2), "{}{}", a.stdout, a.stderr);
    assert_eq!(
        a.stdout, b.stdout,
        "the sample is deterministic given the seed"
    );
    let rep = json(&a);
    assert_eq!(rep["status"], "bounded");
    let t = &rep["totals"];
    assert_eq!(
        t["killed"].as_u64().unwrap()
            + t["survived"].as_u64().unwrap()
            + t["invalid"].as_u64().unwrap(),
        3
    );
    assert!(t["notRun"].as_u64().unwrap() > 0);
    let other = json(&run(
        "counter",
        "counter",
        &["--max-mutants", "3", "--mutant-seed", "6"],
        &[],
    ));
    let ran = |r: &Json| -> Vec<Json> {
        mutants(r)
            .iter()
            .filter(|m| m["outcome"] != "not-run" && m["outcome"] != "excluded")
            .map(|m| m["id"].clone())
            .collect()
    };
    assert_ne!(ran(&rep), ran(&other), "another seed samples other mutants");
}

#[test]
fn a_failing_baseline_runs_no_mutant() {
    let r = run("counter", "counter", &[], &[("IDEALIS_EXAMPLE_BUG", "1")]);
    assert_eq!(r.code, Some(2), "{}{}", r.stdout, r.stderr);
    let rep = json(&r);
    assert_eq!(rep["status"], "baseline-failed");
    assert_eq!(rep["baseline"]["status"], "mismatch");
    assert_eq!(count(&rep, "outcome", "killed"), 0);
}

#[test]
fn nothing_to_score_is_empty() {
    let r = run("counter", "counter", &["--operators", "drop"], &[]);
    assert_eq!(r.code, Some(2), "{}{}", r.stdout, r.stderr);
    let rep = json(&r);
    assert_eq!(rep["status"], "empty");
    assert_eq!(rep["score"], Json::Null);
}

#[test]
fn a_driver_failure_on_a_mutant_is_invalid_not_killed() {
    // The SUT refuses dec at 0. The original model never sends it there; a mutant that starts
    // in state 1 does, and the driver failure is not counted as a kill.
    let r = run(
        "counter",
        "counter",
        &["--operators", "initial,observation"],
        &[("IDEALIS_DRIVER_FAIL", "below-zero")],
    );
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    let rep = json(&r);
    let m = find(&rep, "initial:i0->s1");
    assert_eq!(m["outcome"], "invalid", "{m}");
    assert!(
        m["error"].as_str().unwrap().contains("driver failed"),
        "{m}"
    );
    assert!(rep["totals"]["invalid"].as_u64().unwrap() > 0);
}

#[test]
fn unsupported_modes_and_bad_options_are_usage_errors() {
    let r = run("counter", "counter", &["--concurrent"], &[]);
    assert_eq!(r.code, Some(2));
    assert!(r.stderr.contains("--concurrent"), "{}", r.stderr);
    let r = run("counter", "counter", &["--operators", "nope"], &[]);
    assert_eq!(r.code, Some(2));
    assert!(r.stderr.contains("unknown operator"), "{}", r.stderr);
    // A forwarded option keeps its value even before the model path.
    let path = spec("counter");
    let drv = driver("counter");
    let r = idealis(
        &[
            "run",
            "--operators",
            "initial",
            "--timeout",
            "5000",
            &path,
            "--",
            "perl",
            &drv,
        ],
        &[],
    );
    assert_eq!(r.code, Some(0), "{}{}", r.stdout, r.stderr);
    let r = idealis(&["frobnicate"], &[]);
    assert_eq!(r.code, Some(2));
}
