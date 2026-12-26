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
/// `outcomes` for two models that say the same thing in different words.
/// SAT refuses both, naming the integer feature it meets first, so only its
/// refusal is compared.
fn compared(report: &serde_json::Value, question: &str) -> Vec<String> {
    outcomes(report, question)
        .into_iter()
        .map(|line| {
            if line.starts_with("sat unsupported: ") {
                "sat unsupported".to_owned()
            } else {
                line
            }
        })
        .collect()
}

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
        let observed = compared(&range, question);
        assert_eq!(observed, compared(&hand, question), "{question}");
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

const COUNTER: &str = "model Counter {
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
}\n";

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

const SET: &str = "model Picks {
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
}\n";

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
        "model Sets {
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
}\n",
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
fn a_range_beyond_the_scope_is_not_truncated_where_it_is_a_set() {
    let source = |questions: &str| {
        format!(
            "model Beyond {{
  rel k: one Nat
  var x: one Nat
  fact {{ k = 2 }}
  init {{ x = 0 }}
  {questions}
  scope Int = 0..3
}}\n"
        )
    };
    // rprob refuses a whole model when one question needs a refused range.
    for (question, line, expected, rprob) in [
        (
            "AllBelow",
            "invariant AllBelow expect violated { all d: -k..k | d >= 0 }",
            "violated",
            None,
        ),
        (
            "Wide",
            "reachable Wide { #(0..k + 2) = 5 }",
            "reachable",
            None,
        ),
        // Membership of one integer is two comparisons, whatever the
        // range's ends.
        (
            "Leaves",
            "reachable Leaves expect reachable { x in 0..k and x + 3 in 0..k + 3 }",
            "reachable",
            Some("rprob reachable "),
        ),
    ] {
        let answers = report(&write(&format!("beyond-{question}"), &source(line)));
        for checker in ["reference", "explicit"] {
            let line = verdict(&answers, question, checker);
            assert!(
                line.starts_with(&format!("{checker} {expected} ")),
                "{question}: {line}"
            );
        }
        let line = verdict(&answers, question, "rprob");
        match rprob {
            Some(prefix) => assert!(line.starts_with(prefix), "{question}: {line}"),
            None => assert_eq!(
                line, "rprob unsupported: a range may hold integers outside the integer scope",
                "{question}"
            ),
        }
    }
}

#[test]
fn a_range_stored_beyond_the_scope_leaves_the_scope() {
    let path = write(
        "stored-beyond",
        "model Stored {
  var s: set Int
  init { no s }
  behavior fill() { update { s = 0..4 } }
  invariant Small { #s <= 5 }
  scope Int = 0..3
}\n",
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
            "model M {{
  var s: set Nat
  var top: one Nat
  init {{ no s and top = 0 }}
  behavior add(n: Nat) {{ update {{ s = union(s, n) }} }}
  behavior take() {{ update {{ top = {top} }} }}
  reachable Top {{ top = 3 }}
  scope Int = 0..3, steps = 2
}}\n"
        )
    };
    for unguarded in ["max(s) + 0", "1 + min(s)", "max(union(s, s)) + 0"] {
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
        "max({0, top}) + 3 - top",
        "if { some s } then max(union(s, s)) else 0",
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
            "the members of Color have no order",
        ),
        ("huge", "#(0..100000) > 0", "more than 65536 integers"),
        ("unary-set", "-s = s", "exactly one integer"),
    ] {
        let message = parse_error(
            name,
            &format!(
                "model E {{
  enum Color = Red | Blue
  var s: set Nat
  init {{ no s }}
  invariant Bad {{ {body} }}
  scope Int = 0..3
}}\n"
            ),
        );
        assert!(message.contains(needle), "{name}: {message}");
    }
}

