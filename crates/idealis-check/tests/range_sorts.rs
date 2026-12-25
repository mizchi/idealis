// Integer range sorts `entity Month = 1..maxMonth` (#271), checked against the
// enum-plus-index encoding of the same model.
use std::path::{Path, PathBuf};
use std::process::Command;

fn write(name: &str, source: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("range-sorts-{name}-{}", std::process::id()));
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

/// Each checker's verdict, coverage and depth for one question of one
/// config (`""` for a model without configs), and the reason of each
/// unsupported checker, sorted by checker.
fn outcomes(report: &serde_json::Value, config: &str, question: &str) -> Vec<String> {
    let entry = report
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| {
            entry["question"] == question && entry["config"].as_str().unwrap_or("") == config
        })
        .unwrap_or_else(|| panic!("no {config} {question} in {report}"));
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

fn verdict(lines: &[String], checker: &str) -> String {
    lines
        .iter()
        .find(|line| line.starts_with(&format!("{checker} ")))
        .unwrap_or_else(|| panic!("no {checker} answer in {lines:?}"))
        .clone()
}

const BODY: &str = "rel amount: Month -> one Nat
var now: one Month
var pub: set Month
var pm: Month -> lone Month
behavior publish(m: Month) { guard { m = now, m not in pub } update { pub = union(pub, m) } }
behavior pay(k: Month) { guard { k in pub, no k.pm } update { pm = pm ++ k -> now } }
behavior advance() { guard { ADVANCE_GUARD } update { now = ADVANCE } }
derive unpaid = select(k: Month | LESS(k, now) and k in pub and no k.pm)
invariant PaidAfterPublish { all k: Month | some k.pm implies LESS_EQUAL(k, k.pm) }
reachable LateDebt { sum(k: unpaid | k.amount) >= 3 }
invariant NoTwoLate { #unpaid < 2 }
invariant Size { #Month = maxMonth }
reachable AllPaid { all k: Month | some k.pm }
reachable LatestPublished { LATEST }
";

/// The model with `entity Month = 1..maxMonth` and one config per end.
fn range_model(advance_guard: &str, advance: &str) -> String {
    format!(
        "model Billing {{
  rel maxMonth: one Nat
  entity Month = 1..maxMonth
  fact {{ all m: Month | m.amount = m }}
  init {{ now = 1, no pub, no pm }}
  {}config two {{ maxMonth = 2 }}
  config three {{ maxMonth = 3 }}
  scope Int = 0..3, steps = 8
}}\n",
        BODY.replace("ADVANCE_GUARD", advance_guard)
            .replace("ADVANCE", advance)
            .replace("LESS_EQUAL(k, k.pm)", "k <= k.pm")
            .replace("LESS(k, now)", "k < now")
            .replace("LATEST", "some pub and max(pub) = maxMonth")
    )
}

/// The same model as an enum of `months` members with a pinned index.
fn enum_model(months: usize, advance_guard: &str, advance: &str) -> String {
    let members: Vec<String> = (1..=months).map(|month| format!("M{month}")).collect();
    let pins: Vec<String> = (1..=months)
        .map(|month| format!("M{month}.index = {month}"))
        .collect();
    format!(
        "model Billing {{
  enum Month = {}
  rel index: Month -> one Nat
  fact {{ {} }}
  rel maxMonth: one Nat
  fact {{ maxMonth = {months} }}
  fact {{ all m: Month | m.amount = m.index }}
  init {{ now = M1, no pub, no pm }}
  {}scope Int = 0..3, steps = 8
}}\n",
        members.join(" | "),
        pins.join(", "),
        BODY.replace("ADVANCE_GUARD", advance_guard)
            .replace("ADVANCE", advance)
            .replace("LESS_EQUAL(k, k.pm)", "k.index <= k.pm.index")
            .replace("LESS(k, now)", "k.index < now.index")
            .replace("LATEST", "some k: pub | k.index = maxMonth")
    )
}

const QUESTIONS: &[&str] = &[
    "PaidAfterPublish",
    "LateDebt",
    "NoTwoLate",
    "Size",
    "AllPaid",
    "LatestPublished",
    "Declarations",
];

/// SAT refuses both models, but for the first construct it meets: a range
/// sort's `max` and the enum's integer index give different reasons, so only
/// whether it refuses is compared.
fn compared(lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .map(|line| match line.strip_prefix("sat unsupported: ") {
            Some(_) => "sat unsupported".to_owned(),
            None => line,
        })
        .collect()
}

