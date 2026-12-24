//! Rows of one relation that different parts of a step assign (#416): the
//! model is compared with the one that writes them in one update.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/includes/rows")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

/// A file of its own for each test and text.
fn write(test: &str, file: &str, text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idealis-rows-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    std::fs::write(&path, text).unwrap();
    path
}

fn run(path: &Path, before: &[&str], after: &[&str]) -> (String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(before)
        .arg(path)
        .args(after)
        .output()
        .unwrap();
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn json(path: &Path, before: &[&str], after: &[&str]) -> Value {
    let (stdout, stderr) = run(path, before, after);
    serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stderr}\n{stdout}"))
}

/// `question checker verdict depth`, without the checkers in `unsupported`.
fn answers(path: &Path, checker: &str) -> Vec<String> {
    let report = json(path, &[], &["--checker", checker]);
    let mut answers: Vec<String> = (report.as_array().unwrap().iter())
        .flat_map(|entry| entry["answers"].as_array().unwrap())
        .map(|answer| {
            let text = |key: &str| answer[key].as_str().unwrap();
            let depth = &answer["depth"];
            format!(
                "{} {} {} {depth}",
                text("question"),
                text("checker"),
                text("verdict")
            )
        })
        .collect();
    answers.sort();
    answers
}

#[test]
fn every_checker_reads_the_rows_of_a_step_as_those_of_one_update() {
    let store = write("agree", "store.ideal", &fixture("store.ideal"));
    let by_hand = write("agree", "by-hand.ideal", &fixture("by-hand.ideal"));
    let (store, by_hand) = std::thread::scope(|scope| {
        let store = scope.spawn(|| answers(&store, "all"));
        let by_hand = scope.spawn(|| answers(&by_hand, "all"));
        (store.join().unwrap(), by_hand.join().unwrap())
    });
    let shared: Vec<String> = (by_hand.into_iter())
        .filter(|answer| !answer.starts_with("CartFillsToo"))
        .collect();
    assert_eq!(store, shared);
    // Seven questions and the declarations, by four checkers.
    assert_eq!(store.len(), 32, "{store:#?}");
}

/// A step reads a row of the relation after all its rows have changed, as
/// the model that writes the new value again does (#421).
#[test]
fn every_checker_reads_a_row_after_the_step_changes_several() {
    let store = |last: &str| {
        format!(
            "model Store {{
  enum Place = Shelf | Cart | Bin
  var count: Place -> one Nat
  var last: one Nat
  init {{ count = Place -> 1, last = 0 }}
  behavior take(from: Place) {{ guard {{ from.count > 0 }} update {{ count[from] = from.count - 1 }} }}
  behavior put(to: Place) {{ guard {{ to.count < 2 }} update {{ count[to] = to.count + 1 }} }}
  behavior move(from: Place, to: Place) includes take(from), put(to) {{
    guard {{ from != to }}
    update {{ last = {last} }}
  }}
  not step take, put
  invariant Few {{ last <= 2 }}
  invariant Never {{ last != 2 }}
  scope Int = 0..2
}}\n"
        )
    };
    let read = write("read", "read.ideal", &store("to.(count')"));
    let by_hand = write("read", "by-hand.ideal", &store("to.count + 1"));
    let read = answers(&read, "all");
    assert_eq!(read, answers(&by_hand, "all"));
    // Two questions and the declarations, by four checkers.
    assert_eq!(read.len(), 12, "{read:#?}");
    assert!(
        read.contains(&"Few rprob holds null".to_owned()),
        "{read:#?}"
    );
}

