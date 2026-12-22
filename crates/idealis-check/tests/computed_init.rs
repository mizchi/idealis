//! `init` that computes a relation from the configuration (#389), in every
//! checker, against models that leave the value to enumeration.
use std::path::{Path, PathBuf};
use std::process::Command;

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

fn write(name: &str, source: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("computed-{name}-{}.ideal", std::process::id()));
    std::fs::write(&path, source).unwrap();
    path
}

/// The verdict and depth of each question, or why the checker has none.
fn answers(path: &Path, checker: &str) -> Vec<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args([path.to_str().unwrap(), "--checker", checker])
        .output()
        .unwrap();
    let Ok(report) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        return vec![String::from_utf8_lossy(&output.stderr).trim().to_owned()];
    };
    report
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let answer = &entry["answers"][0];
            format!(
                "{} {} {}",
                entry["question"].as_str().unwrap(),
                answer["verdict"].as_str().unwrap(),
                answer["depth"]
            )
        })
        .collect()
}

fn answered(name: &str, source: &str, checker: &str) -> Vec<String> {
    let path = write(&format!("{name}-{checker}"), source);
    let answers = answers(&path, checker);
    std::fs::remove_file(path).unwrap();
    answers
}

#[test]
fn every_checker_starts_from_the_computed_values() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/computed-start/party.ideal");
    for checker in CHECKERS {
        assert_eq!(
            answers(&path, checker),
            [
                "TotalIsTheSum holds null",
                "FirstIsAStart holds null",
                "NeverFull violated 0",
                "NeverLow violated 2",
                "AllMages reachable 0",
                "Lower unreachable null",
                "Declarations holds null",
            ],
            "{checker}"
        );
    }
}

/// A model with 63 possible tuples of `hp`, which `init` computes.
fn wide(init: &str) -> String {
    format!(
        "enum Unit = A | B | C
enum Kind = Tank | Mage
model Wide {{
  rel kind: Unit -> one Kind
  const bonus: lone Nat
  fact {{ bonus = 2 }}
  var hp: Unit -> one Nat
  init {{ {init} }}
  behavior hit(u: Unit) {{ guard {{ u.hp > 0 }} update {{ hp[u] = u.hp - 1 }} }}
  invariant AtMostNine {{ all u: Unit | u.hp <= 9 }}
  reachable Eight {{ A.hp = 8 }}
  scope Int = 0..20
}}
"
    )
}

#[test]
fn each_form_of_the_equation_is_computed() {
    let value = "if { u.kind = Tank } then 9 else 5";
    let row = |unit: &str| format!("(if {{ {unit}.kind = Tank }} then 9 else 5)");
    for (name, init) in [
        ("map", format!("hp = map(u: Unit | {value})")),
        ("flipped", format!("map(u: Unit | {value}) = hp")),
        ("rows", format!("all u: Unit | u.hp = ({value})")),
        (
            "members",
            format!(
                "A.hp = {}, B.hp = {}, C.hp = {}",
                row("A"),
                row("B"),
                row("C")
            ),
        ),
        (
            "override",
            format!("hp = (Unit -> 5) ++ A -> {} ++ B -> 5", row("A")),
        ),
    ] {
        for checker in ["reference", "explicit"] {
            assert_eq!(
                answered(name, &wide(&init), checker),
                [
                    "AtMostNine holds null",
                    "Eight reachable 1",
                    "Declarations holds null",
                ],
                "{name} {checker}"
            );
        }
    }
}