/// Every question of each config answers like the enum model of the same
/// size, and reference, explicit and rprob answer each of them, definitely
/// when `definite` (a broken declaration leaves the other checks unknown).
fn assert_matches_enum(name: &str, range: &str, enums: [&str; 2], definite: bool) {
    let range = report(&write(&format!("{name}-range"), range));
    for (config, hand) in ["two", "three"].into_iter().zip(enums) {
        let hand = report(&write(&format!("{name}-{config}"), hand));
        for question in QUESTIONS {
            let observed = compared(outcomes(&range, config, question));
            assert_eq!(
                observed,
                compared(outcomes(&hand, "", question)),
                "{config} {question}"
            );
            for checker in ["reference", "explicit", "rprob"] {
                let line = verdict(&observed, checker);
                assert!(!line.contains("unsupported"), "{config} {question}: {line}");
                assert!(
                    !definite || !line.contains(" unknown "),
                    "{config} {question}: {line}"
                );
            }
        }
    }
}

#[test]
fn a_range_sort_answers_like_the_enum_with_an_index() {
    assert_matches_enum(
        "billing",
        &range_model("now < maxMonth", "now + 1"),
        [
            &enum_model(
                2,
                "now.index < maxMonth",
                "select(x: Month | x.index = now.index + 1)",
            ),
            &enum_model(
                3,
                "now.index < maxMonth",
                "select(x: Month | x.index = now.index + 1)",
            ),
        ],
        true,
    );
}

#[test]
fn the_pinned_end_sets_the_domain_per_config() {
    let range = report(&write("domain", &range_model("now < maxMonth", "now + 1")));
    // Two months leave at most one month unpaid before the current one;
    // three months can leave two.
    assert!(
        verdict(&outcomes(&range, "two", "NoTwoLate"), "reference").starts_with("reference holds ")
    );
    assert!(
        verdict(&outcomes(&range, "three", "NoTwoLate"), "reference")
            .starts_with("reference violated ")
    );
    for config in ["two", "three"] {
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&outcomes(&range, config, "Size"), checker);
            assert!(
                line.starts_with(&format!("{checker} holds ")),
                "{config}: {line}"
            );
        }
    }
}

#[test]
fn a_value_beyond_the_range_breaks_the_declaration() {
    // An unguarded successor leaves the months like the enum's empty
    // selection breaks `one Month`.
    assert_matches_enum(
        "beyond",
        &range_model("now >= 1", "now + 1"),
        [
            &enum_model(
                2,
                "now.index >= 1",
                "select(x: Month | x.index = now.index + 1)",
            ),
            &enum_model(
                3,
                "now.index >= 1",
                "select(x: Month | x.index = now.index + 1)",
            ),
        ],
        false,
    );
    let range = report(&write(
        "beyond-verdict",
        &range_model("now >= 1", "now + 1"),
    ));
    for config in ["two", "three"] {
        for checker in ["reference", "explicit", "rprob"] {
            let line = verdict(&outcomes(&range, config, "Declarations"), checker);
            assert!(
                line.starts_with(&format!("{checker} violated ")),
                "{config}: {line}"
            );
        }
    }
}

fn answers(path: &Path, question: &str) -> Vec<String> {
    outcomes(&report(path), "", question)
}

#[test]
fn literal_and_derived_ends_bound_negative_integers() {
    let path = write(
        "delta",
        "model Steps {
  derive top = 1
  entity Delta = -top..top
  var d: one Delta
  var seen: set Delta
  init { d = 0 and no seen }
  behavior up() { update { d = d + 1 } }
  behavior down() { guard { d > -top } update { d = d - 1 } }
  behavior mark(x: Delta) { guard { x < d } update { seen = union(seen, x) } }
  reachable Low { d = -1 }
  reachable Marked { some x: seen | x = -1 }
  invariant Small { #Delta = 3 }
  scope Int = -2..2
}\n",
    );
    for (question, expected) in [
        ("Low", "reachable coverage={\"kind\":\"complete\"} depth=1"),
        (
            "Marked",
            "reachable coverage={\"kind\":\"complete\"} depth=1",
        ),
        (
            "Declarations",
            "violated coverage={\"kind\":\"complete\"} depth=2",
        ),
    ] {
        let lines = answers(&path, question);
        for checker in ["reference", "explicit", "rprob"] {
            assert_eq!(
                verdict(&lines, checker),
                format!("{checker} {expected}"),
                "{question}"
            );
        }
    }
    // A broken declaration leaves the search incomplete.
    let lines = answers(&path, "Small");
    for checker in ["reference", "explicit", "rprob"] {
        assert!(
            verdict(&lines, checker).starts_with(&format!("{checker} unknown ")),
            "{lines:?}"
        );
    }
}

