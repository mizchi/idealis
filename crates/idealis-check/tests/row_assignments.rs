//! Two row assignments to one relation in a step (plan 0172, the user's
//! decision): `owner[x] = a, owner[y] = b` replaces both rows. For a
//! relation with `one` or `lone` on its right, keys that meet with
//! different values leave two rows, which `Declarations` reports; equal
//! values agree. A `set` relation still takes one assignment, since its
//! rows would merge without notice.

use std::process::Command;

fn source(update: &str, shape: &str) -> String {
    format!(
        "model Desk {{
  enum Ticket = T1 | T2
  enum Agent = A1 | A2
  var owner: Ticket -> {shape} Agent
  init {{ no owner }}
  behavior assign(x: Ticket, y: Ticket) {{
    update {{ {update} }}
  }}
  scope steps = 2
}}
"
    )
}

fn declarations(source: &str) -> Vec<String> {
    let path = std::env::temp_dir().join(format!(
        "idealis-row-assignments-{}-{}.ideal",
        std::process::id(),
        source.len()
    ));
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg(&path)
        .args(["--checker", "all", "--question", "Declarations"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let answers: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|_| panic!("{}\n{stdout}", String::from_utf8_lossy(&output.stderr)));
    answers[0]["answers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|answer| answer["verdict"] != "unsupported")
        .map(|answer| answer["verdict"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn two_rows_are_one_assignment_of_both() {
    let parse = |update: &str| {
        let model = idealis_model::parse(&source(update, "lone")).unwrap();
        idealis_check::ir::to_ir(&model).unwrap()
    };
    assert_eq!(
        parse("owner[x] = A1, owner[y] = A2"),
        parse("owner = withoutKeys(owner, x + y) + x -> A1 + y -> A2")
    );
}

#[test]
fn keys_that_meet_with_different_values_break_the_declaration() {
    let verdicts = declarations(&source("owner[x] = A1, owner[y] = A2", "lone"));
    assert!(!verdicts.is_empty());
    assert!(verdicts.iter().all(|v| v == "violated"), "{verdicts:?}");
    let verdicts = declarations(&source("owner[x] = A1, owner[y] = A1", "lone"));
    assert!(!verdicts.is_empty());
    assert!(verdicts.iter().all(|v| v == "holds"), "{verdicts:?}");
}

#[test]
fn a_set_relation_still_takes_one_assignment() {
    let error = idealis_model::parse(&source("owner[x] = A1, owner[y] = A2", "set"))
        .unwrap_err()
        .message;
    assert!(error.contains("owner assigned twice"), "{error}");
}

#[test]
fn a_conditional_in_each_row_stays_its_own_branch() {
    let text = source(
        "owner[x] = if { x = x } then A1 else A2, owner[y] = if { y = T1 } then A1 else A2",
        "lone",
    )
    .replace(
        "behavior assign(x: Ticket, y: Ticket) {\n",
        "behavior assign(x: Ticket, y: Ticket) {\n    guard { x != y }\n",
    );
    let path =
        std::env::temp_dir().join(format!("idealis-row-branches-{}.ideal", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(["coverage", path.to_str().unwrap()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|_| panic!("{}\n{stdout}", String::from_utf8_lossy(&output.stderr)));
    let branches: Vec<(String, String)> = report["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == "assign")
        .unwrap()["branches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|branch| {
            (
                branch["then"]["verdict"].as_str().unwrap().to_owned(),
                branch["else"]["verdict"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let pair = |then: &str, otherwise: &str| (then.to_owned(), otherwise.to_owned());
    assert_eq!(
        branches,
        vec![
            pair("reachable", "unreachable"),
            pair("reachable", "reachable")
        ]
    );
}
