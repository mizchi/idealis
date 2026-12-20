//! `behavior b(params) includes a(args) { … }` (issue #247): the included
//! behavior's guard and update are conjoined with b's own, in one model and
//! through an instance of an imported component. Each model is compared with
//! the same behavior written out by hand: a trace that replays and a trace
//! that the included guard blocks (the TLA+ trace-validation deadlock).
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/includes")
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

/// `(question, checker, verdict, coverage, depth)` and the unsupported
/// checkers with their reasons.
type Verdicts = (
    Vec<(String, String, String, String, Option<u64>)>,
    Vec<String>,
);

fn verdicts(path: &Path) -> Verdicts {
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert!(matches!(code, Some(0 | 1)), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"));
    let mut answers = Vec::new();
    let mut unsupported = Vec::new();
    for entry in report.as_array().unwrap() {
        for answer in entry["answers"].as_array().unwrap() {
            answers.push((
                answer["question"].as_str().unwrap().to_owned(),
                answer["checker"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
                answer["coverage"]["kind"].as_str().unwrap_or("").to_owned(),
                answer["depth"].as_u64(),
            ));
        }
        for skipped in entry["unsupported"].as_array().into_iter().flatten() {
            unsupported.push(format!(
                "{}: {}: {}",
                entry["question"].as_str().unwrap(),
                skipped["checker"].as_str().unwrap(),
                skipped["reason"].as_str().unwrap()
            ));
        }
    }
    answers.sort();
    unsupported.sort();
    (answers, unsupported)
}

fn deadlock(path: &Path) -> Value {
    let (code, stdout, stderr) =
        run(&["deadlock", path.to_str().unwrap(), "--unless", "TraceDone"]);
    assert!(matches!(code, Some(0 | 1)), "{stderr}\n{stdout}");
    serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"))
}

/// Copies of the fixtures with one text replaced, in a fresh directory that
/// also holds the imported component.
fn variant(name: &str, files: &[&str], from: &str, to: &str) -> Vec<PathBuf> {
    let directory =
        std::env::temp_dir().join(format!("idealis-includes-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(
        fixtures().join("composition/cap.ideal"),
        directory.join("cap.ideal"),
    )
    .unwrap();
    files
        .iter()
        .map(|file| {
            let text = std::fs::read_to_string(fixtures().join(file)).unwrap();
            assert!(text.contains(from), "{file}: {from}");
            let path = directory.join(Path::new(file).file_name().unwrap());
            std::fs::write(&path, text.replace(from, to)).unwrap();
            path
        })
        .collect()
}

const PAIRS: [(&str, &str); 2] = [
    ("trace.ideal", "trace-expanded.ideal"),
    (
        "composition/trace.ideal",
        "composition/trace-expanded.ideal",
    ),
];

fn verdict<'a>(verdicts: &'a Verdicts, question: &str, checker: &str) -> &'a str {
    verdicts
        .0
        .iter()
        .find(|(q, c, ..)| q == question && c == checker)
        .map(|(_, _, verdict, coverage, _)| {
            assert_eq!(coverage, "complete", "{question}/{checker}");
            verdict.as_str()
        })
        .unwrap_or_else(|| panic!("no {question}/{checker} in {verdicts:?}"))
}

#[test]
fn a_trace_that_replays_matches_the_hand_expanded_behavior() {
    for (included, expanded) in PAIRS {
        let included = fixtures().join(included);
        let expanded = fixtures().join(expanded);
        let found = verdicts(&included);
        assert_eq!(found, verdicts(&expanded), "{}", included.display());
        for checker in ["reference", "explicit", "rprob"] {
            assert_eq!(verdict(&found, "TraceDone", checker), "reachable");
        }
        let stuck = deadlock(&included);
        assert_eq!(stuck["verdict"], "unreachable", "{stuck}");
        assert_eq!(stuck["complete"], true);
        assert_eq!(stuck, deadlock(&expanded));
    }
}

#[test]
fn a_trace_that_the_included_guard_blocks_matches_the_hand_expanded_behavior() {
    // The trace reads A twice; read's own guard refuses the second read.
    for (index, (included, expanded)) in PAIRS.into_iter().enumerate() {
        let paths = variant(
            &format!("blocked-{index}"),
            &[included, expanded],
            "ti = 1 implies h = B",
            "ti = 1 implies h = A",
        );
        let found = verdicts(&paths[0]);
        assert_eq!(found, verdicts(&paths[1]), "{included}");
        for checker in ["reference", "explicit", "rprob"] {
            assert_eq!(verdict(&found, "TraceDone", checker), "unreachable");
        }
        let stuck = deadlock(&paths[0]);
        assert_eq!(stuck["verdict"], "reachable", "{stuck}");
        assert_eq!(stuck["complete"], true);
        let commands = stuck["trace"]["commands"].as_array().unwrap();
        assert_eq!(commands.len(), 1, "{stuck}");
        assert_eq!(commands[0]["kind"], "traceRead");
        assert_eq!(stuck, deadlock(&paths[1]));
    }
}

#[test]
fn the_ir_of_an_include_is_the_hand_expanded_behavior() {
    let ir = |path: PathBuf| {
        let (code, stdout, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
        assert_eq!(code, Some(0), "{stderr}");
        stdout
    };
    assert_eq!(
        ir(fixtures().join("trace.ideal")),
        ir(fixtures().join("trace-expanded.ideal"))
    );
}

#[test]
fn the_including_behavior_cannot_write_the_instance_state_itself() {
    // Only the included instance behavior may write fc's state.
    let paths = variant(
        "owner",
        &["composition/trace.ideal"],
        "update { ti = ti + 1 }",
        "update { ti = ti + 1  fc.count = fc.count + 1 }",
    );
    let (code, _, stderr) = run(&[paths[0].to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("fc.count assigned twice"),
        "an own update of a variable the include assigns: {stderr}"
    );
    let paths = variant(
        "owner-reads",
        &["composition/trace.ideal"],
        "includes fc.read(h) {",
        "{",
    );
    let text = std::fs::read_to_string(&paths[0]).unwrap();
    std::fs::write(
        &paths[0],
        text.replace(
            "update { ti = ti + 1 }",
            "update { ti = ti + 1  fc.count = 0 }",
        ),
    )
    .unwrap();
    let (code, _, stderr) = run(&[paths[0].to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("traceRead cannot write fc_count"),
        "{stderr}"
    );
}

#[test]
fn an_included_branch_is_covered_under_the_including_behavior() {
    let paths = variant(
        "branches",
        &["trace.ideal"],
        "      count = count + 1\n",
        "      if { h = A } then { count = count + 1 } else { count = count + 1 }\n",
    );
    let path = paths[0].to_str().unwrap();
    let (code, stdout, stderr) = run(&["branches", path, "traceRead"]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let branches = report["branches"].as_array().unwrap();
    assert_eq!(branches.len(), 1, "{report}");
    // The branch is located in read, the included behavior.
    assert!(
        branches[0]["source"].as_str().unwrap().ends_with(":15:7"),
        "{report}"
    );
    assert_eq!(branches[0]["then"]["verdict"], "reachable");
    assert_eq!(branches[0]["else"]["verdict"], "reachable");
    let (code, _, stderr) = run(&["branches", path, "read"]);
    assert_ne!(code, Some(0), "read is not a step: {stderr}");
}

// #275: `when { … } includes …` alternatives and expression arguments. Each
// model is compared with the same behaviors split by hand.
const ALTERNATIVES: [(&str, &str); 2] = [
    (
        "alternatives/trace.ideal",
        "alternatives/trace-expanded.ideal",
    ),
    (
        "alternatives/dispatch.ideal",
        "alternatives/dispatch-expanded.ideal",
    ),
];

/// The answers to every question but the transitions, which the split
/// models ask once per alternative.
fn state_verdicts(path: &Path) -> Verdicts {
    let (mut answers, mut unsupported) = verdicts(path);
    answers.retain(|(question, ..)| !question.starts_with("Advances"));
    unsupported.retain(|line| !line.starts_with("Advances"));
    (answers, unsupported)
}

/// `(verdict, depth)` of one question under one checker.
fn answer(verdicts: &Verdicts, question: &str, checker: &str) -> (String, Option<u64>) {
    verdict(verdicts, question, checker);
    let (_, _, verdict, _, depth) = verdicts
        .0
        .iter()
        .find(|(q, c, ..)| q == question && c == checker)
        .unwrap();
    (verdict.clone(), *depth)
}

#[test]
fn alternatives_match_the_hand_split_behaviors() {
    for (alternatives, split) in ALTERNATIVES {
        let found = state_verdicts(&fixtures().join(alternatives));
        assert_eq!(
            found,
            state_verdicts(&fixtures().join(split)),
            "{alternatives}"
        );
    }
    let trace = verdicts(&fixtures().join("alternatives/trace.ideal"));
    let dispatch = verdicts(&fixtures().join("alternatives/dispatch.ideal"));
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(
            answer(&trace, "TraceDone", checker),
            ("reachable".into(), Some(3))
        );
        assert_eq!(verdict(&trace, "DecidedWereRead", checker), "holds");
        assert_eq!(
            answer(&dispatch, "AtMostOne", checker),
            ("violated".into(), Some(2))
        );
    }
    for checker in ["explicit", "rprob"] {
        assert_eq!(verdict(&dispatch, "Owned", checker), "holds");
    }
}

#[test]
fn fairness_of_the_behavior_is_fairness_of_its_alternatives() {
    // Without fairness, write may never run and Owned fails in both.
    let paths = [
        variant(
            "unfair",
            &["alternatives/dispatch.ideal"],
            "fairness weak write\n",
            "",
        ),
        variant(
            "unfair-split",
            &["alternatives/dispatch-expanded.ideal"],
            "fairness weak (write_writeBlind | write_writeCas | write_writeAdd)\n",
            "",
        ),
    ];
    let found = verdicts(&paths[0][0]);
    assert_eq!(found, verdicts(&paths[1][0]));
    for checker in ["explicit", "rprob"] {
        assert_eq!(verdict(&found, "Owned", checker), "violated");
    }
}

#[test]
fn a_transition_on_the_behavior_judges_every_alternative() {
    let holds = verdicts(&fixtures().join("alternatives/trace.ideal"));
    let split = verdicts(&fixtures().join("alternatives/trace-expanded.ideal"));
    // Only decide changes decided, so the transition fails in that
    // alternative, as the split model's AdvancesDecide does.
    let paths = variant(
        "transition",
        &[
            "alternatives/trace.ideal",
            "alternatives/trace-expanded.ideal",
        ],
        "after(ti) = before(ti) + 1",
        "after(decided) = before(decided)",
    );
    let violated = verdicts(&paths[0]);
    let violated_split = verdicts(&paths[1]);
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(verdict(&holds, "Advances", checker), "holds");
        assert_eq!(verdict(&split, "AdvancesRead", checker), "holds");
        assert_eq!(verdict(&split, "AdvancesDecide", checker), "holds");
        assert_eq!(
            answer(&violated, "Advances", checker),
            ("violated".into(), Some(2))
        );
        assert_eq!(
            answer(&violated, "Advances", checker),
            answer(&violated_split, "AdvancesDecide", checker)
        );
        assert_eq!(verdict(&violated_split, "AdvancesRead", checker), "holds");
    }
}

#[test]
fn a_witness_names_the_behavior_with_its_alternative() {
    let (included, expanded) = ALTERNATIVES[0];
    let stuck = deadlock(&fixtures().join(included));
    assert_eq!(stuck["verdict"], "unreachable", "{stuck}");
    assert_eq!(stuck, deadlock(&fixtures().join(expanded)));
    // The trace decides B before reading it; decide's guard blocks it.
    let paths = variant(
        "alternatives-blocked",
        &[included, expanded],
        "Event { kind: Read, handler: B }",
        "Event { kind: Decide, handler: B }",
    );
    let found = state_verdicts(&paths[0]);
    assert_eq!(found, state_verdicts(&paths[1]));
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(verdict(&found, "TraceDone", checker), "unreachable");
    }
    let stuck = deadlock(&paths[0]);
    assert_eq!(stuck["verdict"], "reachable", "{stuck}");
    let kinds: Vec<&str> = stuck["trace"]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|command| command["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["traceStep_read", "traceStep_decide"], "{stuck}");
    assert_eq!(stuck, deadlock(&paths[1]));
}

#[test]
fn the_ir_keeps_the_alternatives_of_a_transition_and_round_trips() {
    let source = fixtures().join("alternatives/trace.ideal");
    let (code, stdout, stderr) = run(&["generate", source.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let ir: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(
        ir["transitions"][0]["actions"],
        serde_json::json!(["traceStep_read", "traceStep_decide"])
    );
    assert!(ir["transitions"][0].get("action").is_none(), "{ir}");
    let directory =
        std::env::temp_dir().join(format!("idealis-includes-{}-ir", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("trace.json");
    std::fs::write(&path, &stdout).unwrap();
    assert_eq!(verdicts(&path), verdicts(&source));
}

/// Loads `trace.ideal`'s IR after `change`, returning the exit code and stderr.
fn load_changed_ir(name: &str, change: impl FnOnce(&mut Value)) -> (Option<i32>, String) {
    let source = fixtures().join("alternatives/trace.ideal");
    let (code, stdout, stderr) = run(&["generate", source.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let mut ir: Value = serde_json::from_str(&stdout).unwrap();
    change(&mut ir);
    let directory =
        std::env::temp_dir().join(format!("idealis-includes-{}-ir-{name}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("trace.json");
    std::fs::write(&path, ir.to_string()).unwrap();
    let (code, _, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    (code, stderr)
}

/// A parameter's written name is presentation (#227): alternatives that
/// differ only in it still take the same parameters.
#[test]
fn the_ir_compares_transition_parameters_without_written_names() {
    let (code, stderr) = load_changed_ir("written", |ir| {
        for action in ir["actions"].as_array_mut().unwrap() {
            if action["name"] == "traceStep_read" {
                action["params"] = serde_json::json!([{ "name": "w", "sort": "Handler" }]);
            } else if action["name"] == "traceStep_decide" {
                action["params"] =
                    serde_json::json!([{ "name": "w", "sort": "Handler", "written": "w" }]);
            }
        }
    });
    // The fixture's questions all have definitive verdicts: an unknown
    // (3) or a run cut short does not show the parameters are compatible.
    assert_eq!(code, Some(0), "{stderr}");
    assert!(!stderr.contains("take different parameters"), "{stderr}");
}

#[test]
fn the_ir_refuses_transition_actions_with_different_parameters() {
    let (code, stderr) = load_changed_ir("params", |ir| {
        let decide = ir["actions"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|action| action["name"] == "traceStep_decide")
            .unwrap();
        decide["params"] = serde_json::json!([{ "name": "w", "sort": "Handler" }]);
    });
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains(
            "transition Advances: traceStep_read and traceStep_decide take different parameters"
        ),
        "{stderr}"
    );
    // A domain narrows the steps, not the parameters the formula reads
    // (#321).
    let (code, stderr) = load_changed_ir("domain", |ir| {
        for action in ir["actions"].as_array_mut().unwrap() {
            if action["name"] == "traceStep_read" {
                action["params"] = serde_json::json!([{ "name": "w", "sort": "Handler" }]);
            }
            if action["name"] == "traceStep_decide" {
                action["params"] = serde_json::json!([{
                    "name": "w",
                    "sort": "Handler",
                    "domain": { "op": "name", "name": "Handler" }
                }]);
            }
        }
    });
    assert!(matches!(code, Some(0 | 1)), "{stderr}");
    let (code, stderr) = load_changed_ir("twice", |ir| {
        ir["transitions"][0]["actions"] = serde_json::json!(["traceStep_read", "traceStep_read"]);
    });
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("transition Advances names traceStep_read twice"),
        "{stderr}"
    );
}

#[test]
fn a_command_given_a_behavior_with_alternatives_names_them() {
    let path = fixtures().join("alternatives/trace.ideal");
    let path = path.to_str().unwrap();
    for args in [
        vec!["witness-step", path, "traceStep", "ti = 1"],
        vec!["branches", path, "traceStep"],
        vec!["dead-code", path, "--instances", "traceStep"],
    ] {
        let (code, _, stderr) = run(&args);
        assert_eq!(code, Some(2), "{args:?}: {stderr}");
        assert!(
            stderr
                .contains("traceStep has alternatives traceStep_read, traceStep_decide; name one"),
            "{args:?}: {stderr}"
        );
    }
    let (code, stdout, stderr) = run(&["witness-step", path, "traceStep_read", "after(ti) = 1"]);
    assert_eq!(code, Some(0), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "reachable", "{report}");
}

#[test]
fn alternatives_inside_an_instance_match_the_hand_split_model() {
    let composed = fixtures().join("alternatives/composition/trace.ideal");
    let split = fixtures().join("alternatives/composition/trace-expanded.ideal");
    let without_transitions = |path: &Path| {
        let (mut answers, mut unsupported) = verdicts(path);
        answers.retain(|(question, ..)| !question.contains("FlipChanges"));
        unsupported.retain(|line| !line.contains("FlipChanges"));
        (answers, unsupported)
    };
    let found = without_transitions(&composed);
    assert_eq!(found, without_transitions(&split));
    let all = verdicts(&composed);
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(
            answer(&found, "TraceDone", checker),
            ("reachable".into(), Some(3))
        );
        assert_eq!(verdict(&all, "fc_FlipChanges", checker), "holds");
    }
    // `strong fc.flip` is strong fairness of flip's two alternatives;
    // without it the instance may never flip.
    for checker in ["explicit", "rprob"] {
        assert_eq!(verdict(&found, "Flipped", checker), "holds");
    }
    let unfair = [
        variant(
            "strong",
            &["alternatives/composition/trace.ideal"],
            "with { strong fc.flip } ",
            "",
        ),
        variant(
            "strong-split",
            &["alternatives/composition/trace-expanded.ideal"],
            "with { strong (fc_flip_fc_flipX | fc_flip_fc_flipY) } ",
            "",
        ),
    ];
    // The instance's component sits next to the copied root.
    for paths in &unfair {
        let directory = paths[0].parent().unwrap();
        std::fs::copy(
            fixtures().join("alternatives/composition/cap.ideal"),
            directory.join("cap.ideal"),
        )
        .unwrap();
    }
    let found = without_transitions(&unfair[0][0]);
    assert_eq!(found, without_transitions(&unfair[1][0]));
    for checker in ["explicit", "rprob"] {
        assert_eq!(verdict(&found, "Flipped", checker), "violated");
    }
}

#[test]
fn an_exported_behavior_with_alternatives_publishes_each_alternative() {
    let manifest = variant(
        "exported-alternatives",
        &["alternatives/dispatch.ideal"],
        "  behavior write(w: Writer) {",
        "  export behavior write(w: Writer) {",
    )
    .remove(0);
    let (code, stdout, stderr) = run(&[
        "generate",
        manifest.to_str().unwrap(),
        "typescript-types",
        "--public",
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    for kind in ["write_writeBlind", "write_writeCas", "write_writeAdd"] {
        assert!(stdout.contains(&format!("kind: \"{kind}\"")), "{stdout}");
    }
    assert!(!stdout.contains("kind: \"write\""), "{stdout}");
    assert!(!stdout.contains("kind: \"writeBlind\""), "{stdout}");
}

#[test]
fn errors_name_instance_behaviors_as_written() {
    let paths = variant(
        "instance-names",
        &["composition/trace.ideal"],
        "includes fc.read(h) {",
        "includes fc.read(ti) {",
    );
    let (code, _, stderr) = run(&[paths[0].to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("traceRead: argument 1 of fc.read is Set[Nat], but h is Set[Handler]"),
        "{stderr}"
    );
}

#[test]
fn alternatives_include_behaviors_of_an_instance_without_steps() {
    // #270 with #275: `steps none` leaves fc's behaviors to traceStep, which
    // includes them with expression arguments in two alternatives.
    let pair = [
        "alternatives/composition/steps.ideal",
        "alternatives/composition/steps-expanded.ideal",
    ];
    let found = verdicts(&fixtures().join(pair[0]));
    assert_eq!(found, verdicts(&fixtures().join(pair[1])));
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(
            answer(&found, "TraceDone", checker),
            ("reachable".into(), Some(3))
        );
        assert_eq!(verdict(&found, "fc_DecidedRead", checker), "holds");
    }
    let stuck = deadlock(&fixtures().join(pair[0]));
    assert_eq!(stuck["verdict"], "unreachable", "{stuck}");
    assert_eq!(stuck, deadlock(&fixtures().join(pair[1])));
    // Deciding B before reading it stops the trace after two steps.
    let paths = variant(
        "steps-blocked",
        &pair,
        "Event { kind: Read, handler: B }",
        "Event { kind: Decide, handler: B }",
    );
    std::fs::copy(
        fixtures().join("alternatives/composition/log.ideal"),
        paths[0].parent().unwrap().join("log.ideal"),
    )
    .unwrap();
    let found = verdicts(&paths[0]);
    assert_eq!(found, verdicts(&paths[1]));
    let stuck = deadlock(&paths[0]);
    assert_eq!(stuck["verdict"], "reachable", "{stuck}");
    let kinds: Vec<&str> = stuck["trace"]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|command| command["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        ["traceStep_fc_read", "traceStep_fc_decide"],
        "{stuck}"
    );
    assert_eq!(stuck, deadlock(&paths[1]));
}
