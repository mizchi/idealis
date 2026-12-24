//! The model against the documented examples and Blood's recorded verdicts.
//! None of these tests needs the Blood compiler.
use idealis_blood_ownership::{oracle::Oracle, program, root};
use serde_json::Value;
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

/// The memory side alone calls the documented refusals dangerous, except rule
/// 9's: the other field is still empty at the exit there.
#[test]
fn the_memory_side_agrees_that_the_refused_examples_are_dangerous() {
    let mut memory = Oracle::new("memory").unwrap();
    for example in fixture("examples.json")["examples"].as_array().unwrap() {
        let verdict = memory.judge(&statements(example)).unwrap();
        assert_eq!(verdict.refused, None);
        assert_eq!(
            verdict.hazard,
            !example["refused"].is_null(),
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

#[test]
fn every_statement_of_the_model_has_a_rendering() {
    let oracle = Oracle::new("blood").unwrap();
    let alphabet = oracle.alphabet();
    assert_eq!(alphabet.len(), 41);
    let rendered: BTreeSet<String> = alphabet
        .iter()
        .map(|s| program::render_statement(s).unwrap())
        .collect();
    assert_eq!(rendered.len(), alphabet.len());
    assert!(program::render_statement("borrow V Inner").is_err());
}

#[test]
fn enumeration_keeps_one_of_each_pair_of_holder_swaps() {
    let alphabet = Oracle::new("blood").unwrap().alphabet();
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
    assert_eq!(parsed, ("use_after_move".into(), "p7".into()));
    let names = ["p6", "p7", "p8"].map(String::from);
    let mistyped = "[typecheck] rejected type_mismatch: … (ownership:p8) at programs.blood:9:1";
    let answer = serde_json::json!({ "stage": "check", "diagnostics": [text, mistyped] });
    let found = verdicts(&answer.to_string(), &names).unwrap();
    assert_eq!(found[0], Real::Accepted);
    assert_eq!(found[1], Real::Refused("use_after_move".into()));
    assert!(matches!(found[2], Real::Other(_)));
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
    let programs = program::exhaustive(&oracle.alphabet(), 2);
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
