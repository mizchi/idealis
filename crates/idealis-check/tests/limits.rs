//! The sizes that `--limit` changes: a refusal names the argument that allows
//! the model, and the checkers agree on the larger model.
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

fn write(name: &str, source: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("limits-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("model.ideal");
    std::fs::write(&path, source).unwrap();
    path
}

fn run(arguments: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(arguments)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

/// Each question's verdict by `checker`.
fn verdicts(path: &str, checker: &str, more: &[&str]) -> BTreeMap<String, String> {
    let arguments = [&[path, "--checker", checker], more].concat();
    let (_, stdout, stderr) = run(&arguments);
    let reports: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|error| panic!("{checker}: {error}\n{stderr}"));
    (reports.as_array().unwrap().iter())
        .map(|report| {
            let answer = &report["answers"][0];
            let text = |value: &Value| value.as_str().unwrap().to_owned();
            (text(&report["question"]), text(&answer["verdict"]))
        })
        .collect()
}

/// Refused with `refusal`, which ends with the limit that allows the model:
/// with it, every checker of `checkers` returns `expected`.
fn raised(
    name: &str,
    source: &str,
    refusal: &str,
    limit: &str,
    checkers: &[&str],
    expected: &[(&str, &str)],
) {
    let path = write(name, source);
    let path = path.to_str().unwrap();
    for checker in checkers {
        let (code, _, stderr) = run(&[path, "--checker", checker]);
        assert_eq!(code, Some(2), "{name}, {checker}: {stderr}");
        assert!(stderr.contains(refusal), "{name}, {checker}: {stderr}");
        assert!(
            stderr.contains(&format!("--limit {limit} allows it")),
            "{name}, {checker}: {stderr}"
        );
        let states = ["--limit", limit, "--max-states", "3000000"];
        let found = verdicts(path, checker, &states);
        for (question, verdict) in expected {
            assert_eq!(found[*question], *verdict, "{name}, {checker}: {question}");
        }
    }
}

const ALL: &[&str] = &["reference", "explicit", "rprob"];

#[test]
fn a_longer_sequence_is_allowed() {
    let source = "model Line {
  enum Kind = mark
  sequence Queue = Kind, max = 40
  scope Int = 0..40
  var queue: one Queue
  init { queue = Queue[] }
  behavior push() {
    guard { len(queue) < 40 }
    update { queue = append(queue, mark) }
  }
  behavior shift() {
    guard { len(queue) = 40 }
    update { queue = take(queue, 35) }
  }
  invariant Fits { len(queue) <= 40 }
  invariant Short { len(queue) < 40 }
  reachable Last { some at(queue, 39) }
}
";
    raised(
        "sequence",
        source,
        "3:32: Syntax: size 40 outside 1..=32",
        "sequence=40",
        ALL,
        &[
            ("Fits", "holds"),
            ("Short", "violated"),
            ("Last", "reachable"),
            ("Declarations", "holds"),
        ],
    );
}

/// The elements of a long sequence stay apart, and in their order.
#[test]
fn a_long_sequence_keeps_its_elements_in_order() {
    let path = write(
        "order",
        "model Line {
  enum Kind = long | short
  sequence Queue = Kind, max = 24
  scope Int = 0..24
  var queue: one Queue
  init { queue = Queue[] }
  behavior push() {
    guard { len(queue) < 24, not short in elements(queue) }
    update { queue = append(queue, long) }
  }
  behavior shift() {
    guard { len(queue) = 24, at(queue, 0) = long }
    update { queue = append(tail(queue), short) }
  }
  behavior drop() {
    guard { at(queue, 11) = short }
    update { queue = removeAt(queue, 11) }
  }
  invariant Sorted { all i: 0..22 | at(queue, i) = short implies at(queue, i + 1) != long }
  reachable Mixed { len(queue) = 24, at(queue, 22) = long, at(queue, 23) = short }
  reachable Dropped { len(queue) = 23, at(queue, 10) = long, at(queue, 11) = short }
}
",
    );
    let path = path.to_str().unwrap();
    let expected: BTreeMap<String, String> = [
        ("Sorted", "holds"),
        ("Mixed", "reachable"),
        ("Dropped", "reachable"),
        ("Declarations", "holds"),
    ]
    .map(|(question, verdict)| (question.to_owned(), verdict.to_owned()))
    .into();
    for checker in ["reference", "rprob"] {
        assert_eq!(verdicts(path, checker, &[]), expected, "{checker}");
    }
}