#[test]
fn a_config_and_the_ir_keep_the_rows() {
    let source = fixture("store.ideal");
    let model = idealis_model::parse(&source).unwrap();
    let ir = idealis_check::ir::to_ir(&model).unwrap();
    let text = serde_json::to_string(&ir).unwrap();
    let (back, _) = idealis_check::ir::parse(&text).unwrap();
    assert_eq!(idealis_check::ir::to_ir(&back).unwrap(), ir);
    let configured = idealis_model::parse(
        &source.replace("  scope Int = 0..2", "  config small { scope Int = 0..2 }"),
    )
    .unwrap();
    let small = configured.configured("small").unwrap();
    assert_eq!(idealis_check::ir::to_ir(&small).unwrap(), ir);
    // The two updates of `move` are the assignment of both rows.
    let by_hand = idealis_model::parse(&fixture("by-hand.ideal")).unwrap();
    let assigned = |model: &idealis_model::Model, name: &str| {
        let action = model.actions.iter().find(|one| one.name == name).unwrap();
        let mut assigned = action.assignments.clone();
        assigned.sort_by(|a, b| a.0.cmp(&b.0));
        format!("{assigned:?}")
    };
    for name in ["move", "restock_ask", "restock_take"] {
        assert_eq!(assigned(&model, name), assigned(&by_hand, name), "{name}");
    }
}

#[test]
fn keys_that_meet_with_different_values_break_the_declaration() {
    let verdict = |file: &str, source: &str| -> Vec<String> {
        let path = write("meet", file, source);
        let report = json(
            &path,
            &[],
            &["--checker", "all", "--question", "Declarations"],
        );
        let answers = report[0]["answers"].as_array().unwrap();
        assert_eq!(answers.len(), 4, "{report:#}");
        (answers.iter())
            .map(|answer| answer["verdict"].as_str().unwrap().to_owned())
            .collect()
    };
    let store = |behaviors: &str| {
        format!(
            "model Store {{
  enum Place = Shelf | Cart
  var count: Place -> one Nat
  init {{ count = Place -> 1 }}
  behavior take(from: Place) {{ guard {{ from.count > 0 }} update {{ count[from] = from.count - 1 }} }}
  behavior put(to: Place) {{ guard {{ to.count < 2 }} update {{ count[to] = to.count + 1 }} }}
  {behaviors}
  scope Int = 0..2
}}\n"
        )
    };
    let one = store("behavior move(from: Place, to: Place) includes take(from), put(to) { }");
    assert_eq!(verdict("one.ideal", &one), ["violated"; 4]);
    // A row under a condition that holds is no less a row.
    let two = store(
        "behavior spill(from: Place) includes put(Cart) { update { if { from.count = 1 } then { count[from] = 0 } } }",
    );
    assert_eq!(verdict("two.ideal", &two), ["violated"; 4]);
    // One value for the key, though two behaviors assign it.
    let same = store("behavior both(a: Place, b: Place) includes take(a), take(b) { }");
    assert_eq!(verdict("same.ideal", &same), ["holds"; 4]);
}

/// The place in the source, the verdicts of the two arms, and the kind.
fn branches(report: &Value, action: &str) -> Vec<(String, String, String, bool)> {
    let actions = report["actions"].as_array().unwrap();
    let action = actions.iter().find(|one| one["name"] == action).unwrap();
    (action["branches"].as_array().unwrap().iter())
        .map(|branch| {
            let source = branch["source"].as_str().unwrap();
            let arm = |arm: &str| branch[arm]["verdict"].as_str().unwrap().to_owned();
            (
                source.rsplit_once(".ideal:").unwrap().1.to_owned(),
                arm("then"),
                arm("else"),
                branch["kind"] == "value",
            )
        })
        .collect()
}