#[test]
fn rprob_refuses_a_range_beyond_the_scope() {
    // Reference and explicit bind range atoms beyond the scope, as for
    // `lo..hi` (#267); rprob stores integers as bits of the scope.
    let path = write(
        "wide",
        "model Wide {
  entity Day = 1..5
  var d: one Day
  init { d = 1 }
  behavior next() { guard { d < 5 } update { d = d + 1 } }
  reachable Last { d = 5 }
  scope Int = 0..3
}\n",
    );
    let lines = answers(&path, "Last");
    for checker in ["reference", "explicit"] {
        assert!(
            verdict(&lines, checker).starts_with(&format!("{checker} reachable ")),
            "{lines:?}"
        );
    }
    assert_eq!(
        verdict(&lines, "rprob"),
        "rprob unsupported: entity Day = 1..5 leaves the scope Int: rprob stores integers as bits of the scope"
    );
}

#[test]
fn range_sorts_report_their_errors() {
    for (name, source, needle) in [
        (
            "unpinned",
            "model M {\n  rel k: one Nat\n  entity S = 1..k\n  var x: one S\n  init { x = 1 }\n  scope Int = 0..3\n}\n",
            "3:3: Type: entity S = lo..hi: each end is fixed before any state: an integer literal, a rel that a fact or every config pins with rel = value, or +, -, *, / and % of these, directly or through a derive",
        ),
        (
            // `max` and `min` are not resolved for an end (#271 review).
            "max",
            "model M {\n  derive top = max({2, 3})\n  entity S = 1..top\n  var x: one S\n  init { x = 1 }\n  scope Int = 0..3\n}\n",
            "3:3: Type: entity S = lo..hi: each end is fixed before any state",
        ),
        (
            // `x + 1` may be 4, and an expanded derive has no state to check
            // it against (#438).
            "argument",
            "model M {\n  entity S = 1..3\n  derive gap(m: S, n: S) = n - m\n  var x: one S\n  init { x = 1 }\n  invariant G { gap(x, x + 1) = 1 }\n  scope Int = 0..4\n}\n",
            "gap: argument 2 is Set[Int], but n is Set[S]; check that it is in S first, or declare n: Int to pass any integer",
        ),
        (
            "config",
            "model M {\n  rel k: one Nat\n  entity S = 1..k\n  var x: one S\n  init { x = 1 }\n  config a { k = 2 }\n  config b { }\n  scope Int = 0..3\n}\n",
            "config b: entity S = lo..hi: each end",
        ),
        (
            "var",
            "model M {\n  var k: one Nat\n  entity S = 1..k\n  init { k = 1 }\n  scope Int = 0..3\n}\n",
            "cannot read the var k",
        ),
        (
            "shape",
            "model M {\n  entity S = 3\n  scope Int = 0..3\n}\n",
            "entity S = lo..hi: a sort of integers is a range",
        ),
        (
            "field",
            "model M {\n  entity S = 1..2\n  sequence R = S, max = 2\n  var r: one R\n  scope Int = 0..3\n}\n",
            "R: the range sort S is not an element or payload type",
        ),
        (
            "scope",
            "model M {\n  entity S = 1..2\n  var x: one S\n}\n",
            "entity S = lo..hi needs a scope Int = lo..hi",
        ),
        (
            "large",
            "model M {\n  entity S = 1..70000\n  scope Int = 0..3\n}\n",
            "at most 65536 consecutive integers",
        ),
        (
            // A key written as a number has a row to read (#433).
            "key",
            "model M {\n  entity S = 1..3\n  var on: S -> lone Bool\n  init { no on }\n  invariant A { 4.on != true }\n  scope Int = 0..4\n}\n",
            "5:17: Type: 4 is outside entity S = 1..3, so no row has this key",
        ),
        (
            "row",
            "model M {\n  entity S = 1..3\n  var on: S -> lone Bool\n  init { no on }\n  behavior b() {\n    update { on[4] = true }\n  }\n  scope Int = 0..4\n}\n",
            "4 is outside entity S = 1..3, so no row has this key",
        ),
        (
            "bindings",
            "model M {\n  entity S = 1..2\n  var x: one S\n  init { x = 1 }\n  scope Int = 0..3\n}\n",
            "",
        ),
    ] {
        let path = write(name, source);
        if name == "bindings" {
            let (code, _, stderr) = run(&["generate", path.to_str().unwrap(), "typescript"]);
            assert_eq!(code, Some(2), "{stderr}");
            assert!(
                stderr.contains(
                    "range sort S: typescript bindings have no type for integer atoms yet"
                ),
                "{stderr}"
            );
            continue;
        }
        let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
        assert_eq!(code, Some(2), "{name}: {stdout}{stderr}");
        assert!(stderr.contains(needle), "{name}: {stderr}");
    }
}