#[test]
fn more_atoms_and_integers_are_allowed() {
    let crowd = "model Crowd {
  entity Person
  var inside: set Person
  init { no inside }
  behavior enter(p: Person) { update { inside = inside + p } }
  invariant Below { #inside < 9 }
  reachable Eight { #inside = 8 }
  scope Person = 9
}
";
    let expected = [("Below", "violated"), ("Eight", "reachable")];
    let refusal = "8:18: Syntax: size 9 outside 1..=7";
    raised("entity", crowd, refusal, "entity=9", ALL, &expected);
    let wide = "model Wide {
  entity Coin = 0..99999
  scope Int = 0..99999
  var coins: one Coin
  init { coins = 99990 }
  behavior earn() {
    guard { coins < 99999 }
    update { coins = coins + 1 }
  }
  invariant Below { coins < 99999 }
}
";
    let refusal = "Int = 0..99999: at most one range of at most 65536 integers";
    let limit = "integers=100000";
    raised(
        "integers",
        wide,
        refusal,
        limit,
        ALL,
        &[("Below", "violated")],
    );
}

#[test]
fn a_longer_fold_is_allowed() {
    let source = "model Sum {
  entity Slot = 0..39
  entity Hp = 0..1
  scope Int = 0..40
  var hp: Slot -> one Hp
  init { hp = Slot -> 1 }
  behavior hit(s: Slot) {
    guard { s = 7 }
    update { hp[s] = 0 }
  }
  derive counted = fold(s: 0..39, a = 0 | a + s.hp)
  invariant Untouched { counted = 40 }
  invariant Counted { counted >= 39 }
}
";
    raised(
        "fold",
        source,
        "fold may visit more than 32 elements",
        "fold=40",
        ALL,
        &[("Untouched", "violated"), ("Counted", "holds")],
    );
}

