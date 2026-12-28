// `#(…)` is at most as large as the sorts of its columns allow (#503). The
// type checker keeps what is computed from it within 64 bits, which the
// checkers rely on.
use std::process::Command;

const RANGE: &str = "integer arithmetic may exceed the supported integer range";

/// Two sorts of atoms and a range, with every relation as full as it can be.
fn lift(invariant: &str) -> String {
    format!(
        "enum Card = A | B
model Lift {{
  scope Int = 0..29
  entity Floor = 0..29
  var at: one Floor
  var up: set Floor
  var seen: set Int
  var ways: Floor -> set Floor
  var calls: Card -> set Floor
  var best: Floor -> one Floor
  var paid: Card -> lone Int
  init {{
    at = 0, up = Floor, seen = 0..29, ways = Floor -> Floor, calls = Card -> Floor,
    best = Floor -> 1, paid = Card -> 1
  }}
  behavior rise() {{ guard {{ at < 1 }} update {{ at = at + 1 }} }}
  invariant Q {{ {invariant} }}
}}
"
    )
}

/// The verdict of one checker, or what it wrote where it gives none.
fn verdict(name: &str, source: &str, checker: &str) -> Result<String, String> {
    let file = format!("counted_{name}_{checker}_{}.ideal", std::process::id());
    let path = std::env::temp_dir().join(file);
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args([path.to_str().unwrap(), "--checker", checker])
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&path);
    let Ok(answers) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    };
    let verdict = &answers[0]["answers"][0]["verdict"];
    Ok(verdict.as_str().unwrap().to_owned())
}

// The rows, the largest number of them that the sorts allow, and how many
// there are.
const COUNTS: [(&str, i64, i64); 24] = [
    ("Floor", 30, 30),
    ("at", 1, 1),
    ("up", 30, 30),
    ("seen", 30, 30),
    ("ways", 900, 900),
    ("calls", 60, 60),
    ("best", 30, 30),
    ("paid", 2, 2),
    ("A.calls", 30, 30),
    ("up.ways", 30, 30),
    ("ways.up", 30, 30),
    ("ways.ways", 900, 900),
    ("calls.ways", 60, 60),
    ("keys(ways)", 30, 30),
    ("select(f: Floor | f > 9)", 30, 20),
    ("select(f: up | f > 9)", 30, 20),
    ("closure(ways)", 900, 900),
    ("reachableFrom(at, ways)", 31, 30),
    ("map(f: Floor | f.ways)", 900, 900),
    ("map(c: Card | {c}.calls)", 60, 60),
    ("(up -> up).up", 30, 30),
    ("union(ways, best)", 930, 900),
    ("ways ++ best", 930, 30),
    ("(if { at > 0 } then calls else calls)", 60, 60),
];

/// `rows` holds at most `most` rows, and the type checker knows it: the
/// largest integer that such a count gives here is the last one of 64 bits.
fn counts(name: &str, rows: &str, most: i64, exact: i64) {
    let factor = i64::MAX / most;
    let rest = i64::MAX - most * factor;
    let source = lift(&format!(
        "#({rows}) * {factor} + {rest} = {}",
        exact * factor + rest
    ));
    for checker in ["reference", "rprob"] {
        let answer = verdict(name, &source, checker)
            .unwrap_or_else(|error| panic!("{rows}: {checker}: {error}"));
        assert_eq!(answer, "holds", "{rows}: {checker}");
    }
    let over = lift(&format!("#({rows}) * {factor} + {} > 0", rest + 1));
    let error = verdict(name, &over, "reference").expect_err(rows);
    assert!(error.contains(RANGE), "{rows}: {error}");
}

#[test]
fn a_count_reaches_the_rows_that_the_sorts_allow() {
    for (index, (rows, most, exact)) in COUNTS.into_iter().enumerate() {
        counts(&format!("rows{index}"), rows, most, exact);
    }
}

// The relation that a fold carries is bounded by the same count.
#[test]
fn a_fold_carries_as_many_rows_as_its_sorts_allow() {
    let carried = "fold(f: 0..2, r: Floor -> set Floor = ways | union(r, {f} -> up))";
    counts("fold", carried, 900, 900);
    // The keys of a stored relation, which may be more than the values of the
    // set that they are read by.
    let keys = "fold(f: 0..1, s: set Floor = best.{1} | union(s, best.{1}))";
    counts("fold_keys", keys, 30, 30);
    let product = |factor: i64| lift(&format!("all f: {keys} | f * {factor} >= 0"));
    let answer = verdict("fold_key", &product(i64::MAX / 29), "reference");
    assert_eq!(answer.as_deref(), Ok("holds"));
    let error = verdict("fold_key", &product(i64::MAX / 29 + 1), "reference").expect_err(keys);
    assert!(error.contains(RANGE), "{error}");
    let edges = "closure(fold(f: 0..1, r: Floor -> set Floor = ways | union(r, best)))";
    counts("fold_edges", edges, 900, 900);
}