#[test]
fn the_other_conditions_of_init_still_hold() {
    let computed = "hp = map(u: Unit | if { u.kind = Tank } then 9 else 5)";
    for (name, init, expected) in [
        // Only the configuration where every unit is a mage has a start.
        (
            "narrowed",
            format!("{computed}, all u: Unit | u.hp < 9"),
            ["holds null", "unreachable null", "holds null"],
        ),
        // Two values for one relation, and one outside the scope: no start.
        (
            "conflict",
            format!("{computed}, A.hp = 3"),
            ["empty null", "empty null", "empty null"],
        ),
        (
            "outside",
            "hp = map(u: Unit | if { u.kind = Tank } then 21 else 21)".to_owned(),
            ["empty null", "empty null", "empty null"],
        ),
    ] {
        let expected: Vec<String> = ["AtMostNine", "Eight", "Declarations"]
            .iter()
            .zip(expected)
            .map(|(question, answer)| format!("{question} {answer}"))
            .collect();
        for checker in ["reference", "explicit"] {
            assert_eq!(
                answered(name, &wide(&init), checker),
                expected,
                "{name} {checker}"
            );
        }
    }
}

/// The value of a second relation is computed from the first, or beside it.
#[test]
fn several_relations_are_computed() {
    for second in [
        "armor = hp",
        "armor = map(u: Unit | u.kind.base + 1)",
        "all u: Unit | u.armor = u.hp - u.kind.base + 2",
    ] {
        let source = format!(
            "enum Unit = A | B
enum Kind = Tank | Mage
model Several {{
  rel kind: Unit -> one Kind
  const base: Kind -> one Nat
  fact {{ base = Tank -> 2 + Mage -> 1 }}
  var hp: Unit -> one Nat
  var armor: Unit -> one Nat
  init {{ hp = map(u: Unit | u.kind.base + 1), {second} }}
  behavior hit(u: Unit) {{ guard {{ u.hp > 0 }} update {{ hp[u] = u.hp - 1 }} }}
  invariant Kept {{ all u: Unit | u.armor in {{2, 3}} }}
  reachable Worn {{ A.hp = 0, A.armor = 3 }}
  scope Int = 0..11
}}
"
        );
        for checker in CHECKERS {
            assert_eq!(
                answered("several", &source, checker),
                [
                    "Kept holds null",
                    if second.starts_with("all") {
                        "Worn reachable 2"
                    } else {
                        "Worn reachable 3"
                    },
                    "Declarations holds null",
                ],
                "{second} {checker}"
            );
        }
    }
}

/// `top + 1` is one integer only where `some top` holds, so the value is not
/// computed for a start without `top`. A double negation says the same and
/// is left to enumeration.
#[test]
fn a_condition_before_the_equation_guards_it() {
    let model = |equation: &str| {
        format!(
            "enum Slot = Left | Right
model Guarded {{
  var top: lone Nat
  var next: Slot -> one Nat
  init {{ some top and {equation} }}
  behavior clear() {{ guard {{ some top }} update {{ top = none }} }}
  invariant Follows {{ all s: Slot | s.next > 0 }}
  invariant Low {{ Left.next < 3 }}
  reachable Cleared {{ no top, Right.next = 3 }}
  scope Int = 0..3
}}
"
        )
    };
    let enumerated = answered(
        "enumerated",
        &model("not (next != Slot -> (top + 1))"),
        "reference",
    );
    assert_eq!(
        enumerated,
        [
            "Follows holds null",
            "Low violated 0",
            "Cleared reachable 1",
            "Declarations holds null",
        ]
    );
    for checker in CHECKERS {
        assert_eq!(
            answered("guarded", &model("next = Slot -> (top + 1)"), checker),
            enumerated,
            "{checker}"
        );
    }
}

#[test]
fn the_refusal_names_the_relation_without_a_value() {
    let refused = answered("free", &wide("all u: Unit | u.hp <= 9"), "reference");
    assert!(
        refused[0].contains(
            "hp has 63 possible tuples, more than 20, and init does not give its value: \
             write init { hp = … }"
        ),
        "{refused:?}"
    );
}

/// `witness` searches from the same initial states.
#[test]
fn a_witness_starts_from_the_computed_values() {
    let path = write(
        "witness",
        &wide("hp = map(u: Unit | if { u.kind = Tank } then 9 else 5)"),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(["witness", path.to_str().unwrap(), "Eight", "--states"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("\"hit\""), "{stdout}");
    std::fs::remove_file(path).unwrap();
}
