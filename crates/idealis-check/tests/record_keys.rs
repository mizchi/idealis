//! A relation may start at a record (#385): a board keyed by its
//! coordinates, a table keyed by kind and star. The expected verdicts are
//! worked out by hand, and every checker with record values answers them.
use idealis_check::conform::Validator;
use idealis_check::{Selection, Verdict, check};
use idealis_model::Model;
use serde_json::{Value, json};
use std::path::Path;

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/record-keys")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

/// The verdict and depth of `question`.
fn answer(model: &Model, question: &str, checker: &str) -> (Verdict, Option<usize>) {
    let report = check(
        model,
        question,
        &Selection::Named(checker.to_owned()),
        Default::default(),
    )
    .unwrap_or_else(|error| panic!("{checker} {question}: {error}"));
    let answer = serde_json::to_value(&report.answers[0]).unwrap();
    (
        report.answers[0].verdict.clone(),
        answer["depth"].as_u64().map(|depth| depth as usize),
    )
}

fn agree(model: &Model, question: &str, verdict: Verdict, depth: Option<usize>) {
    for checker in CHECKERS {
        assert_eq!(
            answer(model, question, checker),
            (verdict.clone(), depth),
            "{checker} {question}"
        );
    }
}

#[test]
fn a_board_is_keyed_by_its_coordinates() {
    let model = idealis_model::parse_located(&fixture("board.ideal")).unwrap();
    // The last of size * size cells fills the board; a line takes one row.
    for (config, full, line) in [("tiny", 1, 1), ("two", 4, 2)] {
        let model = model.model.configured(config).unwrap();
        agree(&model, "OnBoard", Verdict::Holds, None);
        agree(&model, "NotFull", Verdict::Violated, Some(full));
        agree(&model, "Line", Verdict::Reachable, Some(line));
        agree(&model, "Declarations", Verdict::Holds, None);
    }
}

#[test]
fn a_table_is_total_over_a_finite_record() {
    let model = idealis_model::parse(&fixture("damage.ideal")).unwrap();
    // The hits are 1, 3, 2 and 6: 9 = 6 + 3 and 9 = 6 + 2 + 1.
    agree(&model, "TwoStarsHitHarder", Verdict::Holds, None);
    agree(&model, "Total", Verdict::Holds, None);
    agree(&model, "Alive", Verdict::Violated, Some(2));
    agree(&model, "AllButOne", Verdict::Reachable, Some(3));
}