#[test]
fn ranges_and_extremes_survive_the_ir() {
    let path = write(
        "ir",
        "model Ir {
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
}\n",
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
                "model N {{
  var x: one Nat
  init {{ x = 0 }}
  reachable FourNaturals expect {expected} {{ #select(n: Nat | n >= 0) = 4 }}
  reachable FourByQuantifier expect {expected} {{ some n: Nat | n = 3 }}
  scope Int = {scope}
}}\n"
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

/// Each repro model's condition written as `x in lo..hi` and as two
/// comparisons; every exhaustive checker answers both alike.
#[test]
fn rprob_answers_membership_in_a_range_beyond_the_scope_like_comparisons() {
    for (name, range, comparisons, question, expected) in [
        (
            "sum-of-pins",
            "model R {
  rel k: one Nat
  var x: one Nat
  init { x = 0 }
  behavior bump() { guard { x < 2 } update { x = x + 1 } }
  invariant Bound { COND }
  config c { k = 1, scope Int = 0..3 }
}\n",
            ("x in 0..k + k", "x >= 0 and x <= k + k"),
            "Bound",
            "holds",
        ),
        (
            "delta",
            "model R {
  rel k: one Nat
  var x: one Int
  init { x = 0 }
  behavior step(d: Int) { guard { COND, x + d >= -1, x + d <= 2 } update { x = x + d } }
  invariant Bound { x <= 2 }
  reachable Low { x = -1 }
  config c { k = 1, scope Int = -1..2 }
}\n",
            ("d in -k..k", "d >= -k and d <= k"),
            "Low",
            "reachable",
        ),
        (
            "count",
            "model R {
  enum Run = R1 | R2 | R3
  var at: Run -> one Nat
  init { all r: Run | r.at >= 1 and r.at <= 3 }
  behavior noop() { update { at = at } }
  invariant TypeOK { all r: Run | COND }
  config c { scope Int = 0..3 }
}\n",
            ("r.at in 1..#Run", "r.at >= 1 and r.at <= #Run"),
            "TypeOK",
            "holds",
        ),
        (
            "not-in",
            "model R {
  rel k: one Nat
  var x: one Int
  init { x = 0 }
  behavior step(d: Int) { update { x = d } }
  reachable Outside { COND }
  config c { k = 2, scope Int = -1..2 }
}\n",
            ("x not in 0..k - 1", "x < 0 or x > k - 1"),
            "Outside",
            "reachable",
        ),
    ] {
        let (range_model, hand_model) = (
            report(&write(
                &format!("{name}-in"),
                &model_with(range, comparisons.0),
            )),
            report(&write(
                &format!("{name}-cmp"),
                &model_with(range, comparisons.1),
            )),
        );
        assert_eq!(
            compared(&range_model, question),
            compared(&hand_model, question),
            "{name}"
        );
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&range_model, question, checker);
            assert!(
                line.starts_with(&format!("{checker} {expected} ")),
                "{name}: {line}"
            );
        }
    }
}

/// A range lies in another when it is empty or its ends lie between the
/// other's (#452). rprob took every range to lie in every other: the two
/// memberships it compared element by element shared a variable.
#[test]
fn a_range_lies_in_another_by_its_ends() {
    let source = "model Ends {
  var a: one Nat
  var b: one Nat
  var c: one Nat
  var d: one Nat
  init { a in 0..3, b in 0..3, c in 0..3, d in 0..3 }
  behavior slide() { guard { a < 3, b < 3 } update { a = a + 1, b = b + 1 } }
  invariant Within { a..b in c..d implies (a > b or (c <= a and b <= d)) }
  invariant Without { a..b not in c..d implies (a <= b and (a < c or d < b)) }
  // The range reaches 6, past the scope.
  invariant Beyond { a..b + 3 in c..d + 3 implies (a > b + 3 or (c <= a and b <= d)) }
  invariant Fixed expect violated { 2..3 in 0..2 }
  reachable Inside { a..b in c..d, a < b }
  reachable Outside { a..b not in c..d, c < d }
  transition Slides on slide { after(a..b) in a..b + 1 }
  transition Stays expect violated on slide { after(a..b) in before(a..b) }
  scope Int = 0..3
}\n";
    let answers = report(&write("ends", source));
    for (question, expected) in [
        ("Within", "holds"),
        ("Without", "holds"),
        ("Beyond", "holds"),
        ("Fixed", "violated"),
        ("Inside", "reachable"),
        ("Outside", "reachable"),
        ("Slides", "holds"),
        ("Stays", "violated"),
    ] {
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&answers, question, checker);
            assert!(
                line.starts_with(&format!("{checker} {expected} ")),
                "{question}: {line}"
            );
        }
    }
}

fn model_with(source: &str, condition: &str) -> String {
    source.replace("COND", condition)
}

