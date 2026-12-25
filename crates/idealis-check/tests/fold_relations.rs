// `fold` with a relation or a set for its accumulator (#440). The answers are
// compared between the checkers, and with the same steps written by hand.
use std::path::{Path, PathBuf};
use std::process::Command;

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

fn write(name: &str, extension: &str, source: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "fold-relations-{name}-{}.{extension}",
        std::process::id()
    ));
    std::fs::write(&path, source).unwrap();
    path
}

/// What one checker says of a question, or why it does not answer.
fn answer(path: &Path, question: &str, checker: &str) -> String {
    let (_, stdout, stderr) = run(&[
        path.to_str().unwrap(),
        "--checker",
        checker,
        "--question",
        question,
    ]);
    let Ok(report) = serde_json::from_str::<serde_json::Value>(&stdout) else {
        return stderr.trim().to_owned();
    };
    let answer = &report[0]["answers"][0];
    match answer["verdict"].as_str().unwrap() {
        "error" => format!("error: {}", answer["detail"].as_str().unwrap_or_default()),
        verdict => verdict.to_owned(),
    }
}

fn agree(path: &Path, question: &str, expected: &str, checkers: &[&str]) {
    for checker in checkers {
        assert_eq!(
            answer(path, question, checker),
            expected,
            "{question}: {checker}"
        );
    }
}

const ALL: [&str; 3] = ["reference", "explicit", "rprob"];

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/fold/battle.ideal")
}

const BATTLE: [(&str, &str); 6] = [
    ("NobodyHeals", "holds"),
    ("ReachIsWithinSteps", "holds"),
    ("OnlyCSurvives", "reachable"),
    ("OnlyBSurvives", "reachable"),
    ("EverybodyFalls", "unreachable"),
    ("Declarations", "holds"),
];

#[test]
fn those_who_fell_do_not_attack() {
    for (question, expected) in BATTLE {
        agree(&fixture(), question, expected, &["reference", "explicit"]);
    }
}

#[test]
fn the_ir_carries_the_type_of_a_relation() {
    let (code, ir, stderr) = run(&["generate", fixture().to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let written: String = ir.split_whitespace().collect();
    for part in [
        "\"op\":\"fold\",\"var\":\"u\",\"acc\":\"h\",\"shape\":{",
        "\"acc\":\"s\",\"shape\":{",
    ] {
        assert!(written.contains(part), "{part}: {ir}");
    }
    let path = write("ir", "json", &ir);
    for (question, expected) in BATTLE {
        assert_eq!(answer(&path, question, "explicit"), expected, "{question}");
    }
    std::fs::remove_file(path).unwrap();
}

/// A model of one state for each `k` in 0..2.
fn closed(property: &str) -> String {
    format!(
        "model Steps {{
  enum Unit = A | B | C
  enum Item = Sword | Potion
  entity Slot = 1..3
  data Pos = {{ x: Slot, y: Slot }}
  sequence Order = Unit, max = 4
  derive hit(h: Unit -> one Int, u: Unit) = h ++ u -> max({{0, u.h - 1}})
  derive hits(h: Unit -> one Int, u: Unit) = fold(i: 1..2, g = h | hit(g, u))
  rel target: Unit -> one Unit
  rel friends: Unit -> set Unit
  fact {{ target = A -> B + B -> C + C -> A, friends = A -> B + B -> C }}
  var k: one Int
  var hp: Unit -> one Int
  var held: Unit -> lone Item
  var order: one Order
  init {{ k = 0, hp = A -> 1 + B -> 2 + C -> 3, held = A -> Sword, order = Order[A, B, C, A] }}
  behavior up() {{ guard {{ k < 2 }} update {{ k = k + 1 }} }}
  invariant P {{ {property} }}
  scope Int = 0..3
}}\n"
    )
}