#[test]
fn first_values_of_more_pairs_are_allowed() {
    let source = "model Free {
  enum Row = R0 | R1 | R2
  enum Column = C0 | C1 | C2 | C3 | C4 | C5 | C6
  var open: Row -> set Column
  init { #open < 2 }
  behavior close(r: Row, c: Column) { update { open = open - (r -> c) } }
  invariant Few { #open < 2 }
  reachable One { open = R1 -> C3 }
}
";
    raised(
        "pairs",
        source,
        "open has 21 possible tuples, more than 20, and init does not give its value",
        "pairs=21",
        &["rprob"],
        &[("Few", "holds"), ("One", "reachable")],
    );
}

#[test]
fn the_other_limits_name_their_argument() {
    let source = "model Stock {
  enum Item = A | B | C | D | E
  sequence Pair = Item, max = 2
  scope Int = 0..2
  var held: one Pair
  init { held = Pair[] }
  behavior take(p: Pair) { update { held = p } }
  invariant Fits { all i: Item, j: Item, k: Item, l: Item | i = j and k = l implies len(held) <= 2 }
}
";
    let path = write("small", source);
    let path = path.to_str().unwrap();
    let listed = write(
        "listed",
        &source.replace("  var held", "  rel known: set Pair\n  var held"),
    );
    let listed = listed.to_str().unwrap();
    let (code, _, stderr) = run(&[listed, "--checker", "reference", "--limit", "values=30"]);
    assert_eq!(code, Some(2), "{stderr}");
    // 31 values of 3 nodes each.
    let refusal = "known exceeds the value materialization limit; --limit values=93 allows it";
    assert!(stderr.contains(refusal), "{stderr}");
    for (checker, limit, refusal) in [
        (
            "explicit",
            "values=30",
            "exceeds the TLA+ value materialization limit; --limit values=",
        ),
        (
            "reference",
            "tests=100",
            "conditions per evaluation, more than 100; --limit tests=",
        ),
        (
            "rprob",
            "lowering=50",
            "exceeds the lowering limit; a larger --limit lowering, such as lowering=200,",
        ),
        (
            "rprob",
            "nodes=10",
            "a declaration with more than 10 nodes; a larger --limit nodes, such as nodes=40,",
        ),
    ] {
        let (code, _, stderr) = run(&[path, "--checker", checker, "--limit", limit]);
        assert_eq!(code, Some(2), "{limit}: {stderr}");
        assert!(stderr.contains(refusal), "{limit}: {stderr}");
    }
    let (code, _, stderr) = run(&[
        path,
        "--limit",
        "values=1000,tests=10000",
        "--limit",
        "nodes=99",
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    let (code, _, stderr) = run(&[
        "dead-code",
        path,
        "--instances",
        "take",
        "--limit",
        "instances=9",
    ]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains(
            "exceeds the 9 instance limit; a larger --limit instances, such as instances=36,"
        ),
        "{stderr}"
    );
}

#[test]
fn an_unknown_or_impossible_limit_is_an_error() {
    let path = write("plain", "model M { var x: one Bool init { x = true } }\n");
    let path = path.to_str().unwrap();
    for (limit, refusal) in [
        (
            "depth=3",
            "--limit depth: no such limit; one of sequence, entity,",
        ),
        ("sequence=0", "--limit sequence=0: outside 1..=256"),
        ("sequence=1000", "--limit sequence=1000: outside 1..=256"),
        ("sequence", "--limit sequence: write NAME=NUMBER"),
    ] {
        let (code, _, stderr) = run(&[path, "--limit", limit]);
        assert_eq!(code, Some(2), "{limit}: {stderr}");
        assert!(stderr.contains(refusal), "{limit}: {stderr}");
    }
    let (code, table, _) = run(&["limits", "--limit", "fold=64"]);
    assert_eq!(code, Some(0));
    let row = table
        .lines()
        .find(|line| line.starts_with("fold "))
        .unwrap();
    assert_eq!(
        row.split_whitespace().collect::<Vec<_>>()[1..3],
        ["64", "256"]
    );
}

/// The generated Rust code reads its copy of the model with the same limits.
#[test]
fn generated_code_keeps_the_limits() {
    let source = "model Line {
  enum Kind = mark
  sequence Queue = Kind, max = 40
  var queue: one Queue
  init { queue = Queue[] }
  behavior push() { update { queue = append(tail(queue), mark) } }
}
";
    let path = write("generated", source);
    let path = path.to_str().unwrap();
    let (code, rust, stderr) = run(&["generate", path, "rust", "--limit", "sequence=40"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(rust.contains("limits.read(\"sequence=40\")"), "{rust}");
    assert!(
        rust.contains("idealis_model::parse_within(MODEL, &limits)"),
        "{rust}"
    );
    let short = write("short", &source.replace("40", "4"));
    let (_, rust, _) = run(&["generate", short.to_str().unwrap(), "rust"]);
    assert!(rust.contains("idealis_model::parse(MODEL)"), "{rust}");
}

/// A search that ran out of states says so, with the argument.
#[test]
fn an_undecided_question_names_the_budget() {
    let path = write(
        "budget",
        "model Clock {
  scope Int = 0..1000
  var time: one Nat
  init { time = 0 }
  behavior tick() { guard { time < 1000 } update { time = time + 1 } }
  reachable Late { time = 900 }
}
",
    );
    let path = path.to_str().unwrap();
    for checker in ALL {
        let (code, _, stderr) = run(&[path, "--checker", checker, "--max-states", "100"]);
        assert_eq!(code, Some(3), "{checker}: {stderr}");
        let line = "Late: no definitive reachable result: the budget of states ran out; \
                    a larger --max-states may answer it";
        assert!(stderr.contains(line), "{checker}: {stderr}");
    }
}
