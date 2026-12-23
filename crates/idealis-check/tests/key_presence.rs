//! Reads with a key outside the relation in every checker (#390).
use std::process::Command;

fn run(name: &str, source: &str, checker: &str) -> String {
    let path = std::env::temp_dir().join(format!(
        "keys-{name}-{checker}-{}.ideal",
        std::process::id()
    ));
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args([path.to_str().unwrap(), "--checker", checker])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!text.contains("panicked"), "{text}");
    text
}

/// A read of a sum sort through a relation on one of its parts, with the
/// guard the type error asks for.
#[test]
fn a_guard_keeps_the_read_inside_the_domain() {
    let source = |guard: &str| {
        format!(
            "model Ages {{
  enum Person = Ann | Bob
  enum Org = Acme
  type Party = Person + Org
  var age: Person -> one Nat
  var p: one Party
  var t: one Nat
  init {{ age = Person -> 1, p = Ann, t = 0 }}
  behavior go(q: Party) {{ update {{ p = q }} }}
  behavior rd() {{ {guard} update {{ t = p.age + 1 }} }}
  invariant I {{ t <= 2 }}
  reachable Later {{ p in Org, t = 2 }}
  scope Int = 0..4
}}
"
        )
    };
    for checker in ["reference", "explicit", "rprob"] {
        let refused = run("open", &source(""), checker);
        assert!(
            refused.contains("the key may be outside Person"),
            "{refused}"
        );
        for guard in ["guard { some p.age }", "guard { p in Person }"] {
            let text = run("guarded", &source(guard), checker);
            let report: serde_json::Value =
                serde_json::from_str(&text).unwrap_or_else(|_| panic!("{text}"));
            let answers: Vec<_> = (report.as_array().unwrap().iter())
                .map(|entry| {
                    let answer = &entry["answers"][0];
                    format!(
                        "{} {}",
                        answer["verdict"].as_str().unwrap(),
                        answer["depth"]
                    )
                })
                .collect();
            assert_eq!(
                answers,
                ["holds null", "reachable 2", "holds null"],
                "{guard} {checker}"
            );
        }
    }
}

/// The accumulator of a fold may leave a field's range between steps, which
/// the sort of the key does not show. The read is an evaluation error.
#[test]
fn a_read_the_types_do_not_catch_is_an_evaluation_error() {
    let text = run(
        "fold",
        "model Walk {
  entity Slot = 1..3
  data Cell = { x: Slot, y: Slot }
  var cost: Cell -> one Nat
  var t: one Nat
  init { cost = Cell -> 1, t = 0 }
  behavior go() {
    update { t = fold(q: 1..3, c = Cell { x: 1, y: 1 } | Cell { x: c.cost + q + 1, y: 1 }).x }
  }
  invariant I { t <= 4 }
  scope Int = 0..4
}
",
        "reference",
    );
    assert!(
        text.contains("a value read as exactly one is empty"),
        "{text}"
    );
}

/// The update is not evaluated where the guard is false, whichever form
/// shows that the value is there. `sum` reads each value at once in the
/// TLA+ of the explicit checker, and `transition` tries every argument of
/// the sort.
#[test]
fn a_guard_protects_the_update_in_every_checker() {
    for (parameters, guard, value) in [
        ("", "guard { some p.age }", "p.age"),
        ("", "guard { one p.age }", "p.age"),
        ("", "guard { p in Person }", "p.age"),
        ("", "guard { n in 1..3 }", "n.next"),
        ("", "guard { n in Slot }", "n.next"),
        ("q: 1..3", "", "q.next"),
        ("q: bag & Slot", "", "q.next"),
        ("q: Party & Person", "", "q.age"),
    ] {
        let source = format!(
            "enum Person = Ann | Bob
enum Org = Acme
type Party = Person + Org
model Guarded {{
  entity Slot = 1..3
  var next: Slot -> one Nat
  var age: Person -> one Nat
  var p: one Party
  var bag: set Nat
  var n: one Nat
  init {{ next = Slot -> 1, age = Person -> 1, p = Acme, bag = {{0, 3}}, n = 0 }}
  behavior go({parameters}) {{ {guard} update {{ n = sum(z: 1..2 | {value}) }} }}
  behavior be(k: Party, i: Nat) {{ update {{ p = k, n = i }} }}
  invariant I {{ n < 5 }}
  transition Two on go {{ after(n) = 2 }}
  scope Int = 0..4
}}
"
        );
        for checker in ["reference", "explicit", "rprob"] {
            let text = run("protects", &source, checker);
            assert_eq!(
                text.matches("\"verdict\": \"holds\"").count(),
                3,
                "({parameters}) {guard} {checker}: {text}"
            );
        }
    }
}

/// `is(e, C)` shows that the payload of `e` is there (#396).
#[test]
fn a_confirmed_case_protects_the_update_in_every_checker() {
    let source = "model Boxes {
  variant Box = Shut | Full(Int)
  var n: one Int
  var box: one Box
  init { n = 0, box = Shut() }
  behavior open() {
    guard { is(box, Full) }
    update { n = if { payload(box, Full) >= 1 } then 1 else 0 }
  }
  behavior fill() { update { box = Full(1) } }
  invariant I { n < 2 }
  transition One on open { after(n) = 1 }
  scope Int = 0..3
}
";
    for checker in ["reference", "explicit", "rprob"] {
        let text = run("case", source, checker);
        assert_eq!(
            text.matches("\"verdict\": \"holds\"").count(),
            3,
            "{checker}: {text}"
        );
    }
}