#[test]
fn rprob_bounds_a_range_by_pinned_constants() {
    // With k pinned to 2, 0..k stays in the scope and rprob answers; -k..k
    // reaches -2, outside the scope, so a quantifier over it is refused.
    let path = write(
        "pinned-domain",
        "model P {
  rel k: one Nat
  var x: one Nat
  init { x = 0 }
  invariant Inside { all d: 0..k | d <= k }
  reachable Count { #(1..k) = 2 }
  config c { k = 2, scope Int = 0..3 }
}\n",
    );
    let answers = report(&path);
    for (question, expected) in [("Inside", "holds"), ("Count", "reachable")] {
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&answers, question, checker);
            assert!(
                line.starts_with(&format!("{checker} {expected} ")),
                "{question}: {line}"
            );
        }
    }
    let outside = report(&write(
        "pinned-outside",
        "model P {
  rel k: one Nat
  invariant Outside expect violated { all d: -k..k | d >= 0 }
  config c { k = 2, scope Int = 0..3 }
}\n",
    ));
    assert_eq!(
        verdict(&outside, "Outside", "rprob"),
        "rprob unsupported: a range may hold integers outside the integer scope"
    );
}

#[test]
fn max_and_min_of_a_union_with_one_value_are_one_integer() {
    let path = write(
        "min-literal",
        "model T {
  rel a: one Nat
  rel b: one Nat
  var x: one Nat
  var s: set Nat
  var t: set Nat
  init { x = 0 and no s and no t }
  behavior step(d: Nat) { guard { d in 0..min({a, b}) } update { x = d } }
  behavior top() { update { x = max({a, b}) } }
  behavior add(n: Nat) { guard { n <= 1 } update { s = union(s, n) } }
  behavior low() { guard { some s } update { x = min(union(t, s)) } }
  invariant I { x <= 3 }
  reachable Two { x = 2 }
  reachable Three { x = 3 }
  config c { a = 2, b = 3, scope Int = 0..4 }
}\n",
    );
    let report = report(&path);
    for (question, expected) in [("I", "holds"), ("Two", "reachable"), ("Three", "reachable")] {
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&report, question, checker);
            assert!(
                line.starts_with(&format!("{checker} {expected} ")),
                "{question}: {line}"
            );
        }
    }
}

/// `max` and `min` of a literal of single integers that may leave the
/// scope, against the same choice written with `if`.
#[test]
fn max_and_min_of_a_literal_of_integers_match_nested_ifs() {
    let source = |value: &str, bound: &str| {
        format!(
            "model R {{
  rel k: one Nat
  var x: one Nat
  var y: one Nat
  init {{ x = 0 and y = 0 }}
  behavior step() {{ guard {{ x < 2 }} update {{ x = {value} }} }}
  behavior pick(d: Nat) {{ guard {{ d in 0..{bound} }} update {{ y = d }} }}
  invariant Bound {{ x <= 2 and y <= 2 }}
  reachable Top {{ x = 2 and y = 2 }}
  config c {{ k = 2, scope Int = 0..3 }}
}}\n"
        )
    };
    for (name, literal, nested) in [
        (
            "min",
            source("min({x + 1, k})", "min({x + 2, k, 3})"),
            source(
                "if { x + 1 < k } then x + 1 else k",
                "if { x + 2 < k } then (if { x + 2 < 3 } then x + 2 else 3) else (if { k < 3 } then k else 3)",
            ),
        ),
        (
            "clamp",
            source("max({0, min({x + 1, k})})", "max({x - 1, min({x + 2, k})})"),
            source(
                "if { x + 1 < k } then x + 1 else k",
                "if { x - 1 > (if { x + 2 < k } then x + 2 else k) } then x - 1 else (if { x + 2 < k } then x + 2 else k)",
            ),
        ),
    ] {
        let literal = report(&write(&format!("literal-{name}"), &literal));
        let nested = report(&write(&format!("nested-{name}"), &nested));
        for question in ["Bound", "Top"] {
            // SAT answers the `if`s but has no lowering of `max` and `min`
            // (#322), so the other checkers are compared.
            let others = |report| -> Vec<String> {
                compared(report, question)
                    .into_iter()
                    .filter(|line| !line.starts_with("sat "))
                    .collect()
            };
            assert_eq!(others(&literal), others(&nested), "{name} {question}");
            assert_eq!(
                verdict(&literal, question, "sat"),
                "sat unsupported: max and min have no Alloy lowering"
            );
            let sat = verdict(&nested, question, "sat");
            let expected = verdict(&nested, question, "reference");
            assert!(
                sat.split(' ').nth(1) == expected.split(' ').nth(1),
                "{name} {question}: {sat} against {expected}"
            );
            assert!(
                verdict(&literal, question, "rprob").starts_with("rprob "),
                "{name}"
            );
            assert!(
                !verdict(&literal, question, "rprob").contains("unsupported"),
                "{name} {question}: {}",
                verdict(&literal, question, "rprob")
            );
        }
    }
}

