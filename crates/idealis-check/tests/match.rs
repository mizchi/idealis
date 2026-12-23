//! `match` (#396) over an enum and a variant, as a value, a condition and an
//! update, compared with the model that writes the conditionals out: the same
//! JSON IR, the same branches, and one answer from every checker.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/match")
        .join(name)
}

fn run(args: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        !stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.code(), stdout)
}

#[test]
fn the_ir_is_the_one_of_the_conditionals() {
    let ir = |name: &str| run(&["generate", fixture(name).to_str().unwrap(), "ir"]);
    let with_match = ir("orders.ideal");
    assert_eq!(with_match.0, Some(0));
    assert_eq!(with_match, ir("orders-expanded.ideal"));
}

#[test]
fn every_checker_gives_one_answer() {
    for checker in ["reference", "explicit", "rprob"] {
        let path = fixture("orders.ideal");
        let (code, stdout) = run(&[path.to_str().unwrap(), "--checker", checker]);
        assert_eq!(code, Some(0), "{checker}: {stdout}");
        let report: Value = serde_json::from_str(&stdout).unwrap();
        let answers: Vec<(&str, &str)> = report
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|entry| entry["answers"].as_array().unwrap())
            .map(|answer| {
                assert_eq!(answer["coverage"]["kind"], "complete", "{checker}");
                (
                    answer["question"].as_str().unwrap(),
                    answer["verdict"].as_str().unwrap(),
                )
            })
            .collect();
        for expected in [
            ("HeldInRange", "holds"),
            ("HeldLow", "violated"),
            ("StaffPaysNothing", "reachable"),
            ("PaidOnce", "holds"),
            ("Stops", "holds"),
        ] {
            assert!(answers.contains(&expected), "{checker}: {expected:?}");
        }
    }
}

/// Each arm but the last is a branch at its own line, and the answers are
/// those of the conditionals.
#[test]
fn the_arms_are_the_branches_of_the_conditionals() {
    let rows = |name: &str| {
        let (_, stdout) = run(&["branches", fixture(name).to_str().unwrap(), "step"]);
        let report: Value = serde_json::from_str(&stdout).unwrap();
        report["branches"].as_array().unwrap().clone()
    };
    let strip = |rows: &[Value]| -> Vec<Value> {
        rows.iter()
            .cloned()
            .map(|mut row| {
                row.as_object_mut().unwrap().remove("source");
                row
            })
            .collect()
    };
    let with_match = rows("orders.ideal");
    assert_eq!(strip(&with_match), strip(&rows("orders-expanded.ideal")));
    let source = std::fs::read_to_string(fixture("orders.ideal")).unwrap();
    let starts: Vec<&str> = with_match
        .iter()
        .map(|row| {
            let at = row["source"].as_str().unwrap();
            let line: usize = at.rsplit(':').nth(1).unwrap().parse().unwrap();
            source.lines().nth(line - 1).unwrap().trim()
        })
        .collect();
    assert_eq!(
        starts,
        [
            "Open => { order = Paid(price(plan)) }",
            "Paid(amount) => {",
            "if { desk.sent < 2 } then { sent[desk] = desk.sent + 1 }",
        ]
    );
}

#[test]
fn an_arm_may_be_expected_unreachable() {
    let directory = std::env::temp_dir().join(format!("idealis-match-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("model.ideal");
    std::fs::write(
        &path,
        "model M {
  enum E = A | B | C
  var e: one E
  init { e = A }
  behavior go() {
    update { e = match e { A => B B => A C => expect unreachable \"never C\" C } }
  }
}
",
    )
    .unwrap();
    let (code, stdout) = run(&["branches", path.to_str().unwrap(), "go"]);
    assert_eq!(code, Some(0));
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let last = &report["branches"][1]["else"];
    assert_eq!(last["verdict"], "unreachable");
    assert_eq!(last["reason"], "never C");
    std::fs::remove_dir_all(directory).unwrap();
}
