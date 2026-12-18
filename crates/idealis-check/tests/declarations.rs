use serde_json::Value;
use std::process::Command;

fn model(name: &str, source: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "idealis-check-declarations-{name}-{}.ideal",
        std::process::id()
    ));
    std::fs::write(&path, source).unwrap();
    path
}

fn check(path: &std::path::Path, checker: &str, question: &str, expect: &str) -> (i32, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args([
            path.to_str().unwrap(),
            "--checker",
            checker,
            "--question",
            question,
            "--expect",
            expect,
        ])
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("{error}: {output:?}"));
    (
        output.status.code().unwrap(),
        report[0]["answers"][0].clone(),
    )
}

const CHECKERS: [&str; 4] = ["reference", "rprob", "explicit", "sat"];

/// A step that breaks a declared multiplicity is not explored, so a negative
/// answer for any other question does not cover the states after it: like a
/// scope exit, it is `unknown` (plans 0148, 0150).
#[test]
fn a_broken_declaration_makes_negative_answers_unknown() {
    let path = model(
        "broken",
        "model Twice {\nenum Key = K\nenum Value = V1 | V2\nvar r: Key -> lone Value\ninit { no r }\n\
         behavior both(k: Key) { update { r = r + k -> V1 + k -> V2 } }\n\
         transition NeverRuns on both { false }\n\
         invariant Empty { no r }\n\
         reachable Filled { some r }\n}\n",
    );
    for checker in CHECKERS {
        for (question, expect) in [
            ("NeverRuns", "holds"),
            ("Empty", "holds"),
            ("Filled", "unreachable"),
        ] {
            let (code, answer) = check(&path, checker, question, expect);
            assert_eq!(
                answer["verdict"], "unknown",
                "{checker} {question}: {answer}"
            );
            assert_ne!(code, 0, "{checker} {question}: --expect {expect} must fail");
            let kinds: Vec<_> = answer["diagnostics"]
                .as_array()
                .unwrap_or_else(|| panic!("{checker} {question}: {answer}"))
                .iter()
                .map(|diagnostic| diagnostic["kind"].clone())
                .collect();
            assert_eq!(kinds, ["declaration_violation"], "{checker} {question}");
        }
        let (code, answer) = check(&path, checker, "Declarations", "violated");
        assert_eq!(answer["verdict"], "violated", "{checker}: {answer}");
        assert_eq!(code, 0, "{checker}");
    }
    std::fs::remove_file(path).unwrap();
}

/// A witness found before the broken step stays definite.
#[test]
fn a_broken_declaration_keeps_witnesses_definite() {
    let path = model(
        "witness",
        "model Twice {\nenum Key = K\nenum Value = V1 | V2\nvar r: Key -> lone Value\ninit { no r }\n\
         behavior put(k: Key) { update { r = r + k -> V1 } }\n\
         behavior both(k: Key) { update { r = r + k -> V1 + k -> V2 } }\n\
         invariant Empty { no r }\n\
         reachable Filled { some r }\n}\n",
    );
    for checker in CHECKERS {
        for (question, verdict) in [("Empty", "violated"), ("Filled", "reachable")] {
            let (code, answer) = check(&path, checker, question, verdict);
            assert_eq!(answer["verdict"], verdict, "{checker} {question}: {answer}");
            assert_eq!(code, 0, "{checker} {question}");
        }
    }
    std::fs::remove_file(path).unwrap();
}

/// Without a broken declaration, the answers and diagnostics do not change.
#[test]
fn a_kept_declaration_leaves_negative_answers_definite() {
    let path = model(
        "kept",
        "model Once {\nenum Key = K\nenum Value = V1 | V2\nvar r: Key -> lone Value\ninit { no r }\n\
         behavior assign(k: Key, v: Value) { update { r = r ++ k -> v } }\n\
         invariant AtMostOne { all k: Key | lone k.r }\n\
         reachable Both { some r & K -> V1, some r & K -> V2 }\n}\n",
    );
    for checker in CHECKERS {
        for (question, verdict) in [("AtMostOne", "holds"), ("Both", "unreachable")] {
            let (code, answer) = check(&path, checker, question, verdict);
            assert_eq!(answer["verdict"], verdict, "{checker} {question}: {answer}");
            assert_eq!(answer.get("diagnostics"), None, "{checker} {question}");
            // A bounded SAT answer is not definite, so `--expect` exits 3.
            assert_eq!(
                code,
                if checker == "sat" { 3 } else { 0 },
                "{checker} {question}"
            );
        }
    }
    std::fs::remove_file(path).unwrap();
}