/// A derive with parameters whose arguments land in a range or a `max`
/// (#266 with #267) answers like the model that writes each call out.
#[test]
fn derives_with_parameters_reach_into_ranges_and_extremes() {
    let source = |derives: &str, within: &dyn Fn(&str, &str) -> String, top: &str| {
        format!(
            "model D {{
  rel k: one Nat
  var x: one Int
  var s: set Nat
  {derives}
  init {{ x = 0 and no s }}
  behavior step(d: Int) {{ guard {{ {}, {} }} update {{ x = x + d }} }}
  behavior add(n: Nat) {{ guard {{ n <= 2 }} update {{ s = union(s, n) }} }}
  invariant Small {{ {} }}
  invariant Top {{ {top} <= 2 }}
  reachable High {{ {top} = 2 and x = -2 }}
  config c {{ k = 1, scope Int = -2..3 }}
}}\n",
            within("d", "k"),
            within("x + d", "2"),
            within("x", "2"),
        )
    };
    let called = source(
        "derive within(v: Int, b: Int) = bool { v in -b..b }
derive top(t: set Nat) = if { no t } then 0 else max(t)",
        &|v, b| format!("within({v}, {b})"),
        "top(s)",
    );
    let expanded = source(
        "",
        &|v, b| format!("{v} in -{b}..{b}"),
        "(if { no s } then 0 else max(s))",
    );
    let called = report(&write("derive-called", &called));
    let expanded = report(&write("derive-expanded", &expanded));
    for (question, expected) in [("Small", "holds"), ("Top", "holds"), ("High", "reachable")] {
        assert_eq!(
            compared(&called, question),
            compared(&expanded, question),
            "{question}"
        );
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&called, question, checker);
            assert!(
                line.starts_with(&format!("{checker} {expected} ")),
                "{question}: {line}"
            );
        }
    }
}

/// Without `scope Int`, `max` and `min` choose among counts. SAT has no
/// lowering for them and says so instead of failing the whole report.
#[test]
fn max_and_min_of_counts_need_no_integer_scope() {
    let path = write(
        "counts",
        "model S {
  entity User
  var on: set User
  var off: set User
  init { no on and no off }
  behavior add(u: User) { update { on = on + u } }
  behavior drop(u: User) { update { off = off + u } }
  reachable M { max({#on, #off}) = #User }
  invariant N { min({#on, #off}) <= #User }
  reachable Two { max({#on, #off}) > min({#on, #off}) }
  scope User = 2
}\n",
    );
    let report = report(&path);
    for (question, expected) in [("M", "reachable"), ("N", "holds"), ("Two", "reachable")] {
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&report, question, checker);
            assert!(
                line.starts_with(&format!("{checker} {expected} ")),
                "{question}: {line}"
            );
        }
        assert_eq!(
            verdict(&report, question, "sat"),
            "sat unsupported: max and min have no Alloy lowering",
            "{question}"
        );
    }
}

/// A `+` or `-` with a range operand is a set operation wherever the
/// condition starts.
#[test]
fn a_condition_may_start_with_an_integer_added_to_a_range() {
    let path = write(
        "leading",
        "model L {
  var s: set Nat
  init { no s }
  invariant Minus { 3 - (0..1) = {3} }
  invariant Plus { -1 + (0..1) = -1..1 }
  invariant Count { #s + (0..1) = 0..1 }
  invariant Flipped { {3} = 3 - (0..1) }
  scope Int = -1..3
}\n",
    );
    let report = report(&path);
    for question in ["Minus", "Plus", "Count", "Flipped"] {
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&report, question, checker);
            assert!(
                line.starts_with(&format!("{checker} holds ")),
                "{question}: {line}"
            );
        }
    }
}
