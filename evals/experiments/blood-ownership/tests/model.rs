//! The model against the documented examples and Blood's recorded verdicts.
//! None of these tests needs the Blood compiler.
use idealis_blood_ownership::{blood::Real, measure, oracle::Oracle, program, refute, root};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn fixture(name: &str) -> Value {
    let path = root().join("fixtures/blood-ownership").join(name);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn statements(value: &Value) -> Vec<String> {
    let list = value["program"].as_array().unwrap();
    list.iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_documented_examples_get_the_documented_verdict() {
    let mut oracle = Oracle::new("blood").unwrap();
    for example in fixture("examples.json")["examples"].as_array().unwrap() {
        let verdict = oracle.judge(&statements(example)).unwrap();
        assert_eq!(
            verdict.refused.as_deref(),
            example["refused"].as_str(),
            "{}",
            example["id"]
        );
        assert!(!verdict.hazard, "{}", example["id"]);
    }
}

/// The memory side alone calls the documented refusals dangerous, except the
/// one of rule 9 on `k`: nothing reads the field that stays empty.
#[test]
fn the_memory_side_agrees_that_the_refused_examples_are_dangerous() {
    let mut memory = Oracle::new("memory").unwrap();
    for example in fixture("examples.json")["examples"].as_array().unwrap() {
        let verdict = memory.judge(&statements(example)).unwrap();
        assert_eq!(verdict.refused, None);
        let harmless = example["id"] == "rule9.keep_field";
        assert_eq!(
            verdict.hazard,
            !example["refused"].is_null() && !harmless,
            "{}",
            example["id"]
        );
    }
}

/// Refilling every field after a whole move is safe in memory, and rule 9
/// refuses it all the same.
#[test]
fn rule_nine_refuses_a_safe_program() {
    let program = ["takeWhole", "write A", "write B"].map(String::from);
    let verdict = Oracle::new("blood").unwrap().judge(&program).unwrap();
    assert_eq!(verdict.refused.as_deref(), Some("WholeMove"));
    assert!(
        !Oracle::new("memory")
            .unwrap()
            .judge(&program)
            .unwrap()
            .hazard
    );
    let lenient = Oracle::new("withoutWholeMove").unwrap().judge(&program);
    assert_eq!(lenient.unwrap().refused, None);
}

#[test]
fn an_unknown_statement_is_an_error_and_not_a_verdict() {
    let mut oracle = Oracle::new("blood").unwrap();
    assert!(oracle.judge(&["borrow V Inner".to_string()]).is_err());
    assert!(oracle.judge(&["nothing".to_string()]).is_err());
    assert!(Oracle::new("missing").is_err());
}

/// The rendering gives every loop the same `m`, and the model lets each loop
/// choose its own number of turns, so a second loop has no verdict.
#[test]
fn a_second_loop_is_an_error_and_not_a_verdict() {
    let mut oracle = Oracle::new("blood").unwrap();
    let one = "loop; write S; end";
    assert!(oracle.judge(&program::parse(one)).is_ok());
    let two = program::parse(&format!("{one}; {one}"));
    assert!(oracle.judge(&two).is_err());
    assert!(oracle.refusal(&two).is_err());
}

/// `lint` counts what Blood does not judge: a wrong rendering, and what the
/// stage after the checker gives up on. It never shows a verdict.
#[test]
fn lint_counts_every_program_without_a_verdict() {
    let programs = ["read S", "take S", "borrow V S", "borrow V A", "seeWhole"];
    let programs = programs.map(program::parse);
    let mistyped = "[typecheck] rejected type_mismatch: … (ownership:p4) at programs.blood:9:1";
    let real = [
        Real::Accepted,
        Real::Refused("use_after_move".into()),
        Real::Unsupported("BIR ownership rule LenderKilled".into()),
        Real::Unsupported("BIR ownership rule LenderKilled".into()),
        Real::Other(mistyped.into()),
    ];
    let kinds = measure::not_judged(&programs, &real);
    let found: Vec<(&str, Vec<&Vec<String>>)> = kinds
        .iter()
        .map(|(kind, programs)| (kind.as_str(), programs.clone()))
        .collect();
    let wrong = "[typecheck] rejected type_mismatch: …";
    let later = "after the checker: BIR ownership rule LenderKilled";
    assert_eq!(
        found,
        [
            (wrong, vec![&programs[4]]),
            (later, vec![&programs[2], &programs[3]])
        ]
    );
}

#[test]
fn every_statement_of_the_model_has_a_rendering() {
    let mut oracle = Oracle::new("blood").unwrap();
    let (outside, inside) = (oracle.alphabet().unwrap(), oracle.body_alphabet().unwrap());
    assert_eq!((outside.len(), inside.len()), (86, 90));
    let rendered: BTreeSet<String> = inside
        .iter()
        .map(|s| program::render_statement(s, 0).unwrap())
        .collect();
    assert_eq!(rendered.len(), inside.len());
    assert!(outside.iter().all(|s| inside.contains(s)));
    assert!(program::render_statement("borrow V Inner", 0).is_err());
}

#[test]
fn enumeration_keeps_one_of_each_pair_of_holder_swaps() {
    let alphabet = Oracle::new("straight").unwrap().alphabet().unwrap();
    let programs = program::exhaustive(&alphabet, 2);
    let set: BTreeSet<_> = programs.iter().cloned().collect();
    assert_eq!(set.len(), programs.len());
    let mut all = 0;
    for first in std::iter::once(None).chain(alphabet.iter().map(Some)) {
        for second in std::iter::once(None).chain(alphabet.iter().map(Some)) {
            if first.is_none() && second.is_some() {
                continue;
            }
            let program: Vec<String> = first.into_iter().chain(second).cloned().collect();
            let swapped = program::swap_holders(&program);
            assert!(
                set.contains(&program) || set.contains(&swapped),
                "{program:?}"
            );
            assert!(program == swapped || !(set.contains(&program) && set.contains(&swapped)));
            all += 1;
        }
    }
    assert_eq!(all, 1 + 41 + 41 * 41);
}

#[test]
fn a_diagnostic_names_its_code_and_function() {
    use idealis_blood_ownership::blood::{Real, parse_diagnostic, verdicts};
    let text = "[access] rejected use_after_move: use of moved value `g` (moved at expr 2) (ownership:p7) at programs.blood:49:68 (expr 4)\n --> …";
    let parsed = parse_diagnostic(text).unwrap();
    assert_eq!(parsed, (Some("use_after_move".into()), "p7".into()));
    let names = ["p6", "p7", "p8"].map(String::from);
    let mistyped = "[access] unsupported ownership: a value … (ownership:p8) at programs.blood:9:1";
    let answer = serde_json::json!({ "stage": "check", "diagnostics": [text, mistyped] });
    let found = verdicts(&answer.to_string(), &names).unwrap();
    assert_eq!(found[0], Real::Accepted);
    assert_eq!(found[1], Real::Refused("use_after_move".into()));
    assert!(matches!(found[2], Real::Other(_)));
    // The stage after the checker is not a refusal, and does not hide one.
    let lower = "[lower] unsupported ownership: BIR ownership rule LenderKilled: lender … (ownership:p7) at programs.blood:9:1";
    let answer = serde_json::json!({ "stage": "check", "diagnostics": [lower] });
    let found = verdicts(&answer.to_string(), &names).unwrap();
    assert!(matches!(found[1], Real::Unsupported(_)));
    let answer = serde_json::json!({ "stage": "check", "diagnostics": [lower, text, lower] });
    let found = verdicts(&answer.to_string(), &names).unwrap();
    assert_eq!(found[1], Real::Refused("use_after_move".into()));
    // Neither a checker that did not run nor an unreadable line is a pass.
    let load = serde_json::json!({ "stage": "load", "diagnostics": [] });
    assert!(verdicts(&load.to_string(), &names).is_err());
    let odd = serde_json::json!({ "stage": "check", "diagnostics": ["odd"] });
    assert!(verdicts(&odd.to_string(), &names).is_err());
}

/// Blood's verdicts on every program of at most two statements, recorded by
/// `record`. The comparison needs no Blood.
#[test]
fn the_model_agrees_with_the_recorded_verdicts() {
    let recorded = fixture("verdicts.json");
    let recorded = recorded["verdicts"].as_object().unwrap();
    let mut oracle = Oracle::new("blood").unwrap();
    let alphabet = Oracle::new("straight").unwrap().alphabet().unwrap();
    let programs = program::exhaustive(&alphabet, 2);
    assert_eq!(programs.len(), recorded.len());
    let (mut refused, mut accepted) = (0, 0);
    for program in programs {
        let real = &recorded[&program.join("; ")];
        let verdict = oracle.judge(&program).unwrap();
        assert_eq!(verdict.refused.is_some(), !real.is_null(), "{program:?}");
        *(if real.is_null() {
            &mut accepted
        } else {
            &mut refused
        }) += 1;
    }
    assert!(refused > 0 && accepted > 0);
}

/// Blood's verdicts on what a function does to the origins of `k`. The stage
/// after the checker gives up on programs that the checker did not refuse.
#[test]
fn the_model_agrees_on_structs_passed_through_functions() {
    let recorded = fixture("keep-verdicts.json");
    let mut oracle = Oracle::new("blood").unwrap();
    let mut wrong = Vec::new();
    for (text, real) in recorded["verdicts"].as_object().unwrap() {
        let verdict = oracle.judge(&program::parse(text)).unwrap();
        if verdict.refused.is_some() != !(real.is_null() || real == "unsupported") {
            wrong.push((text, verdict.refused, real));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Three kinds of safe programs that both checkers refuse: rule 9 above, a
/// condition the checker does not follow, and a copy of a stale view.
#[test]
fn a_safe_program_can_be_refused() {
    let mut oracle = Oracle::new("blood").unwrap();
    let mut memory = Oracle::new("memory").unwrap();
    for (program, rule) in [
        (["takeMaybe S", "writeMaybe S", "read S"], "UseAfterMove"),
        (["borrow V S", "write S", "rebind V W"], "LiveView"),
    ] {
        let program = program.map(String::from);
        assert!(!memory.judge(&program).unwrap().hazard);
        let refused = oracle.judge(&program).unwrap().refused;
        assert_eq!(refused.as_deref(), Some(rule));
    }
}

/// The loop's join against the rules without it: a loop is refused when some
/// number of turns, written out, is refused.
#[test]
fn a_loop_is_refused_when_some_number_of_turns_is() {
    let mut oracle = Oracle::new("blood").unwrap();
    let body = oracle.body_alphabet().unwrap();
    let after = oracle.alphabet().unwrap();
    let (mut refused, mut accepted) = (0, 0);
    for first in body.iter().filter(|s| !s.starts_with("borrowTurn")) {
        for second in &after {
            let body = std::slice::from_ref(first);
            let program = program::with_loop(&[], body, std::slice::from_ref(second));
            let verdict = oracle.judge(&program).unwrap().refused.is_some();
            let turns = (0..=4).any(|turns| {
                let flat = program::unrolled(&program, turns);
                oracle.judge(&flat).unwrap().refused.is_some()
            });
            assert_eq!(verdict, turns, "{program:?}");
            *(if verdict { &mut refused } else { &mut accepted }) += 1;
        }
    }
    assert!(refused > 0 && accepted > 0);
}

/// Where the readings of rule 13 part: a struct with one stale field, and a
/// struct that came back whole from a function.
#[test]
fn the_readings_of_rule_thirteen_part() {
    let stale_field = "borrow One S; write S; useView Two";
    let passed = "borrow One S; passKeep; write S; useView Two";
    for (config, field, whole) in [
        ("bystruct", Some("LiveView"), Some("LiveView")),
        ("fieldwise", None, None),
        ("blood", None, Some("LiveView")),
    ] {
        let mut oracle = Oracle::new(config).unwrap();
        for (program, expected) in [(stale_field, field), (passed, whole)] {
            let verdict = oracle.judge(&program::parse(program)).unwrap();
            assert_eq!(verdict.refused.as_deref(), expected, "{config}: {program}");
            assert!(!verdict.hazard);
        }
    }
}

/// A counterexample to each checker with a rule removed or a mistake added:
/// it accepts a dangerous program that the whole checker refuses.
#[test]
fn every_faulty_checker_accepts_a_dangerous_program() {
    let witnesses = fixture("witnesses.json");
    let witnesses = witnesses["witnesses"].as_object().unwrap();
    // Rule 9 is not needed for safety: `inductive` proves the model without it.
    let faulty = measure::VARIANTS
        .iter()
        .filter(|v| **v != "withoutWholeMove");
    let mut whole = Oracle::new("blood").unwrap();
    let mut seen = 0;
    for config in faulty {
        let program = program::parse(witnesses[*config].as_str().unwrap());
        let verdict = Oracle::new(config).unwrap().judge(&program).unwrap();
        assert_eq!((verdict.refused, verdict.hazard), (None, true), "{config}");
        assert!(whole.judge(&program).unwrap().refused.is_some(), "{config}");
        seen += 1;
    }
    assert_eq!(seen, witnesses.len());
}

/// One real path is enough to know whether the checker refuses.
#[test]
fn a_single_path_gives_the_same_refusal() {
    let mut oracle = Oracle::new("blood").unwrap();
    for example in fixture("examples.json")["examples"].as_array().unwrap() {
        let program = statements(example);
        let verdict = oracle.judge(&program).unwrap();
        assert_eq!(oracle.refusal(&program).unwrap(), verdict.refused);
    }
}

/// Only a counterexample that was read back counts as one (plan 0184).
#[test]
fn a_path_that_is_not_read_back_is_not_a_counterexample() {
    let report = |answer: Value| json!([{ "answers": [answer] }]);
    let read = |answer: Value| refute::read_answer(&report(answer));
    assert_eq!(
        read(
            json!({ "verdict": "violated", "depth": 2, "trace": { "commands": [
            { "kind": "take", "x": "S" }, { "h": "V", "kind": "borrow", "x": "S" }
        ] } })
        ),
        json!({ "verdict": "violated", "depth": 2, "commands": ["take x=S", "borrow h=V x=S"] })
    );
    assert_eq!(
        read(json!({ "verdict": "violated", "trace": { "undecoded": "step 2" } })),
        json!({ "verdict": "undecoded", "detail": "step 2" })
    );
    assert_eq!(
        read(json!({ "verdict": "error", "detail": "no" })),
        json!({ "verdict": "error", "detail": "no" })
    );
    assert_eq!(read(Value::Null)["verdict"], "no answer");
}

/// A run ID belongs to one process, also when two start at once.
#[test]
fn a_run_id_is_claimed_once() {
    let runs = std::env::temp_dir().join(format!("blood-runs-{}", std::process::id()));
    let claims: Vec<Result<_, String>> = std::thread::scope(|scope| {
        let claims: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| measure::claim(&runs, "r1")))
            .collect();
        claims.into_iter().map(|c| c.join().unwrap()).collect()
    });
    std::fs::remove_dir_all(&runs).unwrap();
    assert_eq!(claims.iter().filter(|claim| claim.is_ok()).count(), 1);
    for error in claims.into_iter().filter_map(Result::err) {
        assert!(error.contains("use a new run ID"), "{error}");
    }
}

/// A run asks its copies: a build or an edit during it changes no answer.
#[test]
fn a_run_keeps_its_checker_and_model() {
    let work = std::env::temp_dir().join(format!("blood-subject-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let (checker, model) = (work.join("checker"), work.join("model"));
    std::fs::write(&checker, "checker 1").unwrap();
    std::fs::write(&model, "model 1").unwrap();
    let copies = work.join("copies");
    let subject = refute::Subject::copy(copies.clone(), &checker, &model).unwrap();
    std::fs::write(&checker, "checker 2").unwrap();
    std::fs::write(&model, "model 2").unwrap();
    let read = |path| std::fs::read_to_string(path).unwrap();
    assert_eq!(read(&subject.checker), "checker 1");
    assert_eq!(read(&subject.model), "model 1");
    drop(subject);
    assert!(!copies.exists());
    std::fs::remove_dir_all(&work).unwrap();
}
