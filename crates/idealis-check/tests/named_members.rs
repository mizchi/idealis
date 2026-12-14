//! Named members of a scoped sig (#276): `sig Handler { H1, H2 }` names two
//! atoms of `Handler`, and `scope Handler = 3` adds one unnamed atom. The
//! model gives the same answers as the workaround that fixes an enum at the
//! largest size and pins the members in use per config.
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/named-members")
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

/// A model written to a temporary file.
fn source(name: &str, text: &str) -> String {
    let path: PathBuf = std::env::temp_dir().join(format!(
        "idealis-named-members-{}-{name}.ideal",
        std::process::id()
    ));
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

type Answer = (String, String, Option<u64>);
/// `(config, question, checker) -> (verdict, coverage, depth)`.
type Answers = BTreeMap<(String, String, String), Answer>;

/// `(config, question, checker) -> (verdict, coverage, depth)`, and the
/// checkers that did not answer, with their reasons.
fn answers(path: &str) -> (Answers, Vec<String>) {
    let (code, stdout, stderr) = run(&[path, "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    let report: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"));
    let mut answers = BTreeMap::new();
    let mut unsupported = Vec::new();
    for entry in report.as_array().unwrap() {
        let config = entry["config"].as_str().unwrap_or("").to_owned();
        let question = entry["question"].as_str().unwrap().to_owned();
        for answer in entry["answers"].as_array().unwrap() {
            answers.insert(
                (
                    config.clone(),
                    question.clone(),
                    answer["checker"].as_str().unwrap().to_owned(),
                ),
                (
                    answer["verdict"].as_str().unwrap().to_owned(),
                    answer["coverage"]["kind"].as_str().unwrap().to_owned(),
                    answer["depth"].as_u64(),
                ),
            );
        }
        for skipped in entry["unsupported"].as_array().into_iter().flatten() {
            unsupported.push(format!(
                "{config}/{question}/{}: {}",
                skipped["checker"].as_str().unwrap(),
                skipped["reason"].as_str().unwrap()
            ));
        }
    }
    (answers, unsupported)
}

fn verdict<'a>(answers: &'a Answers, key: [&str; 3]) -> &'a str {
    let [config, question, checker] = key;
    &answers
        .get(&(config.into(), question.into(), checker.into()))
        .unwrap_or_else(|| panic!("no {key:?} in {answers:?}"))
        .0
}

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

