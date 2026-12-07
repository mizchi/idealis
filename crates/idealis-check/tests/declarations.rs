use serde_json::Value;
use std::process::Command;

/// A step that breaks a declared multiplicity is not explored, and transition
/// properties are not evaluated on it, so a definite answer for any other
/// question must say so (plan 0148).
#[test]
fn definite_answers_report_a_broken_declaration() {
    let path = std::env::temp_dir().join(format!(
        "idealis-check-declarations-{}.ideal",
        std::process::id()
    ));
    std::fs::write(
        &path,
        "model Twice\nenum Key = K\nenum Value = V1 | V2\nvar r: Key -> lone Value\ninit { no r }\n\
         behavior both(k: Key) { update { r = r + k -> V1 + k -> V2 } }\n\
         transition NeverRuns on both { false }\n\
         invariant Empty { no r }\n",
    )
    .unwrap();
    for checker in ["reference", "rprob"] {
        for (question, verdict) in [("NeverRuns", "holds"), ("Empty", "holds")] {
            let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
                .args([
                    path.to_str().unwrap(),
                    "--checker",
                    checker,
                    "--question",
                    question,
                    "--expect",
                    verdict,
                ])
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            let answer = &report[0]["answers"][0];
            assert_eq!(answer["verdict"], verdict, "{checker} {question}");
            assert_eq!(
                answer["diagnostics"],
                serde_json::json!([{"kind": "declaration_violation", "depth": 1}]),
                "{checker} {question}"
            );
        }
    }
    std::fs::remove_file(path).unwrap();
}
