// `fold(x: S, acc = init | e)` (#386). The reference evaluator runs it, the
// explicit checker reads one TLA+ definition per step, and rprob reads the
// last step written out, so agreement compares three evaluations.
use std::path::{Path, PathBuf};
use std::process::Command;

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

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
    let path = std::env::temp_dir().join(format!("fold-{name}-{}.{extension}", std::process::id()));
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

fn agree(path: &Path, question: &str, expected: &str) {
    for checker in CHECKERS {
        assert_eq!(
            answer(path, question, checker),
            expected,
            "{question}: {checker}"
        );
    }
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/fold/shop.ideal")
}

const SHOP: [(&str, &str); 7] = [
    ("BoughtWithinOffers", "holds"),
    ("PaysForWhatItBuys", "holds"),
    ("SpendsAll", "reachable"),
    ("LeavesTwo", "reachable"),
    ("BuysAllThree", "reachable"),
    ("SpendsAllOnThree", "unreachable"),
    ("Declarations", "holds"),
];

#[test]
fn a_visitor_buys_the_offers_in_order() {
    for (question, expected) in SHOP {
        agree(&fixture(), question, expected);
    }
}

#[test]
fn the_ir_carries_a_fold() {
    let (code, ir, stderr) = run(&["generate", fixture().to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let written: String = ir.split_whitespace().collect();
    let fold = "\"op\":\"fold\",\"var\":\"item\",\"acc\":\"left\"";
    assert!(written.contains(fold), "{ir}");
    let path = write("ir", "json", &ir);
    for (question, expected) in SHOP {
        assert_eq!(answer(&path, question, "rprob"), expected, "{question}");
    }
    std::fs::remove_file(path).unwrap();
}

/// A model of one state for each `k` in 0..2, with `rel n` fixed to 3.
fn closed(property: &str) -> String {
    format!(
        "model Steps {{
  enum Color = Red | Blue
  entity Slot = 1..3
  data Pair = {{ n: Int, c: Color }}
  sequence Colors = Color, max = 3
  rel n: one Int
  fact {{ n = 3 }}
  var k: one Int
  var colors: one Colors
  init {{ k = 0, colors = Colors[Red, Blue, Red] }}
  behavior up() {{ guard {{ k < 2 }} update {{ k = k + 1 }} }}
  invariant P {{ {property} }}
  scope Int = 0..3
}}\n"
    )
}