fn growing(cell: &str, key: &str, value: &str, scope: &str) -> Model {
    let source = format!(
        "enum P = X | O
data Cell = {cell}
model Growing {{
  var n: one Int
  var b: Cell -> lone {value}
  init {{ n = 0 no b }}
  behavior put(p: P) {{ update {{ b[Cell {{ x: {key}, p: p }}] = {} }} }}
  behavior up() {{ guard {{ n < 2 }} update {{ n = n + 1 }} }}
  behavior down() {{ guard {{ n > -1 }} update {{ n = n - 1 }} }}
  invariant Small {{ #keys(b) < 9 }}
  scope Int = {scope}
}}",
        if value == "P" { "p" } else { "1" }
    );
    idealis_model::parse(&source).unwrap_or_else(|error| panic!("{source}: {error:?}"))
}

/// The verdict of `Declarations` at `depth`. A checker that cannot store
/// the key may refuse the model, but a dropped row would answer `holds`.
fn fault(model: &Model, verdict: Verdict, depth: usize, may_refuse: bool) {
    for checker in CHECKERS {
        let report = check(
            model,
            "Declarations",
            &Selection::Named(checker.to_owned()),
            Default::default(),
        );
        let report = match report {
            Err(error) if may_refuse && checker == "rprob" => {
                assert!(error.to_string().contains("Cell.x"), "{error}");
                continue;
            }
            report => report.unwrap(),
        };
        let answer = serde_json::to_value(&report.answers[0]).unwrap();
        let at = match verdict {
            Verdict::Violated => &answer["depth"],
            _ => {
                assert_eq!(answer["diagnostics"][0]["kind"], "scope_exit", "{checker}");
                &answer["diagnostics"][0]["depth"]
            }
        };
        assert_eq!(
            (&report.answers[0].verdict, at),
            (&verdict, &json!(depth)),
            "{checker}: {answer}"
        );
    }
}

#[test]
fn a_key_outside_the_scope_is_not_dropped() {
    for value in ["P", "Nat"] {
        let model = growing("{ x: Int, p: P }", "n + 1", value, "-1..2");
        fault(&model, Verdict::Unknown, 3, true);
        // A negative integer in a Nat field, stored without arithmetic.
        let model = growing("{ x: Nat, p: P }", "n", value, "-1..2");
        fault(&model, Verdict::Unknown, 2, true);
    }
}

#[test]
fn a_key_that_breaks_its_where_breaks_the_declaration() {
    for value in ["P", "Nat"] {
        for scope in ["-1..2", "-1..6"] {
            let model = growing("{ x: Int, p: P } where { x < 2 }", "n", value, scope);
            fault(&model, Verdict::Violated, 3, false);
        }
    }
}

fn error(source: &str) -> String {
    idealis_model::parse(source).unwrap_err().message
}

#[test]
fn only_a_finite_record_has_a_value_for_every_key() {
    let table = |mult: &str, field: &str| {
        format!(
            "enum P = X | O\ndata K = {{ p: P, f: {field} }}\nmodel M {{\n  rel r: K -> {mult} P\n  scope Int = 0..1\n}}\n"
        )
    };
    for mult in ["one", "some"] {
        idealis_model::parse(&table(mult, "Bool")).unwrap();
        let message = error(&table(mult, "Nat"));
        assert!(
            message.contains(&format!("r: {mult}")) && message.contains("K.f"),
            "{message}"
        );
    }
    for mult in ["lone", "set"] {
        idealis_model::parse(&table(mult, "Nat")).unwrap();
    }
    // Other values are still no keys.
    let sequence = "enum P = X | O\nsequence Q = P max 2\nmodel M {\n  var r: Q -> lone P\n  init { no r }\n}\n";
    if let Err(error) = idealis_model::parse(sequence) {
        assert!(!error.message.is_empty());
    } else {
        panic!("a sequence is a key");
    }
}

#[test]
fn only_a_finite_record_is_quantified() {
    let model = |field: &str| {
        format!(
            "enum P = X | O\ndata K = {{ p: P, f: {field} }}\nmodel M {{\n  var r: K -> lone P\n  init {{ no r }}\n  invariant Empty {{ all k: K | no k.r }}\n  scope Int = 0..1\n}}\n"
        )
    };
    agree(
        &idealis_model::parse(&model("P")).unwrap(),
        "Empty",
        Verdict::Holds,
        None,
    );
    let message = error(&model("Nat"));
    assert!(
        message.contains("quantifying over K") && message.contains("keys(r)"),
        "{message}"
    );
}

#[test]
fn a_nested_record_is_a_key() {
    let model = idealis_model::parse(
        "enum P = X | O
data In = { p: P }
data Out = { a: In, q: P }
model Nested {
  var r: Out -> one Bool
  init { r = map(o: Out | false) }
  behavior mark(o: Out) { guard { o.a.p != o.q } update { r[o] = true } }
  invariant Marked { all o: Out | (o.r = true) implies o.a.p != o.q }
  reachable Both { #select(o: Out | o.r = true) = 2 }
  reachable Three { #select(o: Out | o.r = true) = 3 }
  scope Int = 0..4
}",
    )
    .unwrap();
    agree(&model, "Marked", Verdict::Holds, None);
    agree(&model, "Both", Verdict::Reachable, Some(2));
    agree(&model, "Three", Verdict::Unreachable, None);
}

#[test]
fn json_writes_a_record_key_as_its_json_text() {
    let model = idealis_model::parse(&fixture("damage.ideal")).unwrap();
    let schema: Value =
        serde_json::from_str(&idealis_model::bindings::json_schema(&model)).unwrap();
    let keys: Vec<_> = schema["$defs"]["State"]["properties"]["used"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(keys.len(), 4);
    assert!(
        keys.contains(&r#"{"kind":"Mage","star":"Two"}"#.to_owned()),
        "{keys:?}"
    );
    let validator = Validator::new(&model).unwrap();
    let state = |hp: i64, used: bool| {
        json!({"hp": hp, "used": {
            r#"{"kind":"Tank","star":"One"}"#: false,
            r#"{"kind":"Tank","star":"Two"}"#: false,
            r#"{"kind":"Mage","star":"One"}"#: false,
            r#"{"kind":"Mage","star":"Two"}"#: used,
        }})
    };
    let config = json!({"damage": {
        r#"{"kind":"Tank","star":"One"}"#: 1,
        r#"{"kind":"Tank","star":"Two"}"#: 3,
        r#"{"kind":"Mage","star":"One"}"#: 2,
        r#"{"kind":"Mage","star":"Two"}"#: 6,
    }});
    let mut session = validator.start(&config, &state(9, false)).unwrap();
    let hit = json!({"kind": "hit", "r": {"kind": "Mage", "star": "Two"}});
    assert_eq!(session.validate(&hit).unwrap(), state(3, true));
    let wrong = session.dispatch(&hit, |_| Ok((true, state(3, false))));
    assert!(wrong.is_err(), "{wrong:?}");
}

/// The operators on a relation, with a record as the key and as the value.
#[test]
fn the_relation_operators_take_record_keys() {
    let model = idealis_model::parse(
        "entity U
enum P = X | O
data K = { u: U, p: P }
model Operators {
  var s: K -> set P
  var l: K -> lone K
  init { no l all k: K | k.s = k.p }
  behavior link(a: K, b: K) { guard { no a.l a != b } update { l[a] = b } }
  behavior drop(a: K) { guard { some a.l } update { l = withoutKeys(l, a) s = s - a -> X } }
  behavior swap(p: P) {
    update { s = s ++ map(k: select(k: K | k.p = p) | k.s + p) l = l - (select(k: K | k.p = p) -> K) }
  }
  invariant NoLoop { all k: K | k.l != k }
  invariant Own { all k: K | k.p in k.s }
  reachable Cycle { some k: K | k in reachableFrom(k.l, l) }
  reachable Full { keys(l) = K }
  reachable Rows { #l = 2 }
  transition Kept { all k: K | some k.l implies some k.after(l) }
  scope U = 1
}",
    )
    .unwrap();
    // `K` has two values. `drop` of (U0, X) takes X from its own row.
    agree(&model, "NoLoop", Verdict::Holds, None);
    agree(&model, "Own", Verdict::Violated, Some(2));
    agree(&model, "Cycle", Verdict::Reachable, Some(2));
    agree(&model, "Full", Verdict::Reachable, Some(2));
    agree(&model, "Rows", Verdict::Reachable, Some(2));
    agree(&model, "Kept", Verdict::Violated, Some(2));
}

#[test]
fn a_third_column_is_answered_with_a_key_record() {
    let message = error(
        "model M {\n  enum K = A\n  enum S = B\n  rel d: K -> S -> one Nat\n  scope Int = 0..1\n}\n",
    );
    assert!(message.contains("data Key = { a: K, b: S }"), "{message}");
}

#[test]
fn a_range_field_gives_every_cell_a_mark() {
    let model = idealis_model::parse_located(&fixture("grid.ideal")).unwrap();
    for (config, size) in [("tiny", 1), ("two", 2)] {
        let model = model.model.configured(config).unwrap();
        agree(&model, "NotFull", Verdict::Violated, Some(size * size));
        agree(&model, "Row", Verdict::Reachable, Some(size));
        agree(&model, "Corner", Verdict::Reachable, Some(size - 1));
        agree(&model, "Cells", Verdict::Holds, None);
        agree(&model, "Declarations", Verdict::Holds, None);
    }
}

/// `at` steps past the ends of its range, inside and outside `scope Int`.
#[test]
fn an_integer_outside_a_range_field_breaks_the_declaration() {
    let model = |holder: &str, init: &str, store: &str, scope: &str| {
        let source = format!(
            "model Edge {{
  entity Axis = 0..2
  data Cell = {{ x: Axis }}
  data Deep = {{ cell: Cell, flag: Bool }}
  var n: one Int
  {holder}
  init {{ n = 0 {init} }}
  behavior up() {{ guard {{ n < 3 }} update {{ n = n + 1 }} }}
  behavior go() {{ update {{ {store} }} }}
  invariant Small {{ n < 9 }}
  scope Int = {scope}
}}"
        );
        idealis_model::parse(&source).unwrap_or_else(|error| panic!("{source}: {error:?}"))
    };
    let cell = "Cell { x: n + 1 }";
    for scope in ["-1..3", "-2..7"] {
        for (holder, init, store) in [
            (
                "var a: one Cell",
                "a = Cell { x: 0 }",
                format!("a = {cell}"),
            ),
            ("var a: lone Cell", "no a", format!("a = {cell}")),
            ("var a: set Cell", "no a", format!("a = a + {cell}")),
            (
                "var a: one Deep",
                "a = Deep { cell: Cell { x: 0 }, flag: false }",
                format!("a = Deep {{ cell: {cell}, flag: true }}"),
            ),
            (
                "var a: Bool -> lone Cell",
                "no a",
                format!("a[true] = {cell}"),
            ),
        ] {
            // n = 2, then x = 3.
            fault(
                &model(holder, init, &store, scope),
                Verdict::Violated,
                3,
                false,
            );
        }
        // A key: rprob refuses a computed one and takes a stored one.
        let holder = "var a: Cell -> lone Bool";
        fault(
            &model(holder, "no a", &format!("a[{cell}] = true"), scope),
            Verdict::Violated,
            3,
            true,
        );
        fault(
            &model(holder, "no a", "a[Cell { x: n }] = true", scope),
            Verdict::Violated,
            4,
            true,
        );
    }
    // One step past the scope and the range at once.
    fault(
        &model(
            "var a: one Cell",
            "a = Cell { x: 0 }",
            "a = Cell { x: a.x - 1 }",
            "0..3",
        ),
        Verdict::Violated,
        1,
        false,
    );
}

fn mixed(x: &str, n: &str, scope: &str) -> Model {
    idealis_model::parse(&format!(
        "model Mixed {{
  entity Axis = 0..1
  data P = {{ x: Axis, n: Nat }}
  var k: one Nat
  var a: one P
  init {{ k = 0 a = P {{ x: 0, n: 0 }} }}
  behavior up() {{ guard {{ k < 3 }} update {{ k = k + 1 }} }}
  behavior go() {{ update {{ a = P {{ x: {x}, n: {n} }} }} }}
  invariant I {{ k < 9 }}
  scope Int = {scope}
}}"
    ))
    .unwrap()
}

/// The scope decides first: a `Nat` beside the range leaves it.
#[test]
fn a_record_may_mix_a_range_and_a_scope_integer() {
    for (x, n, scope, verdict, depth) in [
        ("k + 1", "0", "0..3", Verdict::Violated, 2),
        ("0", "k + 1", "0..3", Verdict::Unknown, 4),
        ("a.x", "k - 1", "0..3", Verdict::Unknown, 1),
        ("k + 4", "k + 4", "0..3", Verdict::Unknown, 1),
        // A negative Nat leaves the scope even where `scope Int` holds it.
        ("k + 2", "0 - 1", "-1..3", Verdict::Unknown, 1),
    ] {
        fault(&mixed(x, n, scope), verdict, depth, false);
    }
}

/// A value beside a range key leaves the scope, not the range.
#[test]
fn a_value_beside_a_range_key_leaves_the_scope() {
    let model = idealis_model::parse(
        "model Table {
  entity Month = 0..1
  var n: one Nat
  var paid: Month -> lone Nat
  init { n = 0 no paid }
  behavior pay(m: Month) { update { paid[m] = n + 1 } }
  behavior up() { guard { n < 3 } update { n = n + 1 } }
  invariant I { n < 9 }
  scope Int = 0..3
}",
    )
    .unwrap();
    fault(&model, Verdict::Unknown, 4, false);
}

/// A range may lie outside `scope Int`; rprob refuses it.
#[test]
fn a_range_field_may_leave_the_scope() {
    let model = idealis_model::parse(
        "model Far {
  entity Axis = 5..7
  data Cell = { x: Axis }
  var a: one Cell
  init { a = Cell { x: 5 } }
  behavior go(c: Cell) { guard { c.x > a.x } update { a = c } }
  invariant Below { a.x < 7 }
  scope Int = 0..3
}",
    )
    .unwrap();
    for checker in ["reference", "explicit"] {
        assert_eq!(
            answer(&model, "Below", checker),
            (Verdict::Violated, Some(1))
        );
        assert_eq!(
            answer(&model, "Declarations", checker),
            (Verdict::Holds, None)
        );
    }
}

#[test]
fn json_reads_and_writes_range_fields() {
    let model = idealis_model::parse_located(&fixture("grid.ideal")).unwrap();
    let model = model.model.configured("two").unwrap();
    let schema: Value =
        serde_json::from_str(&idealis_model::bindings::json_schema(&model)).unwrap();
    let keys = schema["$defs"]["State"]["properties"]["board"]["properties"]
        .as_object()
        .unwrap();
    assert_eq!(keys.len(), 4);
    assert!(keys.contains_key(r#"{"x":0,"y":1}"#), "{keys:?}");
    let validator = Validator::new(&model).unwrap();
    let state = |x: i64, mark: &str| {
        json!({"at": {"x": x, "y": 0}, "board": {
            r#"{"x":0,"y":0}"#: "Blank", r#"{"x":0,"y":1}"#: mark,
            r#"{"x":1,"y":0}"#: "Blank", r#"{"x":1,"y":1}"#: "Blank",
        }})
    };
    let session = validator
        .start(&json!({"size": 2}), &state(0, "Blank"))
        .unwrap();
    assert_eq!(
        session.validate(&json!({"kind": "right"})).unwrap(),
        state(1, "Blank")
    );
    let put = |y: i64| json!({"kind": "put", "c": {"x": 0, "y": y}, "m": "X"});
    assert_eq!(session.validate(&put(1)).unwrap(), state(0, "X"));
    assert!(session.validate(&put(2)).is_err());
    let ir = idealis_check::ir::to_ir(&model).unwrap();
    let text = serde_json::to_string(&ir).unwrap();
    let (read, _) = idealis_check::ir::parse(&text).unwrap();
    agree(&read, "Corner", Verdict::Reachable, Some(1));
}