#[test]
fn range_sorts_survive_the_ir() {
    let path = write("ir", &range_model("now < maxMonth", "now + 1"));
    let (code, ir, stderr) = run(&[
        "generate",
        path.to_str().unwrap(),
        "ir",
        "--config",
        "three",
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(ir.contains("\"ranges\""), "{ir}");
    let json = path.with_extension("json");
    std::fs::write(&json, &ir).unwrap();
    let (source, loaded) = (report(&path), report(&json));
    for question in QUESTIONS {
        assert_eq!(
            outcomes(&source, "three", question),
            outcomes(&loaded, "", question),
            "{question}"
        );
    }
}

#[test]
fn a_universe_beyond_one_row_keeps_range_relations() {
    // `scope Int = 0..8` has more atoms than one row of rprob's dense
    // layout, so its relations use the sparse layout. A successor outside
    // the range inside the scope (1..3) and outside the scope (6..8) both
    // break the declaration, as in the reference.
    for (range, first) in [("1..3", 1), ("6..8", 6)] {
        let path = write(
            &format!("sparse-{first}"),
            &format!(
                "model K {{
  entity Month = {range}
  var link: Month -> lone Month
  var cur: one Month
  init {{ no link and cur = {first} }}
  behavior back(k: Month) {{ guard {{ k < 8 }} update {{ link = link ++ k -> (k + 1) }} }}
  behavior over(k: Month) {{ update {{ link = link ++ k -> (k + 1) }} }}
  behavior step() {{ update {{ cur = cur + 1 }} }}
  reachable Two {{ #link = 2 }}
  scope Int = 0..8
}}\n"
            ),
        );
        for (question, expected) in [("Two", "reachable"), ("Declarations", "violated")] {
            let lines = answers(&path, question);
            let reference = verdict(&lines, "reference");
            assert!(
                reference.starts_with(&format!("reference {expected} ")),
                "{range}: {lines:?}"
            );
            for checker in ["explicit", "rprob"] {
                assert_eq!(
                    verdict(&lines, checker).strip_prefix(checker),
                    reference.strip_prefix("reference"),
                    "{range} {question}"
                );
            }
        }
    }
}

#[test]
fn an_integer_outside_the_range_breaks_the_declaration_in_every_column() {
    // An integer of the scope outside `Month = 1..2` (#271 review): as the
    // key or the value of a binary relation, and as an element of a set,
    // in rprob's dense layout (0..3) and its sparse layout (0..8).
    for (name, var, update) in [
        ("key", "var pm: Month -> lone Nat", "pm = pm ++ k -> 0"),
        (
            "key-range",
            "var pm: Month -> lone Month",
            "pm = pm ++ k -> 1",
        ),
        ("value", "var pm: Month -> lone Month", "pm = pm ++ 1 -> k"),
        ("set", "var pm: set Month", "pm = union(pm, k)"),
    ] {
        for scope in ["0..3", "0..8"] {
            let path = write(
                &format!("column-{name}-{}", &scope[3..]),
                &format!(
                    "model Column {{
  entity Month = 1..2
  {var}
  init {{ no pm }}
  behavior put(k: Nat) {{ guard {{ no pm }} update {{ {update} }} }}
  reachable Stored {{ some pm }}
  scope Int = {scope}, steps = 4
}}\n"
                ),
            );
            for (question, expected) in [
                (
                    "Declarations",
                    "violated coverage={\"kind\":\"complete\"} depth=1",
                ),
                (
                    "Stored",
                    "reachable coverage={\"kind\":\"complete\"} depth=1",
                ),
            ] {
                let lines = answers(&path, question);
                for checker in ["reference", "explicit", "rprob"] {
                    assert_eq!(
                        verdict(&lines, checker),
                        format!("{checker} {expected}"),
                        "{name} {scope} {question}: {lines:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn an_initial_value_outside_the_range_leaves_no_initial_state() {
    let path = write(
        "initial",
        "model Initial {
  entity Month = 1..2
  var now: one Month
  init { now = 3 }
  reachable Start { now = 3 }
  scope Int = 0..3, steps = 2
}\n",
    );
    for question in ["Start", "Declarations"] {
        let lines = answers(&path, question);
        for checker in ["reference", "explicit", "rprob"] {
            assert!(
                verdict(&lines, checker).starts_with(&format!("{checker} empty ")),
                "{question}: {lines:?}"
            );
        }
    }
}

/// `validate` reads a range sort's values, arguments and relation keys as
/// integers, as the reference evaluator holds them (#335 review): `0` for
/// `d`, `-1` for `x`, and the keys `"1"` and `"2"` of `amount`.
#[test]
fn validate_reads_range_sorted_values_and_keys() {
    fn validate(path: &Path, request: &str, flags: &[&str]) -> (Option<i32>, String, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .args(["validate", path.to_str().unwrap(), "-"])
            .args(flags)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(request.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }
    let delta = write(
        "validate-delta",
        "model Steps {
  entity Delta = -1..1
  var d: one Delta
  var seen: set Delta
  init { d = 0 and no seen }
  behavior mark(x: Delta) { guard { x < d } update { seen = union(seen, x) } }
  scope Int = -2..2
}\n",
    );
    let (code, stdout, stderr) = validate(
        &delta,
        r#"{"config":{},"initial":{"d":0,"seen":[]},"command":{"kind":"mark","x":-1}}"#,
        &[],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stdout.trim(), r#"{"state":{"d":0,"seen":[-1]}}"#);
    // `-2` is in the integer scope, not in `Delta`.
    let (code, _, stderr) = validate(
        &delta,
        r#"{"config":{},"initial":{"d":0,"seen":[]},"command":{"kind":"mark","x":-2}}"#,
        &[],
    );
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("invalid input"), "{stderr}");

    let billing = write(
        "validate-billing",
        &range_model("now < maxMonth", "now + 1"),
    );
    let (code, stdout, stderr) = validate(
        &billing,
        r#"{"config":{"maxMonth":2,"amount":{"1":1,"2":2}},"initial":{"now":1,"pub":[],"pm":{"1":null,"2":null}},"command":{"kind":"publish","m":1}}"#,
        &["--config", "two"],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        stdout.trim(),
        r#"{"state":{"now":1,"pm":{"1":null,"2":null},"pub":[1]}}"#
    );
}

/// `=` and `!=` after a left side that starts with a number (#431): each
/// checker answers as for the same comparison with that side in parentheses,
/// or as the right side.
#[test]
fn a_comparison_may_start_with_a_key_written_as_a_number() {
    let model = |formula: &str| {
        format!(
            "model Shelf {{
  entity Slot = 1..3
  enum Item = Tea | Rice
  data Box = {{ item: Item, full: Bool }}
  var held: Slot -> one Item
  var spare: Slot -> lone Item
  var kinds: Slot -> set Item
  var box: Slot -> one Box
  var on: Slot -> one Bool
  var count: Slot -> lone Nat
  var counts: set Nat
  var near: Slot -> set Slot
  init {{
    held = Slot -> Tea, no spare, no kinds, box = Slot -> Box {{ item: Tea, full: false }}
    on = Slot -> false, no count, no counts, no near
  }}
  behavior put(to: Slot, item: Item) {{
    update {{
      held[to] = item
      spare[to] = item
      kinds = kinds + to -> item
      box[to] = Box {{ item: item, full: true }}
      on[to] = true
      count[to] = 2
      counts = {{0, 2}}
      near = near + to -> 1 + to -> 2
    }}
  }}
  invariant I {{ {formula} }}
  scope Int = 0..3
}}\n"
        )
    };
    for (index, (new, old)) in [
        ("1.held = Tea", "Tea = 1.held"),
        ("1.held = 2.held", "(1.held) = 2.held"),
        ("1.spare != Rice", "Rice != 1.spare"),
        ("1.spare = none", "no 1.spare"),
        (
            "1.kinds = none or 2.kinds != {Tea, Rice}",
            "no 1.kinds or {Tea, Rice} != 2.kinds",
        ),
        (
            "1.box != Box { item: Rice, full: true }",
            "Box { item: Rice, full: true } != 1.box",
        ),
        ("1.box.item != Rice", "Rice != 1.box.item"),
        ("not 1.on", "(1.on) = false"),
        ("1.count = none", "no 1.count"),
        (
            "some 1.count implies 2 != 1.count",
            "some 1.count implies (1.count) != 2",
        ),
        ("#counts != 0", "0 = #counts implies false"),
        ("1.near != {1, 2}", "{1, 2} != 1.near"),
        ("0 = counts or no counts", "counts = 0 or no counts"),
    ]
    .into_iter()
    .enumerate()
    {
        let answers = |form: &str, formula: &str| {
            let path = write(&format!("number-{index}-{form}"), &model(formula));
            outcomes(&report(&path), "", "I")
        };
        let written = answers("new", new);
        assert_eq!(written, answers("old", old), "{new}");
        let reference = verdict(&written, "reference");
        assert!(
            reference.starts_with("reference violated"),
            "{new}: {reference}"
        );
        // The IR is checked again when it is read.
        let checked = idealis_model::parse(&model(new)).unwrap();
        let ir = idealis_check::ir::to_ir(&checked).unwrap();
        let read = idealis_check::ir::from_ir(&ir).unwrap();
        assert_eq!(idealis_check::ir::to_ir(&read).unwrap(), ir, "{new}");
    }
}

/// A config may pin the ends so that a number has no row in it (#433): the
/// formula asks with `some`, and the IR of each config is read again.
#[test]
fn a_config_may_leave_out_the_row_of_a_number() {
    let model = |counted: &str, held: &str, rest: &str| {
        format!(
            "model Shelf {{
  rel last: one Nat
  entity Slot = 1..last
  enum Item = Tea | Rice
  var held: Slot -> one Item
  var count: Slot -> one Nat
  init {{ held = Slot -> Tea, count = Slot -> 0 }}
  behavior put(to: Slot) {{ update {{ held[to] = Rice count[to] = 1 }} }}
  invariant Counted {{ {counted} }}
  invariant Held {{ {held} }}
  invariant Rest {{ {rest} }}
  config two {{ last = 2 }}
  config three {{ last = 3 }}
  scope Int = 0..3
}}\n"
        )
    };
    let numbered = model(
        "some 3.count implies 3.count = 0",
        "3.held != Tea",
        "3.(held - 1 -> Tea) != Tea",
    );
    let written = report(&write("number-config", &numbered));
    let quantified = report(&write(
        "number-config-quantified",
        &model(
            "all s: Slot | s = 3 implies s.count = 0",
            "all s: Slot | s = 3 implies s.held != Tea",
            "all s: Slot | s = 3 implies s.(held - 1 -> Tea) != Tea",
        ),
    ));
    for config in ["two", "three"] {
        for question in ["Counted", "Held", "Rest"] {
            let lines = outcomes(&written, config, question);
            assert_eq!(
                lines,
                outcomes(&quantified, config, question),
                "{config} {question}"
            );
            let expected = if config == "two" { "holds" } else { "violated" };
            for checker in ["reference", "explicit", "rprob"] {
                let line = verdict(&lines, checker);
                assert!(
                    line.starts_with(&format!("{checker} {expected} ")),
                    "{config} {question}: {line}"
                );
            }
        }
        let model = idealis_model::parse(&numbered).unwrap();
        let ir = idealis_check::ir::to_ir(&model.configured(config).unwrap()).unwrap();
        let read = idealis_check::ir::from_ir(&ir).unwrap();
        assert_eq!(idealis_check::ir::to_ir(&read).unwrap(), ir, "{config}");
    }
}