/// The checkers agree that the property holds, and that its negation does
/// not, so neither answer comes from a value nobody computed.
fn holds(name: &str, property: &str, checkers: &[&str]) {
    let path = write(name, "ideal", &closed(property));
    agree(&path, "P", "holds", checkers);
    std::fs::write(&path, closed(&format!("not ({property})"))).unwrap();
    agree(&path, "P", "violated", checkers);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_step_reads_the_rows_of_the_steps_before_it() {
    // A hits B, B hits C, C hits A, and A has fallen: 0, 1, 2.
    let round = "fold(u: order, h = hp | if { u.h > 0 } then hit(h, u.target) else h)";
    holds(
        "round",
        &format!("{round} = A -> 0 + B -> 1 + C -> 2"),
        &["reference", "explicit"],
    );
    holds(
        "row",
        &format!("B.({round}) = 1"),
        &["reference", "explicit"],
    );
    // The order of the elements, not of the sort.
    holds(
        "order",
        "C.(fold(u: Order[B, C, A], h = hp | h ++ C -> (10 * C.h + u.hp))) = 3231",
        &ALL,
    );
    holds(
        "whole",
        "all v: Unit | v.(fold(i: 1..k, h = hp | map(u: Unit | u.h + i))) = v.hp + (if { k = 0 } then 0 else if { k = 1 } then 1 else 3)",
        &ALL,
    );
}

#[test]
fn a_relation_loses_and_gains_rows() {
    holds(
        "lone",
        "fold(u: Order[B, A], h = held | withoutKeys(h, A) ++ u -> Potion) = A -> Potion + B -> Potion",
        &["reference", "explicit"],
    );
    holds(
        "keys",
        "keys(fold(u: Order[B, A], h = held | if { some u.h } then withoutKeys(h, u) else h ++ u -> Potion)) = B",
        &["reference", "explicit"],
    );
    holds(
        "set",
        "A.(fold(i: 1..2, r: Unit -> set Unit = friends | r + r.friends)) = {B, C}",
        &["reference", "explicit"],
    );
}

#[test]
fn a_set_grows_step_by_step() {
    holds(
        "spread",
        "fold(i: 1..k, s: set Unit = {A} | s + s.friends) = if { k = 0 } then {A} else if { k = 1 } then {A, B} else {A, B, C}",
        &["reference", "explicit"],
    );
    holds(
        "positions",
        "#fold(i: 1..k, s: set Pos = {Pos { x: 1, y: 1 }} | s + select(p: Pos | some q: s | (p.x = q.x and p.y = q.y + 1) or (p.y = q.y and p.x = q.x + 1))) = if { k = 0 } then 1 else if { k = 1 } then 3 else 6",
        &["reference", "explicit"],
    );
    holds(
        "integers",
        "fold(i: 1..3, s: set Int = {} | union(s, #s * 10 + i)) = {1, 12, 23}",
        &["reference", "explicit"],
    );
}

#[test]
fn folds_and_derives_nest() {
    holds(
        "inner",
        "fold(u: order, h = hp | fold(i: 1..2, g = h | hit(g, u))) = Unit -> 0 ++ C -> 1",
        &["reference", "explicit"],
    );
    holds(
        "derive",
        "fold(u: order, g = hp | hits(g, u)) = Unit -> 0 ++ C -> 1",
        &["reference", "explicit"],
    );
    holds(
        "value",
        "fold(i: 1..2, n = 0 | n + A.(fold(u: order, h = hp | h ++ u -> (u.h + i)))) = 8",
        &["reference", "explicit"],
    );
}

#[test]
fn only_the_relation_a_fold_ends_with_can_leave_the_scope() {
    let source = |steps: &str| {
        closed("k <= 3").replace(
            "k = k + 1",
            &format!(
                "k = k + 1, hp = fold(i: 1..{steps}, h = hp | map(u: Unit | if {{ i = 1 }} then 9 else u.h - 8))"
            ),
        )
    };
    let path = write("scope", "ideal", &source("2"));
    agree(&path, "Declarations", "holds", &ALL);
    std::fs::write(&path, source("1")).unwrap();
    agree(&path, "Declarations", "unknown", &["reference", "explicit"]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_transition_folds_a_relation_of_either_state() {
    let source = closed("k <= 3")
        .replace(
            "k = k + 1",
            "k = k + 1, hp = fold(u: Order[A], h = hp | h ++ u -> 0)",
        )
        .replace(
            "  scope",
            "  transition T on up {
    C.(fold(i: 1..2, h = after(hp) | h ++ C -> (C.h - A.before(hp)))) <= 3
    after(fold(i: 1..1, h = hp | h ++ B -> A.h)) = after(hp) ++ B -> 0
  }
  scope",
        );
    let path = write("transition", "ideal", &source);
    agree(&path, "T", "holds", &["reference", "explicit"]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_model_without_integers_folds_values_and_relations() {
    // A sort of atoms has no integer to bound.
    let source = "model Bag {
  enum Unit = A | B
  enum Item = Sword | Potion
  sequence Order = Unit, max = 2
  var last: one Unit
  var held: Unit -> lone Item
  init { last = A, held = A -> Sword }
  behavior step() {
    update {
      last = fold(u: Order[A, B], l = last | if { l = u } then l else B)
      held = fold(u: Order[A, B], h = held | if { some u.h } then withoutKeys(h, u) else h ++ u -> Potion)
    }
  }
  invariant P { last = A implies held = A -> Sword }
  reachable Swapped { held = B -> Potion, last = B }
}
";
    let path = write("atoms", "ideal", source);
    agree(&path, "P", "holds", &["reference", "explicit"]);
    agree(&path, "Swapped", "reachable", &["reference", "explicit"]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn the_other_checkers_name_what_they_do_not_read() {
    let path = write(
        "refused",
        "ideal",
        &closed("A.(fold(i: 1..2, h = hp | hit(h, A))) = 0"),
    );
    let refusal = answer(&path, "P", "sat");
    assert!(
        refusal.contains("fold(x: S, acc = init | e) has no Alloy lowering"),
        "{refusal}"
    );
    let (_, stdout, _) = run(&["inductive", path.to_str().unwrap()]);
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let invariant = &report["invariants"][0];
    assert_eq!(invariant["answer"], "unsupported", "{report}");
    assert!(
        report
            .to_string()
            .contains("a fold that carries a relation or a set"),
        "{report}"
    );
    std::fs::remove_file(path).unwrap();
}