#[test]
fn coverage_reports_each_conditional_of_the_source_once() {
    let source = "model Store {
  enum Place = Shelf | Cart | Bin
  var count: Place -> one Nat
  var open: one Bool
  init { count = Place -> 1, open = true }
  behavior spill(p: Place) {
    guard { p != Bin }
    update {
      let less = if { p.count > 1 } then 1 else 0
      if { p.count > 0 }
      then { count[p] = less }
      else { if { open = true } then { count[p] = 2 } }
    }
  }
  behavior twice(a: Place, b: Place) includes spill(a), spill(b) {
    guard { a != b }
    update { count[Bin] = if { Bin.count > 0 } then 0 else 1 }
  }
  behavior shut() {
    guard { open = true, Bin.count = 0 }
    update {
      if { Cart.count = 5 } then { count[Cart] = 0 }
      count[Shelf] = 1, open = false
    }
  }
  // The conditional between two arms that change no row is one as well.
  behavior sort(a: Place) {
    guard { a != Bin }
    update {
      match a { Cart => { count[a] = 0 } Shelf => { } Bin => { } }
      count[Bin] = 1
    }
  }
  scope Int = 0..5
}
";
    let path = write("coverage", "store.ideal", source);
    let report = json(&path, &["coverage"], &[]);
    let reached = |at: &str, then: &str, or: &str, value: bool| {
        (at.to_owned(), then.to_owned(), or.to_owned(), value)
    };
    let (yes, no) = ("reachable", "unreachable");
    assert_eq!(
        branches(&report, "twice"),
        [
            // The binding, the `if`, the one in its `else`, and the value.
            reached("9:18", yes, yes, true),
            reached("10:7", yes, yes, false),
            reached("12:14", yes, yes, false),
            reached("17:27", yes, yes, true),
        ]
    );
    assert_eq!(branches(&report, "shut"), [reached("22:7", no, yes, false)]);
    assert_eq!(
        branches(&report, "sort"),
        [
            reached("30:17", yes, yes, false),
            reached("30:42", yes, no, false)
        ]
    );
    // With the IR, the branch map says where they are.
    let (map, _) = run(&path, &["generate"], &["branch-map"]);
    let (ir, _) = run(&path, &["generate"], &["ir"]);
    let map = write("coverage", "map.json", &map);
    let ir = write("coverage", "store.json", &ir);
    let again = json(&ir, &["coverage"], &["--branch-map", map.to_str().unwrap()]);
    for action in ["twice", "shut", "sort"] {
        assert_eq!(branches(&again, action), branches(&report, action));
    }
    let wire: Value = serde_json::from_str(&std::fs::read_to_string(&map).unwrap()).unwrap();
    assert_eq!(wire["version"], 5);
}

#[test]
fn only_the_behaviors_of_a_component_write_its_rows() {
    let source = "enum Place = Shelf | Cart
export model Store {
  var count: Place -> one Nat
  init { count = Place -> 1 }
  export behavior take(from: Place) { guard { from.count > 0 } update { count[from] = from.count - 1 } }
  export behavior put(to: Place) { guard { to.count < 2 } update { count[to] = to.count + 1 } }
}
model Root {
  instance m = Store steps none
  var moved: one Bool
  init { moved = false }
  BEHAVIOR
  invariant Small { all p: Place | p.(m.count) <= 2 }
  scope Int = 0..2
}
";
    let check = |file: &str, behavior: &str| {
        let path = write("owner", file, &source.replace("BEHAVIOR", behavior));
        run(&path, &[], &["--checker", "reference"])
    };
    let (_, stderr) = check(
        "both.ideal",
        "behavior move() includes m.take(Shelf), m.put(Cart) { update { moved = true } }",
    );
    assert_eq!(stderr, "");
    for (file, behavior) in [
        (
            "own.ideal",
            "behavior move() includes m.take(Shelf) { update { m.count[Cart] = Cart.(m.count) + 1 } }",
        ),
        (
            "alternative.ideal",
            "behavior move() {
    when { moved = false } includes m.take(Shelf) { update { m.count[Cart] = 2 } }
    or when { moved = true } includes m.put(Shelf)
  }",
        ),
    ] {
        let (_, stderr) = check(file, behavior);
        assert!(stderr.contains("cannot write m_count"), "{stderr}");
    }
}

#[test]
fn a_mutant_drops_each_row_of_a_step_and_all_of_them() {
    let model = idealis_model::parse(&fixture("store.ideal")).unwrap();
    let dropped: Vec<String> = (idealis_check::mutate::mutants(&model).into_iter())
        .map(|(id, _)| id)
        .filter(|id| id.starts_with("update-drop:"))
        .collect();
    assert_eq!(
        dropped,
        [
            "update-drop:move.count",
            "update-drop:move.count#0",
            "update-drop:move.count#1",
            "update-drop:trash.count",
            "update-drop:trash.count#0",
            "update-drop:trash.count#1",
            "update-drop:restock_ask.asked",
            "update-drop:restock_ask.count",
            "update-drop:restock_ask.count#0",
            "update-drop:restock_ask.count#1",
            "update-drop:restock_take.count",
            "update-drop:restock_take.count#0",
            "update-drop:restock_take.count#1",
        ]
    );
}