/// The keys of a relation built with pairs of integers are in the range when
/// those of its parts are (#435): a comparison of integers reads their rows,
/// as it does when each value of the sort is asked first.
#[test]
fn the_keys_of_a_relation_built_with_pairs_have_rows() {
    let model = |formula: &str| {
        format!(
            "model Shelf {{
  entity Slot = 1..3
  enum Item = Tea | Rice
  var spare: Slot -> lone Item
  var count: Slot -> one Nat
  init {{ no spare, count = Slot -> 0 }}
  behavior put(to: Slot) {{
    guard {{ no to.spare }}
    update {{ spare[to] = Tea count[to] = 1 }}
  }}
  invariant Counted {{ {formula} }}
  scope Int = 0..3, steps = 3
}}\n"
        )
    };
    let mut verdicts = Vec::new();
    for (index, (relation, formula)) in [
        ("spare - 1 -> Tea", "s.count = 1 and s.count < 2"),
        ("spare - 1 -> Tea", "s.count < 1"),
        ("spare & {1, 2} -> Tea", "s.count > 0"),
        ("spare + 1 -> Tea", "s.count > 0"),
        ("spare ++ {2, 3} -> Rice", "s.count < 1"),
        ("withoutKeys(spare + 1 -> Tea, 1)", "s.count > 0"),
    ]
    .into_iter()
    .enumerate()
    {
        let bound = model(&format!("all s: keys({relation}) | {formula}"));
        let asked = model(&format!(
            "all s: Slot | some s.({relation}) implies ({formula})"
        ));
        let lines = answers(&write(&format!("pair-keys-{index}"), &bound), "Counted");
        assert_eq!(
            lines,
            answers(
                &write(&format!("pair-keys-asked-{index}"), &asked),
                "Counted"
            ),
            "{relation} | {formula}"
        );
        let reference = verdict(&lines, "reference");
        let explicit = verdict(&lines, "explicit");
        assert_eq!(
            reference.split(' ').nth(1),
            explicit.split(' ').nth(1),
            "{relation} | {formula}"
        );
        verdicts.push(reference.split(' ').nth(1).unwrap().to_owned());

        let ir = idealis_check::ir::to_ir(&idealis_model::parse(&bound).unwrap()).unwrap();
        let read = idealis_check::ir::from_ir(&ir).unwrap();
        assert_eq!(idealis_check::ir::to_ir(&read).unwrap(), ir, "{relation}");
    }
    assert_eq!(
        verdicts,
        [
            "holds", "violated", "holds", "violated", "violated", "holds"
        ]
    );
}

