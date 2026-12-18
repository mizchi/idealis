//! `const NAME: shape` (#319): every config pins a const, as TLC rejects a
//! cfg that leaves a CONSTANT unassigned. A config that leaves one out is an
//! error at load time, whichever config `--config` selects; a config that
//! pins it answers as the same model with a pinned `rel`.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> String {
    root()
        .join("fixtures/constants")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn write(name: &str, source: &str) -> String {
    let directory = std::env::temp_dir().join(format!("idealis-constants-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join(name);
    std::fs::write(&path, source).unwrap();
    path.to_string_lossy().into_owned()
}

/// A fixture with each `const` declaration written as a plain `rel`.
fn as_rels(name: &str) -> String {
    let text = std::fs::read_to_string(fixture(name)).unwrap();
    let rels: String = text
        .lines()
        .map(|line| {
            let indent = &line[..line.len() - line.trim_start().len()];
            match line.trim_start().strip_prefix("const ") {
                Some(rest) => format!("{indent}rel {rest}\n"),
                None => format!("{line}\n"),
            }
        })
        .collect();
    assert_ne!(rels, text);
    write(&format!("rel-{name}"), &rels)
}

/// Every answer of a report without the timings.
fn answers(stdout: &str) -> Vec<Value> {
    let report: Value = serde_json::from_str(stdout).unwrap_or_else(|_| panic!("{stdout}"));
    let mut answers = Vec::new();
    for entry in report.as_array().unwrap() {
        let mut entry = entry.clone();
        for answer in entry["answers"].as_array_mut().unwrap() {
            if let Some(answer) = answer.as_object_mut() {
                answer.remove("elapsedMs");
                answer.remove("stats");
            }
        }
        answers.push(entry);
    }
    answers
}

/// SAT answers every question with the verdict of the explicit checker, at
/// complete or bounded coverage: a `"checker": "sat"` entry alone would
/// also pass for an error or an unknown.
fn assert_sat_answers(entries: &[Value]) {
    assert!(!entries.is_empty());
    for entry in entries {
        let answers = entry["answers"].as_array().unwrap();
        let of = |checker: &str| {
            answers
                .iter()
                .find(|answer| answer["checker"] == checker)
                .unwrap_or_else(|| panic!("no {checker} answer: {entry}"))
        };
        let (sat, explicit) = (of("sat"), of("explicit"));
        assert_eq!(sat["verdict"], explicit["verdict"], "{entry}");
        assert!(
            matches!(
                sat["coverage"]["kind"].as_str(),
                Some("complete" | "bounded")
            ),
            "{entry}"
        );
    }
}
#[test]
fn a_config_that_forgets_a_const_is_rejected_at_the_config() {
    let path = fixture("unpinned.ideal");
    let (code, stdout, stderr) = run(&[&path, "--checker", "all"]);
    assert_eq!(code, Some(2), "{stderr}\n{stdout}");
    assert!(
        stderr.contains("unpinned.ideal:16:3: Type: config forgot: const limit is not pinned"),
        "{stderr}"
    );
    // The configs are checked when the model is loaded, as TLC rejects a
    // bad cfg: selecting the good one still reports the other.
    let (code, _, stderr) = run(&[&path, "--config", "intended"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("config forgot: const limit"), "{stderr}");
}

#[test]
fn a_pinned_const_answers_as_the_pinned_rel() {
    let consts = fixture("pinned.ideal");
    let rels = as_rels("pinned.ideal");
    for config in ["intended", "quick"] {
        let (code, with_consts, stderr) = run(&[&consts, "--checker", "all", "--config", config]);
        assert_eq!(code, Some(0), "{stderr}");
        let (code, with_rels, stderr) = run(&[&rels, "--checker", "all", "--config", config]);
        assert_eq!(code, Some(0), "{stderr}");
        let (consts, rels) = (answers(&with_consts), answers(&with_rels));
        assert_eq!(consts, rels, "{config}");
        assert!(
            consts
                .iter()
                .any(|entry| entry["question"] == "ReachesLimit"),
            "{with_consts}"
        );
    }
}

#[test]
fn a_const_without_configs_is_pinned_by_a_fact() {
    let source = |fact: &str| {
        format!(
            "model Plain {{
  const limit: one Nat
  var n: one Nat
  init {{ n = 0 }}
  behavior step() {{
    guard {{ n < limit }}
    update {{ n = n + 1 }}
  }}
  reachable ReachesLimit {{ n = limit, n > 1 }}
  {fact}scope Int = 0..2
}}\n"
        )
    };
    let path = write("plain-unpinned.ideal", &source(""));
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("plain-unpinned.ideal:2:3: Type: const limit is not pinned; a model without configs pins it with fact { limit = value }"),
        "{stderr}"
    );
    let path = write("plain-bounded.ideal", &source("fact { limit > 1 }\n"));
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    let path = write("plain-pinned.ideal", &source("fact { limit = 2 }\n"));
    let (code, stdout, stderr) = run(&[&path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}");
    let rel = write(
        "plain-rel.ideal",
        &source("fact { limit = 2 }\n").replace("const limit", "rel limit"),
    );
    let (_, rel_stdout, _) = run(&[&rel, "--checker", "all"]);
    assert_eq!(answers(&stdout), answers(&rel_stdout));
}

#[test]
fn a_component_const_is_pinned_through_its_instance() {
    let system = fixture("composition/system.ideal");
    let (code, stdout, stderr) = run(&[&system, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let report = answers(&stdout);
    let verdict = |question: &str| {
        report
            .iter()
            .find(|entry| entry["question"] == question)
            .map(|entry| entry["answers"][0]["verdict"].clone())
            .unwrap_or_else(|| panic!("{question}: {stdout}"))
    };
    assert_eq!(verdict("east_Full"), "reachable");
    assert_eq!(verdict("west_WithinCap"), "holds");
    // Each instance has its own const, named after the instance.
    let text = std::fs::read_to_string(&system).unwrap();
    let directory = root().join("fixtures/constants/composition");
    let forgot = directory.join(format!("forgot-{}.ideal", std::process::id()));
    std::fs::write(&forgot, text.replace(", west.cap = 2", "")).unwrap();
    let (code, _, stderr) = run(&[forgot.to_str().unwrap()]);
    std::fs::remove_file(&forgot).unwrap();
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("config small: const west.cap is not pinned"),
        "{stderr}"
    );
}

#[test]
fn the_ir_marks_a_const_and_keeps_its_pin() {
    let (code, ir, stderr) = run(&[
        "generate",
        &fixture("pinned.ideal"),
        "ir",
        "--config",
        "intended",
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    let document: Value = serde_json::from_str(&ir).unwrap();
    let limit = document["relations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|relation| relation["name"] == "limit")
        .unwrap();
    assert_eq!(limit["const"], true, "{limit}");
    let path = write("pinned.json", &ir);
    let (code, from_ir, stderr) = run(&[&path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}");
    let (_, from_source, _) = run(&[
        &fixture("pinned.ideal"),
        "--checker",
        "all",
        "--config",
        "intended",
    ]);
    let strip = |entries: Vec<Value>| {
        entries
            .into_iter()
            .map(|mut entry| {
                entry.as_object_mut().unwrap().remove("config");
                entry
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(strip(answers(&from_ir)), strip(answers(&from_source)));
    // IR without the pin is rejected; IR written before `const` reads the
    // relation as a plain rel.
    let mut unpinned = document.clone();
    unpinned["facts"] = Value::Array(Vec::new());
    let path = write("unpinned.json", &unpinned.to_string());
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("const limit is not pinned"), "{stderr}");
    let mut old = unpinned;
    for relation in old["relations"].as_array_mut().unwrap() {
        relation.as_object_mut().unwrap().remove("const");
    }
    let path = write("old.json", &old.to_string());
    let (code, _, stderr) = run(&[&path, "--question", "ReachesLimit"]);
    assert_eq!(code, Some(0), "{stderr}");
}

#[test]
fn witnesses_and_generated_cases_show_the_pinned_value() {
    let path = fixture("pinned.ideal");
    let (code, stdout, stderr) = run(&["witness", &path, "ReachesLimit", "--config", "intended"]);
    assert_eq!(code, Some(0), "{stderr}");
    let witness: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(witness["trace"]["config"]["limit"], 2, "{stdout}");
    let (code, stdout, stderr) = run(&["generate", &path, "pbt-cases", "--config", "quick"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.contains("\"limit\": 2"), "{stdout}");
    for target in ["typescript", "rust", "go", "moonbit"] {
        let (code, stdout, stderr) = run(&["generate", &path, target, "--config", "intended"]);
        assert_eq!(code, Some(0), "{target}: {stderr}");
        assert!(stdout.to_lowercase().contains("limit"), "{target}");
    }
}

#[test]
fn consts_of_every_shape_answer_as_pinned_rels() {
    let consts = fixture("shapes.ideal");
    let rels = as_rels("shapes.ideal");
    for config in ["wide", "narrow", "closed"] {
        let (code, with_consts, stderr) = run(&[&consts, "--checker", "all", "--config", config]);
        assert_eq!(code, Some(0), "{config}: {stderr}");
        let (_, with_rels, _) = run(&[&rels, "--checker", "all", "--config", config]);
        let consts = answers(&with_consts);
        assert_eq!(consts, answers(&with_rels), "{config}");
        assert_sat_answers(&consts);
    }
}

/// Answers of a model under every checker, for each of its configs.
fn all_answers(name: &str, source: &str) -> Vec<Value> {
    let path = write(name, source);
    let (code, stdout, stderr) = run(&[&path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{name}: {stderr}\n{stdout}");
    answers(&stdout)
}

const COUNTER: &str = "model Counter {
  const limit: one Nat
  const k: one Nat
  var n: one Nat
  init { n = 0 }
  behavior step() {
    guard { n < limit }
    update { n = n + 1 }
  }
  reachable ReachesLimit { n = limit, n > 0 }
  invariant WithinLimit { n <= limit }\n";

/// A pin that reads pinned consts answers as the pin of its value.
#[test]
fn a_pin_reading_pinned_consts_answers_as_its_value() {
    for (read, literal) in [
        ("fact { k = 1, limit = k }", "fact { k = 1, limit = 1 }"),
        ("fact { limit = k + 1, k = 1 }", "fact { limit = 2, k = 1 }"),
        (
            "config a { k = 2, limit = k, scope Int = 0..3 }\nconfig b { limit = k + 1, k = 1, scope Int = 0..3 }",
            "config a { k = 2, limit = 2, scope Int = 0..3 }\nconfig b { limit = 2, k = 1, scope Int = 0..3 }",
        ),
    ] {
        let scope = if read.starts_with("fact") {
            "\nscope Int = 0..3"
        } else {
            ""
        };
        let with_reads = all_answers("reads.ideal", &format!("{COUNTER}{read}{scope}\n}}\n"));
        let with_values = all_answers("values.ideal", &format!("{COUNTER}{literal}{scope}\n}}\n"));
        assert_eq!(with_reads, with_values, "{read}");
    }
}

/// Per-member pins in a fact answer as the whole value.
#[test]
fn per_member_fact_pins_answer_as_the_whole_value() {
    let source = |pins: &str| {
        format!(
            "model Owned {{
  enum Lock = L1 | L2
  enum Actor = A1 | A2
  const owner: Lock -> one Actor
  var held: set Lock
  init {{ no held }}
  behavior take(l: Lock) {{ guard {{ l.owner = A1, l not in held }} update {{ held = held + l }} }}
  reachable Both expect unreachable {{ held = Lock }}
  reachable First {{ held = L1 }}
  invariant OnlyOwned {{ held.owner in A1 }}
  {pins}
}}\n"
        )
    };
    let members = all_answers(
        "members.ideal",
        &source("fact { L1.owner = A1, L2.owner = A2 }"),
    );
    let whole = all_answers(
        "whole.ideal",
        &source("fact { owner = L1 -> A1 + L2 -> A2 }"),
    );
    assert_eq!(members, whole);
    assert_sat_answers(&members);
}
