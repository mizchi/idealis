//! A statement-level `else if` in `update` (#313) answers as the nested
//! `else { if … }`, under every checker, and has the same update branches.
#[path = "support/same_answers.rs"]
mod same_answers;
use same_answers::{answer, fixtures, run, same_answers};
use serde_json::Value;

#[test]
fn the_issue_example_answers_as_the_nested_form() {
    let found = same_answers("else-if.ideal", "else-if-nested.ideal");
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(
            answer(&found, "Two", checker),
            ("reachable".into(), "complete".into(), Some(2))
        );
        assert_eq!(answer(&found, "NeverTwo", checker).2, Some(2));
        assert_eq!(answer(&found, "BelowThree", checker).0, "holds");
    }
}

#[test]
fn a_chain_over_atoms_answers_as_the_nested_form_under_sat_too() {
    let found = same_answers("light.ideal", "light-nested.ideal");
    for checker in ["reference", "explicit", "sat", "rprob"] {
        assert_eq!(answer(&found, "FullCycle", checker).0, "reachable");
        assert_eq!(answer(&found, "YellowAfterGreen", checker).0, "holds");
        assert_eq!(answer(&found, "NeverStopped", checker).0, "violated");
    }
}

/// The JSON of a command, without the source positions that differ
/// between the two spellings.
fn report(args: &[&str]) -> Value {
    let (code, stdout, stderr) = run(args);
    assert!(matches!(code, Some(0 | 1)), "{stderr}\n{stdout}");
    let mut value: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}"));
    strip_positions(&mut value);
    value
}

fn strip_positions(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for key in [
                "line",
                "column",
                "offset",
                "source",
                "span",
                "path_file",
                "file",
            ] {
                map.remove(key);
            }
            map.values_mut().for_each(strip_positions);
        }
        Value::Array(items) => items.iter_mut().for_each(strip_positions),
        _ => {}
    }
}

#[test]
fn branches_and_coverage_see_the_same_arms() {
    let (new, old) = (
        fixtures().join("light.ideal"),
        fixtures().join("light-nested.ideal"),
    );
    let (new, old) = (new.to_str().unwrap(), old.to_str().unwrap());
    let branches = report(&["branches", new, "tick"]);
    assert_eq!(
        branches["branches"].as_array().unwrap().len(),
        3,
        "{branches}"
    );
    assert_eq!(branches, report(&["branches", old, "tick"]));
    let coverage = report(&["coverage", new]);
    assert!(
        coverage.to_string().contains("\"expectation\":\"matched\""),
        "{coverage}"
    );
    assert_eq!(coverage, report(&["coverage", old]));
}

#[test]
fn explain_reports_a_scope_exit_in_an_else_if_arm_as_in_the_nested_arm() {
    let directory = std::env::temp_dir().join(format!("idealis-else-if-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let [new, old] = ["else-if.ideal", "else-if-nested.ideal"].map(|file| {
        let text = std::fs::read_to_string(fixtures().join(file)).unwrap();
        assert!(text.contains("else { n = 0 }"), "{file}");
        let path = directory.join(file);
        std::fs::write(&path, text.replace("else { n = 0 }", "else { n = n + 2 }")).unwrap();
        path
    });
    let explained = report(&["explain", new.to_str().unwrap(), "--format", "json"]);
    assert_eq!(explained[0]["code"], "scope-exit", "{explained}");
    assert_eq!(explained[0]["value"], "4", "{explained}");
    assert_eq!(
        explained,
        report(&["explain", old.to_str().unwrap(), "--format", "json"])
    );
}