#[test]
fn named_members_answer_as_the_enum_workaround() {
    let (named, _) = answers(&fixture("named.ideal"));
    let (workaround, _) = answers(&fixture("workaround.ideal"));
    let pick = |answers: &Answers| {
        answers
            .iter()
            .filter(|((_, _, checker), _)| CHECKERS.contains(&checker.as_str()))
            .map(|(key, answer)| (key.clone(), answer.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(pick(&named), pick(&workaround));
    // Every checker answers every question in both configs.
    assert_eq!(pick(&named).len(), 2 * 8 * CHECKERS.len(), "{named:?}");
    for checker in CHECKERS {
        assert_eq!(
            verdict(&named, ["two", "UnnamedFirst", checker]),
            "unreachable"
        );
        assert_eq!(
            verdict(&named, ["three", "UnnamedFirst", checker]),
            "reachable"
        );
        assert_eq!(verdict(&named, ["two", "NamedFirst", checker]), "holds");
        assert_eq!(
            verdict(&named, ["three", "NamedFirst", checker]),
            "violated"
        );
        assert_eq!(
            named[&("three".into(), "AllRead".into(), checker.into())],
            ("reachable".into(), "complete".into(), Some(3))
        );
    }
}

#[test]
fn sat_tells_named_members_from_the_unnamed_atom() {
    let (answers, unsupported) = answers(&fixture("named-sat.ideal"));
    assert!(
        !unsupported.iter().any(|reason| reason.contains("/sat:")),
        "{unsupported:?}"
    );
    for config in ["two", "three"] {
        for question in [
            "H1First",
            "H2First",
            "UnnamedFirst",
            "AllRead",
            "NamedFirst",
            "AtMostTwo",
        ] {
            assert_eq!(
                verdict(&answers, [config, question, "sat"]),
                verdict(&answers, [config, question, "reference"]),
                "{config}/{question}"
            );
        }
    }
    // A symmetry that swapped H1 with the unnamed atom would keep only one
    // of these first reads.
    for question in ["H1First", "H2First", "UnnamedFirst"] {
        assert_eq!(verdict(&answers, ["three", question, "sat"]), "reachable");
    }
}

#[test]
fn sat_answers_named_members_where_it_answers_a_scoped_sig() {
    let text = std::fs::read_to_string(fixture("named-sat.ideal")).unwrap();
    let plain = text
        .replace("sig Handler { H1, H2 }", "sig Handler")
        .replace("first = H1", "some first")
        .replace("first = H2", "some first")
        .replace("first - (H1 + H2)", "first")
        .replace("first in H1 + H2", "lone first")
        .replace(" expect { UnnamedFirst unreachable }", "")
        .replace("NamedFirst violated, ", "");
    let (answers, unsupported) = answers(&source("plain", &plain));
    assert!(
        !unsupported.iter().any(|reason| reason.contains("/sat:")),
        "{unsupported:?}"
    );
    assert_eq!(verdict(&answers, ["three", "AllRead", "sat"]), "reachable");
}

#[test]
fn a_sig_without_a_scope_has_exactly_its_named_members() {
    let path = source(
        "unscoped",
        "model Unscoped
sig Handler { H1, H2 }
var read: set Handler
init { no read }
behavior readOne(h: Handler) {
  guard { h not in read }
  update { read = read + h }
}
invariant TwoHandlers { #Handler = 2, Handler = H1 + H2 }
reachable BothRead { read = H1 + H2 }
",
    );
    let (answers, unsupported) = answers(&path);
    for checker in CHECKERS.into_iter().chain(["sat"]) {
        assert_eq!(verdict(&answers, ["", "TwoHandlers", checker]), "holds");
        assert_eq!(verdict(&answers, ["", "BothRead", checker]), "reachable");
    }
    assert!(unsupported.is_empty(), "{unsupported:?}");
}

#[test]
fn a_scope_below_the_named_members_is_an_error() {
    let text = std::fs::read_to_string(fixture("named.ideal")).unwrap();
    let path = source(
        "below",
        &text.replace(
            "config two { scope Handler = 2 }",
            "config two { scope Handler = 1 }",
        ),
    );
    let (code, _, stderr) = run(&[&path]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("config two: scope Handler = 1 is below its 2 named members H1, H2"),
        "{stderr}"
    );
}

#[test]
fn a_named_member_is_a_name_of_its_own() {
    for (label, text) in [
        (
            "enum",
            "model Clash\nenum Mode = H1 | Off\nsig Handler { H1, H2 }\nvar m: one Mode\ninit { m = Off }\ninvariant I { m = Off }\n",
        ),
        (
            "twice",
            "model Clash\nsig Handler { H1, H1 }\nvar m: lone Handler\ninit { no m }\ninvariant I { no m }\n",
        ),
        (
            "sig",
            "model Clash\nsig Handler { Handler, H2 }\nvar m: lone Handler\ninit { no m }\ninvariant I { no m }\n",
        ),
    ] {
        let (code, _, stderr) = run(&[&source(label, text)]);
        assert_eq!(code, Some(2), "{label}: {stderr}");
        assert!(stderr.contains("duplicate name"), "{label}: {stderr}");
    }
}

#[test]
fn an_included_behavior_takes_a_named_member_as_its_argument() {
    let path = source(
        "includes",
        "model Includes
sig Handler { H1, H2 }
var read: set Handler
init { no read }
behavior readOne(h: Handler) {
  guard { h not in read }
  update { read = read + h }
}
behavior readH1() includes readOne(H1) {}
reachable H1Read { H1 in read }
reachable H2Read expect unreachable { H2 in read }
config two { scope Handler = 2 }
config three { scope Handler = 3 }
",
    );
    let (answers, _) = answers(&path);
    for config in ["two", "three"] {
        for checker in CHECKERS {
            assert_eq!(verdict(&answers, [config, "H1Read", checker]), "reachable");
            assert_eq!(
                verdict(&answers, [config, "H2Read", checker]),
                "unreachable"
            );
        }
    }
}

#[test]
fn the_ir_keeps_named_members() {
    let model = idealis_model::parse(&std::fs::read_to_string(fixture("named.ideal")).unwrap())
        .unwrap()
        .configured("three")
        .unwrap();
    let ir = idealis_check::ir::to_ir(&model).unwrap();
    let json = serde_json::to_value(&ir).unwrap();
    assert_eq!(
        json["sig_members"],
        serde_json::json!([{ "name": "Handler", "members": ["H1", "H2"] }])
    );
    let (back, omitted) = idealis_check::ir::parse(&json.to_string()).unwrap();
    assert!(omitted.is_empty());
    assert_eq!(idealis_check::ir::to_ir(&back).unwrap(), ir);
    let report = |model: &idealis_model::Model| {
        format!(
            "{:?}",
            idealis_model::reference::analyze(model, 100_000).verdicts
        )
    };
    assert_eq!(report(&back), report(&model));
}

#[test]
fn a_component_and_its_root_use_the_named_members_of_an_imported_sig() {
    let (answers, unsupported) = answers(&fixture("composed/system.ideal"));
    assert!(unsupported.is_empty(), "{unsupported:?}");
    for checker in CHECKERS.into_iter().chain(["sat"]) {
        assert_eq!(
            verdict(&answers, ["two", "WatchedRead", checker]),
            "reachable"
        );
        assert_eq!(verdict(&answers, ["two", "AtMostTwo", checker]), "holds");
        assert_eq!(verdict(&answers, ["two", "left_H1Leads", checker]), "holds");
        assert_eq!(
            verdict(&answers, ["three", "AtMostTwo", checker]),
            "violated"
        );
    }
    for checker in CHECKERS {
        assert_eq!(
            answers[&("three".into(), "AllRead".into(), checker.into())],
            ("reachable".into(), "complete".into(), Some(3))
        );
    }
}
