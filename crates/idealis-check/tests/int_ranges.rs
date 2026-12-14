// Integer ranges `lo..hi`, unary minus and `max` / `min` of an integer set
// (#267), checked against hand-written equivalents.
use std::path::{Path, PathBuf};
use std::process::Command;

fn write(name: &str, source: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("int-ranges-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("model.ideal");
    std::fs::write(&path, source).unwrap();
    path
}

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

fn report(path: &Path) -> serde_json::Value {
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    // 1: a verdict differs from its expectation; 3: no definitive verdict.
    assert!(matches!(code, Some(0 | 1 | 3)), "{stderr}\n{stdout}");
    serde_json::from_str(&stdout).unwrap()
}

fn entry<'a>(report: &'a serde_json::Value, question: &str) -> &'a serde_json::Value {
    report
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["question"] == question)
        .unwrap_or_else(|| panic!("no {question} in {report}"))
}

/// Each checker's verdict, coverage and depth for one question, and the
/// reason of each unsupported checker, sorted by checker.
fn outcomes(report: &serde_json::Value, question: &str) -> Vec<String> {
    let entry = entry(report, question);
    let mut out: Vec<String> = entry["answers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|answer| {
            format!(
                "{} {} coverage={} depth={}",
                answer["checker"].as_str().unwrap(),
                answer["verdict"].as_str().unwrap(),
                answer["coverage"],
                answer["depth"],
            )
        })
        .collect();
    out.extend(
        entry["unsupported"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|answer| {
                format!(
                    "{} unsupported: {}",
                    answer["checker"].as_str().unwrap(),
                    answer["reason"].as_str().unwrap()
                )
            }),
    );
    out.sort();
    out
}

fn verdict(report: &serde_json::Value, question: &str, checker: &str) -> String {
    outcomes(report, question)
        .into_iter()
        .find(|line| line.starts_with(&format!("{checker} ")))
        .unwrap_or_else(|| panic!("no {checker} answer for {question}"))
}

/// The two models answer every listed question alike in every checker, and
/// the reference, explicit and rprob checkers answer each of them.
fn assert_same(name: &str, range: &str, hand: &str, questions: &[(&str, &str)]) {
    let (range, hand) = (
        report(&write(&format!("{name}-range"), range)),
        report(&write(&format!("{name}-hand"), hand)),
    );
    for (question, expected) in questions {
        let observed = outcomes(&range, question);
        assert_eq!(observed, outcomes(&hand, question), "{question}");
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&range, question, checker);
            assert!(
                line.starts_with(&format!("{checker} {expected} ")),
                "{question}: {line}"
            );
            if matches!(*expected, "holds" | "unreachable") {
                assert!(line.contains("\"complete\""), "{question}: {line}");
            }
        }
    }
}

fn parse_error(name: &str, source: &str) -> String {
    let path = write(name, source);
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    stderr
}

const COUNTER: &str = "model Counter
rel k: one Nat
var x: one Int
fact { k = 2 }
init { x = 0 }
behavior up() { guard { x + 1 <= k } update { x = x + 1 } }
behavior down() { guard { DOWN } update { x = x - 1 } }
invariant TypeOK { TYPE }
invariant Bounded { BOUNDED }
reachable Low { LOW }
invariant Excludes expect violated { EXCLUDES }
scope Int = -3..3, steps = 6
";

fn counter(down: &str, ty: &str, bounded: &str, low: &str, excludes: &str) -> String {
    COUNTER
        .replace("DOWN", down)
        .replace("TYPE", ty)
        .replace("BOUNDED", bounded)
        .replace("LOW", low)
        .replace("EXCLUDES", excludes)
}

#[test]
fn ranges_and_unary_minus_match_comparisons_and_subtraction() {
    assert_same(
        "counter",
        &counter(
            "x - 1 >= -k",
            "x in -k..k",
            "all d: -k..k | d * d <= k * k",
            "x = -k",
            "x not in -(k - 1)..k",
        ),
        &counter(
            "x - 1 >= 0 - k",
            "x >= 0 - k and x <= k",
            "all d: Int | (d >= 0 - k and d <= k) implies d * d <= k * k",
            "x = 0 - k",
            "x < 0 - (k - 1) or x > k",
        ),
        &[
            ("TypeOK", "holds"),
            ("Bounded", "holds"),
            ("Low", "reachable"),
            ("Excludes", "violated"),
        ],
    );
}

