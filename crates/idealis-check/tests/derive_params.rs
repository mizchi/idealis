//! `derive name(p: T, …) = e` (#266): a clamp, a saturating increment and a
//! parameterized `select` with a predicate over it, each compared with the
//! model that writes every call out by hand. The reference, explicit and
//! rprob checkers answer every question with the same verdict, coverage and
//! depth, and the JSON IR is the hand-written one.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/derive-params")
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

/// The verdict of one question under one checker, which must have explored
/// the whole state space.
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

/// Each model, its hand-expanded twin, and the verdict every checker gives
/// each property.
const MODELS: [(&str, &[(&str, &str)]); 3] = [
    (
        "clamp",
        &[
            ("Clamped", "holds"),
            ("ReadingInside", "holds"),
            ("Top", "reachable"),
            ("ReadingAtTop", "unreachable"),
        ],
    ),
    (
        "saturate",
        &[
            ("Bounded", "holds"),
            ("ErrorsWithinTries", "holds"),
            ("Saturated", "reachable"),
            ("NeverSaturated", "violated"),
        ],
    ),
    (
        "select",
        &[
            ("PaidInOrder", "violated"),
            ("Mixed", "reachable"),
            ("NeverMixed", "violated"),
        ],
    ),
];

#[test]
fn every_checker_answers_as_for_the_hand_expanded_model() {
    for (name, expected) in MODELS {
        let with_derives = verdicts(&fixtures().join(format!("{name}.ideal")));
        let by_hand = verdicts(&fixtures().join(format!("{name}-expanded.ideal")));
        assert_eq!(with_derives, by_hand, "{name}");
        for (question, answer) in expected {
            for checker in ["reference", "explicit", "rprob"] {
                assert_eq!(
                    verdict(&with_derives, question, checker),
                    *answer,
                    "{name}: {question}/{checker}"
                );
            }
        }
    }
}

/// Parts named by `let` (#393), and binders that meet those of the caller
/// (#394). The two models differ in the names of their binders and in how
/// a changed count is written, so only their answers are compared.
#[test]
fn bindings_and_renamed_binders_answer_as_written_out() {
    let with_let = verdicts(&fixtures().join("let.ideal"));
    let by_hand = verdicts(&fixtures().join("let-expanded.ideal"));
    assert_eq!(with_let.0, by_hand.0);
    for (question, answer) in [
        ("ScoreInRange", "holds"),
        ("ScoreStaysLow", "violated"),
        ("RanksInRange", "holds"),
        ("AllApart", "reachable"),
        ("Stops", "violated"),
    ] {
        for checker in ["reference", "explicit", "rprob"] {
            assert_eq!(
                verdict(&with_let, question, checker),
                answer,
                "{question}/{checker}"
            );
        }
    }
}

#[test]
fn the_ir_has_no_calls_and_is_the_hand_expanded_one() {
    let ir = |path: PathBuf| {
        let (code, stdout, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
        assert_eq!(code, Some(0), "{stderr}");
        stdout
    };
    for (name, _) in MODELS {
        let with_derives = ir(fixtures().join(format!("{name}.ideal")));
        assert_eq!(
            with_derives,
            ir(fixtures().join(format!("{name}-expanded.ideal"))),
            "{name}"
        );
    }
}