/// Every checker agrees that the property holds, and that its negation
/// does not, so neither answer comes from a value nobody computed.
fn holds(name: &str, property: &str) {
    let path = write(name, "ideal", &closed(property));
    agree(&path, "P", "holds");
    std::fs::write(&path, closed(&format!("not ({property})"))).unwrap();
    agree(&path, "P", "violated");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn elements_are_visited_from_the_first_to_the_last() {
    // Base 10 digits show the order.
    holds("range", "fold(i: 1..3, a = 0 | 10 * a + i) = 123");
    holds(
        "ends",
        "fold(i: k..n, a = 0 | 10 * a + i) = if { k = 0 } then 123 else if { k = 1 } then 123 else 23",
    );
    holds("sort", "fold(s: Slot, a = 0 | 10 * a + s) = 123");
    holds(
        "sequence",
        "fold(c: colors, a = 0 | 10 * a + (if { c = Red } then 1 else 2)) = 121",
    );
    holds("last", "fold(c: tail(colors), a = Blue | c) = Red");
}

#[test]
fn nothing_visited_leaves_the_first_value() {
    holds("downwards", "fold(i: 3..1, a = k | 9) = k");
    holds("empty", "fold(c: Colors[], a = Blue | c) = Blue");
}

#[test]
fn a_step_outside_the_scope_is_not_stored() {
    // -5 and 100 never reach a state, so only the last value counts.
    holds(
        "outside",
        "fold(i: 1..2, a = k - 5 | if { i = 1 } then 100 else a - 97) = n",
    );
}

#[test]
fn a_fold_reads_what_is_around_it() {
    holds(
        "nested",
        "fold(i: 1..2, a = k | fold(j: 1..i, b = a | b + j)) = k + 4",
    );
    holds(
        "bound",
        "all c: Color | fold(d: colors, a = 0 | if { d = c } then a + 1 else a) in {1, 2}",
    );
    holds(
        "record",
        "fold(d: colors, p = Pair { n: k - 1, c: Blue } | Pair { n: p.n + 2, c: d }).n = k + 5",
    );
}

#[test]
fn an_accumulator_may_outgrow_the_sequence_it_starts_from() {
    // Six elements, where a stored sequence of Colors has at most three.
    holds(
        "outgrow",
        "fold(c: fold(d: colors, s = colors | append(s, d)), a = 0 | a + 1) = 6",
    );
    holds(
        "length",
        "len(fold(d: colors, s = colors | append(s, d))) = 6",
    );
}

#[test]
fn only_the_value_a_fold_ends_with_can_leave_the_scope() {
    let source = |steps: &str| {
        closed("k <= 3").replace(
            "k = k + 1",
            &format!("k = fold(i: 1..{steps}, a = k | if {{ i = 1 }} then 9 else a - 8)"),
        )
    };
    let path = write("scope", "ideal", &source("2"));
    agree(&path, "Declarations", "holds");
    std::fs::write(&path, source("1")).unwrap();
    agree(&path, "Declarations", "unknown");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_transition_folds_over_either_state() {
    let source = closed("k <= 3").replace(
        "  scope",
        "  transition T on up {
    fold(i: 1..2, a = k | a + i) = after(fold(i: 1..2, a = k | a + i)) - 1
    fold(i: 1..2, a = before(k) | a + after(k)) = 3 * before(k) + 2
  }
  scope",
    );
    let path = write("transition", "ideal", &source);
    agree(&path, "T", "holds");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_long_fold_is_answered_or_refused_aloud() {
    // 32 steps, each reading the accumulator once.
    holds("long", "fold(i: 1..32, a = 0 | a + i) = 528");
    // Read three times a step, the text rprob would need grows as 3^32.
    let path = write(
        "branching",
        "ideal",
        &closed("fold(i: 1..32, a = k | if { a >= 3 } then a - 3 else a + i) <= 35"),
    );
    for checker in ["reference", "explicit"] {
        assert_eq!(answer(&path, "P", checker), "holds", "{checker}");
    }
    let refusal = answer(&path, "P", "rprob");
    assert!(
        refusal.contains("written out step by step exceeds"),
        "{refusal}"
    );
    // The end of the inner range is an accumulator above the scope. The
    // explicit checker cannot see how far it goes, and says that it stopped.
    std::fs::write(
        &path,
        closed("fold(i: 1..2, a = n | fold(j: 1..a + a, b = 0 | b + 1)) = 12"),
    )
    .unwrap();
    for checker in ["reference", "rprob"] {
        assert_eq!(answer(&path, "P", checker), "holds", "{checker}");
    }
    let stopped = answer(&path, "P", "explicit");
    assert!(stopped.starts_with("error: CHOOSE"), "{stopped}");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sat_names_the_fold_it_does_not_read_and_inductive_reads_it() {
    let path = write("sat", "ideal", &closed("fold(i: 1..2, a = 0 | a + i) = 3"));
    let refusal = answer(&path, "P", "sat");
    assert!(
        refusal.contains("fold(x: S, acc = init | e) has no Alloy lowering"),
        "{refusal}"
    );
    let (_, stdout, _) = run(&["inductive", path.to_str().unwrap()]);
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["invariants"][0]["answer"], "inductive", "{report}");
    // 0 + 1 + 2 is 3, not 4: the elements are visited once each.
    std::fs::write(&path, closed("fold(i: 1..2, a = 0 | a + i) = 4")).unwrap();
    let (_, stdout, _) = run(&["inductive", path.to_str().unwrap()]);
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(
        report["invariants"][0]["answer"], "not-inductive",
        "{report}"
    );
    std::fs::remove_file(path).unwrap();
}
