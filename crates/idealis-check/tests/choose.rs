// `choose(x: S)` and `choose(x: S | P)` (#320): one element of a set, the
// least in entity order or the least integer. Every checker that answers picks
// the same element; one that cannot lower `choose` declines it with a
// reason. Choosing from an empty set is an evaluation error, never a verdict.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/choose")
        .join(name)
}

fn write(name: &str, source: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("choose-{name}-{}.ideal", std::process::id()));
    std::fs::write(&path, source).unwrap();
    path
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

/// `(question, checker, verdict or "unsupported: reason", detail)`, sorted.
fn verdicts(stdout: &str) -> Vec<Row> {
    let report: Value =
        serde_json::from_str(stdout).unwrap_or_else(|error| panic!("{error}: {stdout}"));
    let mut out = Vec::new();
    for entry in report.as_array().unwrap() {
        let question = entry["question"].as_str().unwrap().to_owned();
        for answer in entry["answers"].as_array().into_iter().flatten() {
            out.push((
                question.clone(),
                answer["checker"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
                answer["detail"].as_str().unwrap_or_default().to_owned(),
            ));
        }
        for answer in entry["unsupported"].as_array().into_iter().flatten() {
            out.push((
                question.clone(),
                answer["checker"].as_str().unwrap().to_owned(),
                format!("unsupported: {}", answer["reason"].as_str().unwrap()),
                String::new(),
            ));
        }
    }
    out.sort();
    out
}

/// One row per (checker, question): checker, question, verdict, detail.
type Row = (String, String, String, String);

fn check_all(path: &Path) -> (Option<i32>, Vec<Row>) {
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert!(
        stdout.trim_start().starts_with('['),
        "{}: {stderr}\n{stdout}",
        path.display()
    );
    (code, verdicts(&stdout))
}

fn verdict(all: &[(String, String, String, String)], question: &str, checker: &str) -> String {
    all.iter()
        .find(|(q, c, _, _)| q == question && c == checker)
        .map(|(_, _, v, _)| v.clone())
        .unwrap_or_else(|| panic!("no {checker} answer for {question}: {all:?}"))
}

/// Each listed checker gives the expected verdicts.
fn expect(path: &Path, checkers: &[&str], expected: &[(&str, &str)]) {
    let (code, all) = check_all(path);
    assert_eq!(code, Some(0), "{}: {all:?}", path.display());
    for checker in checkers {
        for (question, verdict_expected) in expected {
            assert_eq!(
                verdict(&all, question, checker),
                *verdict_expected,
                "{checker} {question}: {all:?}"
            );
        }
    }
    assert_agreement(&all);
}

/// Every answer to a question is the same verdict, or an unsupported reason
/// that names `choose` when the checker declines because of it.
fn assert_agreement(all: &[(String, String, String, String)]) {
    for (question, checker, got, _) in all {
        if got.starts_with("unsupported: ") {
            continue;
        }
        let reference = verdict(all, question, "reference");
        assert_eq!(*got, reference, "{checker} {question}: {all:?}");
    }
}

#[test]
fn a_tie_goes_to_the_bidder_first_in_sig_order() {
    expect(
        &fixture("tie-break.ideal"),
        &["reference", "explicit"],
        &[
            ("TieToP1", "reachable"),
            ("TieToP2", "unreachable"),
            ("LoneP2", "reachable"),
        ],
    );
}

#[test]
fn choose_over_integers_takes_the_least_number() {
    expect(
        &fixture("least-integer.ideal"),
        &["reference", "explicit"],
        &[
            ("TakesTheLeast", "holds"),
            ("LeastIsMin", "holds"),
            ("Negative", "holds"),
            ("LastThree", "reachable"),
        ],
    );
}

#[test]
fn choose_with_a_predicate_takes_the_least_atom_that_satisfies_it() {
    expect(
        &fixture("predicate.ideal"),
        &["reference", "explicit"],
        &[
            ("ElectsTheFirstBusy", "holds"),
            ("W3Leads", "reachable"),
            ("W3LeadsBesideW2", "unreachable"),
        ],
    );
}

#[test]
fn choose_in_a_guard_a_derive_and_a_property() {
    expect(
        &fixture("places.ideal"),
        &["reference", "explicit"],
        &[
            ("AssignsTheFirstIdle", "holds"),
            ("FirstIsIdle", "holds"),
            ("W1BeforeOthers", "holds"),
            ("W2Assigned", "reachable"),
        ],
    );
}

#[test]
fn every_checker_picks_the_same_element_from_a_set_a_guard_shows_nonempty() {
    expect(
        &fixture("guarded.ideal"),
        &["reference", "explicit", "rprob", "sat"],
        &[
            ("J1Runs", "reachable"),
            ("J2Runs", "reachable"),
            ("J2RunsBeforeJ1", "unreachable"),
            ("OneRuns", "holds"),
        ],
    );
}

#[test]
fn rprob_takes_the_same_least_number_from_a_set_a_guard_shows_nonempty() {
    expect(
        &fixture("guarded-integer.ideal"),
        &["reference", "explicit", "rprob"],
        &[
            ("TakesTheLeast", "holds"),
            ("LastThree", "reachable"),
            ("TookTwoFirst", "unreachable"),
        ],
    );
}

#[test]
fn a_checker_that_cannot_rule_out_an_empty_set_declines_with_a_reason() {
    let (_, all) = check_all(&fixture("tie-break.ideal"));
    for checker in ["rprob", "sat"] {
        let got = verdict(&all, "TieToP2", checker);
        assert!(
            got.starts_with("unsupported: ") && got.contains("choose"),
            "{checker}: {got}"
        );
    }
}

/// The answers to `question` from reference and explicit are errors that
/// name the empty `choose`.
fn assert_error(all: &[(String, String, String, String)], question: &str) {
    for checker in ["reference", "explicit"] {
        let (_, _, got, detail) = all
            .iter()
            .find(|(q, c, _, _)| q == question && c == checker)
            .unwrap_or_else(|| panic!("no {checker} answer for {question}: {all:?}"));
        assert_eq!(got, "error", "{checker} {question}: {all:?}");
        assert!(
            detail.contains("choose") || detail.contains("CHOOSE"),
            "{checker} {question}: {detail}"
        );
    }
    for (q, checker, got, _) in all {
        if q == question {
            assert!(
                !matches!(got.as_str(), "holds" | "unreachable"),
                "{checker} {question}: {got}"
            );
        }
    }
}

#[test]
fn choosing_from_an_empty_set_is_an_error_not_a_verdict() {
    let (code, all) = check_all(&fixture("empty-update.ideal"));
    assert_ne!(code, Some(0), "{all:?}");
    assert_error(&all, "NothingRuns");
    // A plain run fails as it does when a checker fails, rather than
    // passing the property.
    let (code, stdout, stderr) = run(&[fixture("empty-update.ideal").to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(stderr.contains("checker reference failed"), "{stderr}");
}

#[test]
fn only_the_property_that_chooses_from_an_empty_set_has_no_verdict() {
    let (_, all) = check_all(&fixture("empty-property.ideal"));
    assert_error(&all, "FirstIsJ1");
    for checker in ["reference", "explicit"] {
        assert_eq!(verdict(&all, "Full", checker), "reachable", "{all:?}");
    }
}

#[test]
fn the_ir_keeps_choose() {
    let model = fixture("tie-break.ideal");
    let (code, ir, stderr) = run(&["generate", model.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(ir.contains("\"choose\""), "{ir}");
    let path = std::env::temp_dir().join(format!("choose-ir-{}.json", std::process::id()));
    std::fs::write(&path, &ir).unwrap();
    let (_, from_source) = check_all(&model);
    let (_, from_ir) = check_all(&path);
    let decided = |all: &[(String, String, String, String)]| {
        all.iter()
            .filter(|(_, c, _, _)| c == "reference" || c == "explicit")
            .map(|(q, c, v, _)| (q.clone(), c.clone(), v.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(decided(&from_source), decided(&from_ir));
}

#[test]
fn the_witness_of_a_tie_ends_with_the_first_bidder() {
    let model = fixture("tie-break.ideal");
    let (code, stdout, stderr) = run(&["witness", model.to_str().unwrap(), "TieToP1"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "reachable", "{report}");
    let trace = report["trace"].to_string();
    assert!(trace.contains("close"), "{trace}");
    let (code, stdout, _) = run(&["witness", model.to_str().unwrap(), "TieToP2"]);
    assert_eq!(code, Some(0), "{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "unreachable", "{report}");
}

#[test]
fn audits_report_an_empty_choose_instead_of_a_result() {
    let model = fixture("empty-update.ideal");
    for command in ["dead-code", "coverage", "explain"] {
        let (code, stdout, stderr) = run(&[command, model.to_str().unwrap()]);
        assert_eq!(code, Some(3), "{command}: {stdout}{stderr}");
        let text = format!("{stdout}{stderr}");
        assert!(text.contains("choose"), "{command}: {text}");
    }
    let (code, stdout, stderr) = run(&["witness", model.to_str().unwrap(), "NothingRuns"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "error", "{report}");
    assert_eq!(
        report["diagnostics"][0]["kind"], "evaluation_error",
        "{report}"
    );
    // A property that fails alone is an error of its own witness search.
    let model = fixture("empty-property.ideal");
    let (_, stdout, _) = run(&["witness", model.to_str().unwrap(), "FirstIsJ1"]);
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "error", "{report}");
    let (_, stdout, _) = run(&["witness", model.to_str().unwrap(), "Full"]);
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["verdict"], "reachable", "{report}");
}

#[test]
fn an_audit_of_a_guarded_choose_reaches_every_action() {
    let model = fixture("guarded.ideal");
    let (code, stdout, stderr) = run(&["coverage", model.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["coverage"], "complete", "{report}");
}

#[test]
fn choose_stays_a_name_outside_an_expression() {
    let source = "model Picker {\n\
         entity Item { A, B }\n\
         var picked: lone Item\n\
         init { no picked }\n\
         behavior choose(i: Item) { guard { no picked } update { picked = i } }\n\
         reachable PickedB { picked = B }\n}\n";
    let path = write("name", source);
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

#[test]
fn choose_takes_a_set_of_atoms_or_integers() {
    let source = "model Records {\n\
         data Pair = { left: Nat, right: Nat }\n\
         var pairs: set Pair\n\
         var picked: lone Pair\n\
         init { no pairs, no picked }\n\
         behavior pick() { guard { some pairs } update { picked = choose(p: pairs) } }\n\
         invariant Fine { lone picked }\n\
         scope Int = 0..1\n}\n";
    let path = write("records", source);
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(
        format!("{stdout}{stderr}").contains("choose"),
        "{stdout}{stderr}"
    );
}

/// TLC's own CHOOSE follows the values' order, where "Amy" precedes "Zed";
/// `choose` follows the declarations.
#[test]
fn the_order_is_the_declaration_order_not_the_names() {
    let source = "model Order {\n\
         entity Person { Zed, Amy }\n\
         enum Level = Zero | Alpha\n\
         var people: set Person\n\
         var levels: set Level\n\
         var first: lone Person\n\
         var level: lone Level\n\
         init { people = Person, levels = Level, no first, no level }\n\
         behavior pick() {\n\
           guard { no first, some people, some levels }\n\
           update { first = choose(p: people)  level = choose(l: levels) }\n\
         }\n\
         behavior drop(p: Person) { guard { no first, p in people } update { people = people - p } }\n\
         reachable ZedFirst { first = Zed, level = Zero }\n\
         reachable AmyFirst expect unreachable { first = Amy, Zed in people }\n\
         reachable AlphaFirst expect unreachable { level = Alpha }\n\
         reachable AmyAlone { first = Amy }\n}\n";
    let path = write("order", source);
    let (code, all) = check_all(&path);
    assert_eq!(code, Some(0), "{all:?}");
    for checker in ["reference", "explicit", "rprob", "sat"] {
        for (question, expected) in [
            ("ZedFirst", "reachable"),
            ("AmyFirst", "unreachable"),
            ("AlphaFirst", "unreachable"),
            ("AmyAlone", "reachable"),
        ] {
            assert_eq!(
                verdict(&all, question, checker),
                expected,
                "{checker} {question}: {all:?}"
            );
        }
    }
}

/// The atoms an entity does not name are ordered after its named ones.
#[test]
fn unnamed_atoms_follow_the_named_ones() {
    let source = "model Pool {\n\
         entity Slot { Main }\n\
         var free: set Slot\n\
         var used: lone Slot\n\
         init { free = Slot, no used }\n\
         behavior take() {\n\
           guard { no used, some free }\n\
           update { used = choose(s: free) }\n\
         }\n\
         behavior retire(s: Slot) { guard { no used, s in free } update { free = free - s } }\n\
         reachable MainUsed { used = Main }\n\
         reachable OtherBeforeMain expect unreachable { some used, used != Main, Main in free }\n\
         reachable OtherUsed { some used, used != Main }\n\
         scope Slot = 3\n}\n";
    let path = write("pool", source);
    let (code, all) = check_all(&path);
    assert_eq!(code, Some(0), "{all:?}");
    for checker in ["reference", "explicit", "rprob", "sat"] {
        for (question, expected) in [
            ("MainUsed", "reachable"),
            ("OtherBeforeMain", "unreachable"),
            ("OtherUsed", "reachable"),
        ] {
            assert_eq!(
                verdict(&all, question, checker),
                expected,
                "{checker} {question}: {all:?}"
            );
        }
    }
}

/// Property tests of an implementation expect the least element too: the
/// cases come from the reference semantics.
#[test]
fn property_test_cases_expect_the_least_element() {
    let model = fixture("guarded.ideal");
    let (code, stdout, stderr) = run(&["generate", model.to_str().unwrap(), "pbt-cases"]);
    assert_eq!(code, Some(0), "{stderr}");
    let cases: Value = serde_json::from_str(&stdout).unwrap();
    let start = cases["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pair| pair["action"] == "start")
        .unwrap();
    let first = start["examples"]
        .as_array()
        .unwrap()
        .iter()
        .find(|example| example["accepted"] == true && example["prefix"] == serde_json::json!([]))
        .unwrap();
    assert_eq!(first["state"]["running"], "J1", "{first}");
    assert_eq!(
        first["state"]["waiting"],
        serde_json::json!(["J2"]),
        "{first}"
    );
    let model = fixture("empty-update.ideal");
    let (code, _, stderr) = run(&["generate", model.to_str().unwrap(), "pbt-cases"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("choose"), "{stderr}");
}

#[test]
fn a_chosen_integer_is_one_value_in_arithmetic() {
    let source = "model Next {\n\
         var free: set Nat\n\
         var after: lone Nat\n\
         init { free = 1..2, no after }\n\
         behavior step() { guard { some free, no after } update { after = choose(n: free) + 1 } }\n\
         reachable Two { after = 2 }\n\
         reachable Three expect unreachable { after = 3 }\n\
         scope Int = 0..3\n}\n";
    let path = write("arith", source);
    let (_, all) = check_all(&path);
    for checker in ["reference", "explicit"] {
        assert_eq!(verdict(&all, "Two", checker), "reachable", "{all:?}");
        assert_eq!(verdict(&all, "Three", checker), "unreachable", "{all:?}");
    }
    assert_agreement(&all);
}

#[test]
fn bool_puts_false_before_true() {
    expect(
        &fixture("bool.ideal"),
        &["reference", "explicit", "sat", "rprob"],
        &[("GotTrue", "reachable"), ("FalseWhileTrue", "reachable")],
    );
}

#[test]
fn a_sum_takes_its_children_in_declaration_order() {
    expect(
        &fixture("sum.ideal"),
        &["reference", "explicit", "rprob"],
        &[
            ("RexChosen", "reachable"),
            ("TomChosen", "reachable"),
            ("TomWhileRex", "unreachable"),
        ],
    );
}

/// `checker-verify` with a reply built from `witness` fields.
fn verify(model: &Path, question: &str, witness: Value) -> (Option<i32>, String, String) {
    let (code, request, stderr) = run(&["checker-request", model.to_str().unwrap(), question]);
    assert_eq!(code, Some(0), "{stderr}");
    let id = serde_json::from_str::<Value>(&request).unwrap()["requestId"].clone();
    let reply = serde_json::json!({
        "version": 1, "requestId": id, "verdict": "violated",
        "coverage": {"kind": "complete"}, "witness": witness,
    });
    let stem = format!("choose-verify-{question}-{}", std::process::id());
    let request_path = std::env::temp_dir().join(format!("{stem}-request.json"));
    let reply_path = std::env::temp_dir().join(format!("{stem}-reply.json"));
    std::fs::write(&request_path, request).unwrap();
    std::fs::write(&reply_path, reply.to_string()).unwrap();
    run(&[
        "checker-verify",
        request_path.to_str().unwrap(),
        reply_path.to_str().unwrap(),
    ])
}

#[test]
fn checker_verify_rejects_a_trace_where_the_property_fails_to_evaluate() {
    let take = |w: &str| serde_json::json!({"kind": "take", "w": w});
    let (code, stdout, stderr) = verify(
        &fixture("verify-invariant.ideal"),
        "I",
        serde_json::json!({
            "config": {}, "initial": {"idle": ["Wz", "Wa"]},
            "commands": [take("Wz"), take("Wa")], "finalState": {"idle": []},
        }),
    );
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(stderr.contains("choose from an empty set"), "{stderr}");
    // A lasso whose loop state makes the property fail is no witness either.
    let (code, stdout, stderr) = verify(
        &fixture("verify-eventually.ideal"),
        "E",
        serde_json::json!({
            "config": {}, "initial": {"idle": ["Wz", "Wa"]},
            "commands": [take("Wa"), take("Wz"), null], "loopStart": 2,
            "finalState": {"idle": []},
        }),
    );
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(stderr.contains("choose from an empty set"), "{stderr}");
}

#[test]
fn observation_pairs_report_a_derive_that_fails_to_evaluate() {
    let model = fixture("observation.ideal");
    for comparison in ["history", "snapshot"] {
        let query = serde_json::json!({
            "at": "Any", "observe": ["k"], "distinguish": ["first"], "comparison": comparison,
        });
        let path = std::env::temp_dir().join(format!(
            "choose-observation-{comparison}-{}.json",
            std::process::id()
        ));
        std::fs::write(&path, query.to_string()).unwrap();
        let (code, stdout, stderr) = run(&[
            "observation-pair",
            model.to_str().unwrap(),
            path.to_str().unwrap(),
        ]);
        assert_eq!(code, Some(0), "{comparison}: {stdout}{stderr}");
        let report: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(report["verdict"], "error", "{comparison}: {report}");
        assert_eq!(report["complete"], false, "{comparison}: {report}");
        assert_eq!(
            report["diagnostics"][0]["kind"], "evaluation_error",
            "{comparison}: {report}"
        );
    }
}

#[test]
fn deadlock_unless_is_read_only_where_no_behavior_is_enabled() {
    expect(
        &fixture("deadlock-unless.ideal"),
        &["reference", "explicit"],
        &[("D", "holds")],
    );
}

/// An `error` that reports a failed evaluation contradicts a complete
/// answer: one search met the error and the other did not.
#[test]
fn an_evaluation_error_disagrees_with_a_complete_answer() {
    use idealis_check::{Answer, Coverage, Diagnostic, Verdict, disagree};
    let answer = |verdict, diagnostics| Answer {
        question: "Q".into(),
        checker: "reference",
        verdict,
        coverage: Coverage::Complete,
        depth: None,
        args: serde_json::Map::new(),
        lacking: Vec::new(),
        detail: None,
        diagnostics,
        lasso: None,
        trace: None,
    };
    let evaluation = || {
        vec![Diagnostic::EvaluationError {
            message: "choose from an empty set of W".into(),
        }]
    };
    for decided in [Verdict::Holds, Verdict::Violated, Verdict::Unreachable] {
        assert!(disagree(
            &answer(Verdict::Error, evaluation()),
            &answer(decided, Vec::new()),
            0
        ));
    }
    // Another failure, such as a solver's, says nothing about the model.
    assert!(!disagree(
        &answer(Verdict::Error, Vec::new()),
        &answer(Verdict::Holds, Vec::new()),
        0
    ));
    assert!(!disagree(
        &answer(Verdict::Error, evaluation()),
        &answer(Verdict::Unknown, Vec::new()),
        0
    ));
}

#[test]
fn every_checker_names_an_evaluation_error_in_its_diagnostics() {
    let (code, stdout, stderr) = run(&[
        fixture("empty-update.ideal").to_str().unwrap(),
        "--checker",
        "all",
    ]);
    assert_ne!(code, Some(0), "{stdout}{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    for entry in report.as_array().unwrap() {
        for answer in entry["answers"].as_array().unwrap() {
            assert_eq!(answer["verdict"], "error", "{answer}");
            assert_eq!(
                answer["diagnostics"][0]["kind"], "evaluation_error",
                "{answer}"
            );
        }
    }
}

/// Every checker checks a state when the search generates it, so a witness
/// generated before a step fails to evaluate counts, and a question with no
/// such witness is an error.
#[test]
fn a_witness_generated_before_an_evaluation_error_counts() {
    let cases: [(&str, &[(&str, &str)]); 4] = [
        (
            "order-update.ideal",
            &[("GotW1", "reachable"), ("NoW2", "error")],
        ),
        (
            "order-update-let.ideal",
            &[("GotA", "reachable"), ("Never", "error")],
        ),
        (
            "order-guard-let.ideal",
            &[("GotA", "reachable"), ("Never", "violated")],
        ),
        ("order-derive.ideal", &[("Picked", "reachable")]),
    ];
    for (name, expected) in cases {
        let (_, all) = check_all(&fixture(name));
        for checker in ["reference", "explicit"] {
            for (question, want) in expected {
                assert_eq!(
                    verdict(&all, question, checker),
                    *want,
                    "{name} {checker} {question}: {all:?}"
                );
            }
        }
    }
}

#[test]
fn arguments_are_tried_in_sig_order_not_name_order() {
    let (_, all) = check_all(&fixture("order-arguments.ideal"));
    assert_error(&all, "GotWa");
}