const SET: &str = "model Picks
var picked: set Nat
var top: one Nat
init { no picked and top = 0 }
behavior add(n: Nat) { guard { n not in picked } update { picked = union(picked, n) } }
TAKE
invariant TopPicked { top = 0 or top in picked }
reachable Three { top = 3 }
reachable Count { #SELECT = 3 }
reachable Sum { SUM = 6 }
scope Int = 0..3, steps = 4
";

fn set(take: &str, select: &str, sum: &str) -> String {
    SET.replace("TAKE", take)
        .replace("SELECT", select)
        .replace("SUM", sum)
}

#[test]
fn max_min_select_and_sum_over_ranges_match_quantified_guards() {
    assert_same(
        "set",
        &set(
            "behavior take() { update { top = if { no picked } then 0 else max(picked) } }",
            "select(n: 1..3 | n in picked)",
            "sum(n: 1..3 | if { n in picked } then n else 0)",
        ),
        &set(
            "behavior take() { guard { no picked } update { top = 0 } }\n\
             behavior takeMax(v: Nat) { guard { v in picked and (all w: picked | w <= v) } update { top = v } }",
            "select(n: Nat | n >= 1 and n <= 3 and n in picked)",
            "sum(n: picked | n)",
        ),
        &[
            ("TopPicked", "holds"),
            ("Three", "reachable"),
            ("Count", "reachable"),
            ("Sum", "reachable"),
        ],
    );
}

#[test]
fn ranges_are_sets_of_integers() {
    let path = write(
        "sets",
        "model Sets
var n: one Nat
var s: set Int
init { n = 0 and s = 1..2 }
behavior grow() { guard { n < 3 } update { n = n + 1  s = s + ((n + 1)..3) } }
invariant EmptyWhenReversed { no 3..1 and #(2..2) = 1 }
invariant Literal { 0..2 = {0, 1, 2} and #(-1..1) = 3 }
invariant Union { (-1..0) + (2..3) = {-1, 0, 2, 3} and 0..1 + 1 = {0, 1, 2} }
invariant InScope { s in 1..3 }
reachable Full { s = 1..3 and #s = 3 }
reachable Empty expect unreachable { no s }
invariant Extremes { some s implies (max(s) = 3 or min(s) = 1) }
invariant MinOfRange { min(n..3) = n and max(n..3) = 3 }
invariant EmptyExtremes { no max(3..1) and no min(none & s) }
scope Int = -1..3, steps = 4
",
    );
    let report = report(&path);
    for (question, expected) in [
        ("EmptyWhenReversed", "holds"),
        ("Literal", "holds"),
        ("Union", "holds"),
        ("InScope", "holds"),
        ("Full", "reachable"),
        ("Empty", "unreachable"),
        ("Extremes", "holds"),
        ("MinOfRange", "holds"),
        ("EmptyExtremes", "holds"),
    ] {
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&report, question, checker);
            assert!(
                line.starts_with(&format!("{checker} {expected} ")),
                "{question}: {line}"
            );
        }
    }
}

#[test]
fn a_range_beyond_the_scope_is_not_truncated() {
    let path = write(
        "beyond",
        "model Beyond
rel k: one Nat
var x: one Nat
fact { k = 2 }
init { x = 0 }
invariant AllBelow expect violated { all d: -k..k | d >= 0 }
reachable Wide { #(0..k + 2) = 5 }
reachable Leaves expect reachable { x in 0..k and x + 3 in 0..k + 3 }
scope Int = 0..3
",
    );
    let report = report(&path);
    for (question, expected) in [
        ("AllBelow", "violated"),
        ("Wide", "reachable"),
        ("Leaves", "reachable"),
    ] {
        for checker in ["reference", "explicit"] {
            let line = verdict(&report, question, checker);
            assert!(
                line.starts_with(&format!("{checker} {expected} ")),
                "{question}: {line}"
            );
        }
        assert_eq!(
            verdict(&report, question, "rprob"),
            "rprob unsupported: a range may hold integers outside the integer scope",
            "{question}"
        );
    }
}

#[test]
fn a_range_stored_beyond_the_scope_leaves_the_scope() {
    let path = write(
        "stored-beyond",
        "model Stored
var s: set Int
init { no s }
behavior fill() { update { s = 0..4 } }
invariant Small { #s <= 5 }
scope Int = 0..3
",
    );
    let report = report(&path);
    let answers = entry(&report, "Small")["answers"]
        .as_array()
        .unwrap()
        .clone();
    for checker in ["reference", "explicit"] {
        let answer = answers
            .iter()
            .find(|answer| answer["checker"] == checker)
            .unwrap();
        assert_eq!(answer["verdict"], "unknown", "{answer}");
        assert_eq!(answer["diagnostics"][0]["kind"], "scope_exit", "{answer}");
    }
}

#[test]
fn max_and_min_need_a_nonempty_set_to_be_one_integer() {
    let model = |top: &str| {
        format!(
            "model M
var s: set Nat
var top: one Nat
init {{ no s and top = 0 }}
behavior add(n: Nat) {{ update {{ s = union(s, n) }} }}
behavior take() {{ update {{ top = {top} }} }}
reachable Top {{ top = 3 }}
scope Int = 0..3, steps = 2
"
        )
    };
    for unguarded in ["max(s) + 0", "1 + min(s)"] {
        let message = parse_error("max-unguarded", &model(unguarded));
        assert!(
            message.contains("Check presence with `some`"),
            "{unguarded}: {message}"
        );
    }
    for guarded in [
        "if { no s } then 0 else max(s)",
        "if { some s } then max(s) + 0 else 0",
        "if { some max(s) } then max(s) - min(s) + min(s) else 0",
    ] {
        let report = report(&write("max-guarded", &model(guarded)));
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&report, "Top", checker);
            assert!(
                line.starts_with(&format!("{checker} reachable ")),
                "{guarded}: {line}"
            );
        }
    }
}

#[test]
fn ranges_and_extremes_report_type_errors() {
    for (name, body, needle) in [
        ("atoms", "all c: Red..Blue | c = c", "range needs"),
        (
            "several",
            "all d: 0..s | d >= 0",
            "range needs exactly one integer",
        ),
        (
            "max-atoms",
            "max(Color) = Red",
            "max needs a set of integers",
        ),
        ("huge", "#(0..100000) > 0", "more than 65536 integers"),
        ("unary-set", "-s = s", "exactly one integer"),
    ] {
        let message = parse_error(
            name,
            &format!(
                "model E
enum Color = Red | Blue
var s: set Nat
init {{ no s }}
invariant Bad {{ {body} }}
scope Int = 0..3
"
            ),
        );
        assert!(message.contains(needle), "{name}: {message}");
    }
}

#[test]
fn ranges_and_extremes_survive_the_ir() {
    let path = write(
        "ir",
        "model Ir
rel k: one Nat
var s: set Int
var top: one Int
fact { k = 2 }
init { s = -k..k and top = 0 }
behavior take() { update { top = if { no s } then 0 else max(s) - min(s) } }
invariant InRange { all d: s | d in -k..k }
reachable Four { top = 4 }
reachable Negative expect unreachable { top = -(k + 1) }
scope Int = -3..4
",
    );
    let (code, ir, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    for node in ["\"range\"", "\"max\"", "\"min\""] {
        assert!(ir.contains(node), "{node} in {ir}");
    }
    let json = path.with_extension("json");
    std::fs::write(&json, &ir).unwrap();
    let (source, loaded) = (report(&path), report(&json));
    for question in ["InRange", "Four", "Negative"] {
        assert_eq!(
            outcomes(&source, question),
            outcomes(&loaded, question),
            "{question}"
        );
    }
    assert!(verdict(&source, "Four", "explicit").starts_with("explicit reachable "));
    assert!(verdict(&source, "Negative", "reference").starts_with("reference unreachable "));
}

#[test]
fn select_and_quantifiers_over_nat_both_range_over_the_scope() {
    // `Nat` and `Int` as a binder's sort are the scope's integers, in
    // `all` / `some` and in `select` alike (#267); the verdict depends on
    // the scope, so the scope decides how many naturals there are.
    for (scope, expected) in [("0..3", "reachable"), ("0..2", "unreachable")] {
        let path = write(
            "nat",
            &format!(
                "model N
var x: one Nat
init {{ x = 0 }}
reachable FourNaturals expect {expected} {{ #select(n: Nat | n >= 0) = 4 }}
reachable FourByQuantifier expect {expected} {{ some n: Nat | n = 3 }}
scope Int = {scope}
"
            ),
        );
        let report = report(&path);
        for question in ["FourNaturals", "FourByQuantifier"] {
            for checker in ["reference", "explicit", "rprob"] {
                let line = verdict(&report, question, checker);
                assert!(
                    line.starts_with(&format!("{checker} {expected} ")),
                    "{scope} {question}: {line}"
                );
            }
        }
    }
}