/// Each value of a range within another reads its row there (#437), as the
/// row of the equal value of the wider range.
#[test]
fn a_range_within_another_answers_like_its_equal_value() {
    let model = |ends: &str, formula: &str| {
        format!(
            "model Shelf {{
  {ends}
  enum Item = Tea | Rice
  var spare: Slot -> lone Item
  var tally: Wide -> one Nat
  var count: Slot -> one Nat
  init {{ no spare, tally = Wide -> 0, count = Slot -> 0 }}
  behavior add(to: Slot) {{
    guard {{ to.tally < 2 }}
    update {{ tally[to] = to.tally + 1 spare[to] = Tea count[to] = 1 }}
  }}
  behavior top() {{ guard {{ 5.tally < 1 }} update {{ tally[5] = 1 }} }}
  invariant Counted {{ {formula} }}
  scope Int = 0..5, steps = 4
}}\n"
        )
    };
    let two = "entity Slot = 1..2\n  entity Wide = 1..5";
    let mut verdicts = Vec::new();
    for (index, (ends, short, long)) in [
        (
            two,
            "all s: Slot | s.tally < 3",
            "all s: Slot | all w: Wide | w = s implies w.tally < 3",
        ),
        (
            two,
            "all s: Slot | s.tally < 2",
            "all s: Slot | all w: Wide | w = s implies w.tally < 2",
        ),
        (
            "derive last = 2\n  entity Slot = 1..last\n  entity Wide = last - 2..last + 3",
            "all s: keys(spare) | s.tally > 0",
            "all w: Wide | w in keys(spare) implies w.tally > 0",
        ),
        (
            two,
            "all s: keys(spare + 5 -> Tea) | s.tally > 0",
            "all w: Wide | w in keys(spare) or w = 5 implies w.tally > 0",
        ),
        (
            two,
            "sum(s: Slot | s.tally) < 4",
            "sum(w: 1..2 | w.tally) < 4",
        ),
        (
            two,
            "5.(count ++ tally) < 2 and 2.(count ++ tally) < 3",
            "5.tally < 2 and 2.tally < 3",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let source = model(ends, short);
        let lines = answers(&write(&format!("within-{index}"), &source), "Counted");
        assert_eq!(
            lines,
            answers(
                &write(&format!("within-long-{index}"), &model(ends, long)),
                "Counted"
            ),
            "{short}"
        );
        let reference = verdict(&lines, "reference");
        let explicit = verdict(&lines, "explicit");
        assert_eq!(
            reference.split(' ').nth(1),
            explicit.split(' ').nth(1),
            "{short}"
        );
        verdicts.push(reference.split(' ').nth(1).unwrap().to_owned());

        let ir = idealis_check::ir::to_ir(&idealis_model::parse(&source).unwrap()).unwrap();
        let read = idealis_check::ir::from_ir(&ir).unwrap();
        assert_eq!(idealis_check::ir::to_ir(&read).unwrap(), ir, "{short}");
    }
    assert_eq!(
        verdicts,
        [
            "holds", "violated", "holds", "violated", "violated", "holds"
        ]
    );
}