/// Three slots, of which `fill` writes two.
fn slots(relation: &str, behaviors: &str) -> String {
    format!(
        "model Slots {{
  entity Slot = 1..3
  var held: Slot -> {relation} Nat
  var last: one Nat
  init {{ held = Slot -> 0, last = 0 }}
  {behaviors}
  reachable Two {{ all s: 1..2 | 2 in s.held }}
  invariant Third {{ 0 in 3.held }}
  scope Int = 0..4
}}\n"
    )
}

/// The integers of a range sort are keys, so two of them are not added
/// (#430): `held[1] = … held[2] = …` left the rows of 1 and 2, and removed
/// the row of 3.
#[test]
fn two_rows_with_the_keys_of_a_range_sort_replace_both() {
    let by_hand =
        "behavior fill() { update { held = withoutKeys(held, {1, 2}) + 1 -> 2 + 2 -> 2 } }";
    for relation in ["one", "lone"] {
        let expected = answers(
            &write("range", "by-hand.ideal", &slots(relation, by_hand)),
            "all",
        );
        assert_eq!(
            expected
                .iter()
                .filter(|answer| answer.contains("reference"))
                .collect::<Vec<_>>(),
            [
                "Declarations reference holds null",
                "Third reference holds null",
                "Two reference reachable 1",
            ]
        );
        for (name, behaviors) in [
            (
                "literals",
                "behavior fill() { update { held[1] = 2 held[2] = 2 } }",
            ),
            (
                "computed",
                "behavior fill(s: Slot) { guard { s = 1 } update { held[s] = 2 held[s + 1] = 2 } }",
            ),
            (
                "arguments",
                "behavior fill(a: Slot, b: Slot) { guard { a = 2, b = 1 } update { held[a] = 2 held[b] = 2 } }",
            ),
            (
                "arm",
                "behavior fill() { update { if { last = 0 } then { held[1] = 2 held[2] = 2 } else { held[1] = 2 } } }",
            ),
            (
                "arms",
                "behavior fill() { update { held[1] = 2 if { last = 0 } then { held[2] = 2 } } }",
            ),
            (
                "included",
                "behavior first() { update { held[1] = 2 } }
  behavior fill() includes first() { update { held[2] = 2 } }
  not step first",
            ),
        ] {
            let source = slots(relation, behaviors);
            let path = write("range", &format!("{name}-{relation}.ideal"), &source);
            // `rprob` does not take a computed key.
            let found = answers(&path, "all");
            let answered: Vec<_> = (expected.iter())
                .filter(|answer| name != "computed" || !answer.contains(" rprob "))
                .cloned()
                .collect();
            assert_eq!(found, answered, "{name} {relation}");
        }
    }
}

/// The IR is checked again when it is read, so the keys must not turn into a
/// sum there either, also those that `includes` puts together.
#[test]
fn the_ir_keeps_the_keys_of_a_range_sort_apart() {
    let one = "behavior fill() { update { held[1] = 2 held[2] = 2 held[3] = 0 } }";
    let included = "behavior first() { update { held[1] = 2 held[3] = 0 } }
  behavior fill() includes first() { update { held[2] = 2 } }
  not step first";
    for (behaviors, rows) in [(one, 3), (included, 3)] {
        let model = idealis_model::parse(&slots("one", behaviors)).unwrap();
        let ir = idealis_check::ir::to_ir(&model).unwrap();
        let text = serde_json::to_string(&ir).unwrap();
        let (back, _) = idealis_check::ir::parse(&text).unwrap();
        assert_eq!(idealis_check::ir::to_ir(&back).unwrap(), ir, "{behaviors}");
        let dropped = (idealis_check::mutate::mutants(&back).into_iter())
            .filter(|(id, _)| id.starts_with("update-drop:fill.held#"))
            .count();
        assert_eq!(dropped, rows, "{behaviors}");
    }
}