/// A key computed from fixed numbers reads the row of its value (#439).
#[test]
fn a_key_computed_from_fixed_numbers_answers_like_its_value() {
    let model = |formula: &str, update: &str| {
        format!(
            "model Shelf {{
  derive last = 3
  rel step: one Nat
  fact {{ step = 2 }}
  entity Slot = 1..last
  enum Item = Tea | Rice
  var spare: Slot -> lone Item
  var count: Slot -> one Nat
  init {{ no spare, count = Slot -> 0 }}
  behavior add(to: Slot) {{
    guard {{ to.count < 2 }}
    update {{ count[to] = to.count + 1 spare[to] = Tea }}
  }}
  behavior copy() {{ update {{ {update} }} }}
  invariant Counted {{ {formula} }}
  scope Int = 0..5, steps = 4
}}\n"
        )
    };
    let copied = "count[last - 1] = (last - step).count";
    let mut verdicts = Vec::new();
    for (index, (formula, value)) in [
        ("(last - 1).count < 3", "2.count < 3"),
        ("(last - 1).count + step.count < 4", "2.count + 2.count < 4"),
        ("(last - 1).spare = none", "2.spare = none"),
        (
            "sum(s: {1, last - 1} | s.count) < 5",
            "sum(s: {1, 2} | s.count) < 5",
        ),
        (
            "all s: keys(spare + (last - 1) -> Tea) | s.count > 0",
            "all s: keys(spare + 2 -> Tea) | s.count > 0",
        ),
        (
            "5.(spare + (last + step) -> Tea) = Tea",
            "5.(spare + 5 -> Tea) = Tea",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let source = model(formula, copied);
        let computed = answers(&write(&format!("fixed-{index}"), &source), "Counted");
        let written = answers(
            &write(
                &format!("fixed-value-{index}"),
                &model(value, "count[2] = 1.count"),
            ),
            "Counted",
        );
        for checker in ["reference", "explicit"] {
            assert_eq!(
                verdict(&computed, checker),
                verdict(&written, checker),
                "{formula}"
            );
        }
        let reference = verdict(&computed, "reference");
        verdicts.push(reference.split(' ').nth(1).unwrap().to_owned());

        let ir = idealis_check::ir::to_ir(&idealis_model::parse(&source).unwrap()).unwrap();
        let read = idealis_check::ir::from_ir(&ir).unwrap();
        assert_eq!(idealis_check::ir::to_ir(&read).unwrap(), ir, "{formula}");
    }
    assert_eq!(
        verdicts,
        [
            "holds", "violated", "violated", "holds", "violated", "holds"
        ]
    );
}

/// An integer known to be in the range of a parameter is passed to it, and
/// answers like the body with the integer in it (#438).
#[test]
fn an_integer_passed_to_a_range_parameter_answers_like_the_expanded_body() {
    let model = |formula: &str, stock: &str, bump: &str| {
        format!(
            "model Shelf {{
  entity Slot = 1..3
  entity Wide = 1..5
  var count: Slot -> one Nat
  var tally: Wide -> one Nat
  var n: one Nat
  init {{ count = Slot -> 0, tally = Wide -> 0, n = 1 }}
  derive low(w: Wide) = w.tally < 2
  derive total(ws: set Wide) = sum(w: ws | w.tally)
  {stock}
  behavior bump(to: Slot) {{
    guard {{ n < 5 to.count < 2 {bump}
  }}
  invariant Counted {{ {formula} }}
  scope Int = 0..6, steps = 3
}}\n"
        )
    };
    let passed = [
        "behavior mark(w: Wide) { guard { w.tally < 2 } update { tally[w] = w.tally + 1 } }
  behavior stock(s: Slot) includes mark(s) { update { count[s] = 1 } }",
        "}
    when { n in Wide } includes mark(n)
    update { n = n + 1 }",
    ];
    // An included behavior is no step of its own, so this model has no mark.
    let expanded = [
        "behavior stock(s: Slot) { guard { s.tally < 2 } update { count[s] = 1 tally[s] = s.tally + 1 } }",
        "n in Wide n.tally < 2 }
    update { n = n + 1 tally[n] = n.tally + 1 }",
    ];
    let mut verdicts = Vec::new();
    for (index, (formula, body)) in [
        ("all s: Slot | low(s)", "all s: Slot | s.tally < 2"),
        ("low(2) and low(5)", "2.tally < 2 and 5.tally < 2"),
        ("total(Slot) < 7", "sum(s: Slot | s.tally) < 7"),
        ("total({1, 2}) < 3", "sum(s: {1, 2} | s.tally) < 3"),
        ("n in Wide implies low(n)", "n in Wide implies n.tally < 2"),
        (
            "n > 3 and n in Wide implies low(n)",
            "n > 3 and n in Wide implies n.tally < 2",
        ),
        (
            "all s: Slot | s + 2 in Wide and low(s + 2)",
            "all s: Slot | s + 2 in Wide and (s + 2).tally < 2",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let source = model(formula, passed[0], passed[1]);
        let called = answers(&write(&format!("passed-{index}"), &source), "Counted");
        let written = answers(
            &write(
                &format!("passed-body-{index}"),
                &model(body, expanded[0], expanded[1]),
            ),
            "Counted",
        );
        for checker in ["reference", "explicit", "rprob"] {
            assert_eq!(
                verdict(&called, checker),
                verdict(&written, checker),
                "{formula}"
            );
        }
        let reference = verdict(&called, "reference");
        verdicts.push(reference.split(' ').nth(1).unwrap().to_owned());

        let ir = idealis_check::ir::to_ir(&idealis_model::parse(&source).unwrap()).unwrap();
        let read = idealis_check::ir::from_ir(&ir).unwrap();
        assert_eq!(idealis_check::ir::to_ir(&read).unwrap(), ir, "{formula}");
    }
    assert_eq!(
        verdicts,
        [
            "violated", "violated", "holds", "violated", "violated", "holds", "violated"
        ]
    );
}

/// Ends written with arithmetic are known where a key is checked, as
/// numbers are (#433).
#[test]
fn ends_written_with_arithmetic_have_the_same_rows() {
    let answered = |name: &str, ends: &str| {
        let path = write(
            name,
            &format!(
                "model Shelf {{
  {ends}
  var count: Slot -> one Nat
  init {{ count = Slot -> 0 }}
  behavior put(to: Slot) {{ update {{ count[to] = 1 }} }}
  invariant Last {{ 3.count = 0 }}
  scope Int = 0..4
}}\n"
            ),
        );
        answers(&path, "Last")
    };
    let expected = answered("ends-number", "entity Slot = 1..3");
    assert!(verdict(&expected, "reference").starts_with("reference violated"));
    for (name, ends) in [
        ("ends-sum", "entity Slot = 1..2 + 1"),
        (
            "ends-derive",
            "derive last = 4\n  entity Slot = 1..last - 1",
        ),
        (
            "ends-fact",
            "rel k: one Nat\n  fact { k = 2 * 2 }\n  entity Slot = 1..(k + 2) / 2",
        ),
    ] {
        assert_eq!(answered(name, ends), expected, "{ends}");
    }
}
