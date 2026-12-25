//! A `derive` read on a relation as it would be after a step, and a `let`
//! that keeps the multiplicity of the relation it names (#387). Each model
//! is compared with one that writes the changed rows out as conditions.
use std::path::{Path, PathBuf};
use std::process::Command;

const CHECKERS: [&str; 3] = ["reference", "explicit", "rprob"];

fn write(name: &str, source: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("what-if-{name}-{}.ideal", std::process::id()));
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

#[test]
fn a_rule_is_read_on_the_counts_as_they_would_be() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/what-if/shop.ideal");
    for checker in CHECKERS {
        assert_eq!(
            answers(&path, checker),
            [
                "Capped holds null",
                "TotalIsTheScore holds null",
                "Full reachable 2",
                "TwoSwords reachable 2",
                "ThreeSwords unreachable null",
                "ABowCostsOne holds null",
                "Declarations holds null",
            ],
            "{checker}"
        );
    }
}

fn model(read: &str, update: &str) -> String {
    format!(
        "model Counts {{
  enum Kind = Sword | Bow
  var owned: Kind -> one Nat
  var spare: Kind -> lone Nat
  var seen: one Nat
  init {{ owned = Kind -> 1, no spare, seen = 0 }}
  derive read(items: Kind -> one Int, k: Kind) = k.items + 5 * Sword.items
  derive any(items: Kind -> lone Int, k: Kind) = if {{ some k.items }} then k.items else 7
  behavior step(kind: Kind, other: Kind) {{
    guard {{ seen < 3, kind.owned < 2 }}
    update {{ {update} seen = {read} }}
  }}
  behavior keep(kind: Kind) {{ update {{ spare = spare ++ kind -> kind.owned }} }}
  invariant Small {{ seen < 11 }}
  invariant Owned {{ all k: Kind | k.owned <= 2 }}
  scope Int = 0..25
}}\n"
    )
}

/// Every checker gives the model the answers of the one written by hand.
fn same(name: &str, (read, update): (&str, &str), (by_hand, updated): (&str, &str)) {
    let built = write(name, &model(read, update));
    let expanded = write(&format!("{name}-by-hand"), &model(by_hand, updated));
    let expected = answers(&expanded, "reference");
    assert_eq!(expected.len(), 3, "{name}: {expected:?}");
    for checker in CHECKERS {
        assert_eq!(answers(&built, checker), expected, "{name}: {checker}");
    }
    std::fs::remove_file(built).unwrap();
    std::fs::remove_file(expanded).unwrap();
}

#[test]
fn each_form_of_a_changed_relation_reads_as_written_by_hand() {
    let added = "(if { other = kind } then kind.owned + 1 else other.owned)
      + 5 * (if { Sword = kind } then kind.owned + 1 else Sword.owned)";
    for (name, relation) in [
        ("override", "owned ++ kind -> (kind.owned + 1)"),
        (
            "replaced",
            "withoutKeys(owned, kind) + kind -> (kind.owned + 1)",
        ),
        (
            "map",
            "map(k: Kind | if { k = kind } then k.owned + 1 else k.owned)",
        ),
        (
            "chosen",
            "if { kind = Bow } then owned ++ Bow -> (Bow.owned + 1) else owned ++ Sword -> (Sword.owned + 1)",
        ),
    ] {
        same(name, (&format!("read({relation}, other)"), ""), (added, ""));
        same(
            &format!("{name}-let"),
            (
                "other.next + 5 * Sword.next",
                &format!("let next = {relation}"),
            ),
            (added, ""),
        );
        same(
            &format!("{name}-stored"),
            ("0", &format!("owned = {relation}")),
            ("0", "owned[kind] = kind.owned + 1"),
        );
    }
}

#[test]
fn a_row_that_may_be_missing_is_read_as_missing() {
    for (name, relation, by_hand) in [
        (
            "removed",
            "withoutKeys(owned, kind)",
            "if { other = kind } then 7 else other.owned",
        ),
        (
            "some-keys",
            "Sword -> kind.owned",
            "if { other = Sword } then kind.owned else 7",
        ),
        (
            "lone",
            "spare ++ Bow -> 2",
            "if { other = Bow } then 2 else (if { some other.spare } then other.spare else 7)",
        ),
    ] {
        same(
            name,
            (&format!("any({relation}, other)"), ""),
            (by_hand, ""),
        );
    }
}

/// Only the last value of a row is stored, so one it replaces may leave
/// the scope.
#[test]
fn a_row_that_is_overridden_is_not_stored() {
    same(
        "overridden",
        (
            "0",
            "owned = (owned ++ kind -> (kind.owned + 30)) ++ kind -> 2",
        ),
        ("0", "owned[kind] = 2"),
    );
}

/// A store whose `move` changes two rows of `count` and has `update` too.
fn store(update: &str) -> String {
    format!(
        "model Store {{
  enum Place = Shelf | Cart | Bin
  var count: Place -> one Nat
  var last: one Nat
  init {{ count = Place -> 1, last = 0 }}
  derive total(rows: Place -> one Int) = Shelf.rows + 2 * Cart.rows
  behavior take(from: Place) {{ guard {{ from.count > 0 }} update {{ count[from] = from.count - 1 }} }}
  behavior put(to: Place) {{ guard {{ to.count < 2 }} update {{ count[to] = to.count + 1 }} }}
  behavior move(from: Place, to: Place) includes take(from), put(to) {{
    guard {{ from != to }}
    update {{ {update} }}
  }}
  invariant Few {{ last <= 2 }}
  invariant Kept {{ last != 1 }}
  reachable Two {{ last = 2 and Shelf.count = 0 }}
  reachable Emptied {{ last = 0 and Bin.count = 0 }}
  reachable Four {{ last = 4 }}
  scope Int = 0..6
}}\n"
    )
}

/// The checkers give both models the same answers, or the text of one.
fn agree(name: &str, built: &str, by_hand: Option<&str>) -> Vec<String> {
    let path = write(name, built);
    let expected = match by_hand {
        Some(by_hand) => {
            let by_hand = write(&format!("{name}-by-hand"), by_hand);
            let expected = answers(&by_hand, "reference");
            std::fs::remove_file(by_hand).unwrap();
            expected
        }
        None => answers(&path, "reference"),
    };
    assert!(expected.len() > 1, "{name}: {expected:?}");
    for checker in CHECKERS {
        assert_eq!(answers(&path, checker), expected, "{name}: {checker}");
    }
    std::fs::remove_file(path).unwrap();
    expected
}

/// A step that changes several rows is read like one that changes a row,
/// where the rows are those of the behaviors it includes (#421).
#[test]
fn a_row_is_read_where_the_step_changes_several() {
    let row = |place: &str| {
        format!(
            "(if {{ {place} = from }} then {place}.count - 1 else if {{ {place} = to }} then {place}.count + 1 else {place}.count)"
        )
    };
    let (to, bin) = (row("to"), row("Bin"));
    let total = format!("{} + 2 * {}", row("Shelf"), row("Cart"));
    for (name, update, by_hand) in [
        (
            "rows",
            "last = to.(count')".to_owned(),
            format!("last = {to}"),
        ),
        (
            "rows-member",
            "last = Bin.(count')".to_owned(),
            format!("last = {bin}"),
        ),
        (
            "rows-let",
            "let left = to.(count') last = left".to_owned(),
            format!("last = {to}"),
        ),
        (
            "rows-condition",
            "last = if { to.(count') > 1 } then 2 else 1".to_owned(),
            format!("last = if {{ {to} > 1 }} then 2 else 1"),
        ),
        (
            "rows-computed",
            "last = 2 * to.(count')".to_owned(),
            format!("last = 2 * {to}"),
        ),
        (
            "rows-derive",
            "last = total(count')".to_owned(),
            format!("last = {total}"),
        ),
        (
            "rows-sum",
            "last = sum(p: Place | p.(count') * p.(count')) - 1".to_owned(),
            format!(
                "last = {0} * {0} + {1} * {1} + {2} * {2} - 1",
                row("Shelf"),
                row("Cart"),
                bin
            ),
        ),
        (
            "rows-block",
            "if { from = Bin } then { last = to.(count') } else { last = from.(count') }"
                .to_owned(),
            format!("last = if {{ from = Bin }} then {to} else {}", row("from")),
        ),
    ] {
        agree(name, &store(&update), Some(&store(&by_hand)));
    }
}

/// The rows may be conditional or more than two, and what is read may
/// change them again.
#[test]
fn the_rows_that_are_read_may_be_of_any_form() {
    let apart = "from != to, Bin not in from + to";
    for (name, guard, update) in [
        (
            "conditional",
            apart,
            "if { from = Shelf } then { count[Bin] = 2 } last = Bin.(count') + to.(count')",
        ),
        (
            "matched",
            apart,
            "match from { Shelf => { count[Bin] = 2 } Cart => { count[Bin] = 0 } Bin => { } } last = Bin.(count')",
        ),
        (
            "overridden",
            "from != to",
            "last = Cart.(count' ++ Cart -> (Cart.count + 2)) + from.(count' ++ to -> 6)",
        ),
        (
            "overridden-rows",
            "from != to",
            "last = Cart.(count ++ (from -> (from.count + 1) + to -> (to.count + 2)))",
        ),
        (
            "changed-again",
            "from != to",
            "last = Cart.(withoutKeys(count', from + to) + from -> (from.count + 1) + to -> (to.count + 2))",
        ),
    ] {
        agree(name, &store(update).replace("from != to", guard), None);
    }
}

/// A step that gives the whole relation changes every row of it, and a
/// relation may be built of rows alone.
#[test]
fn a_row_of_listed_rows_is_read() {
    let listed = "Shelf -> (Cart.count + 1) + Cart -> (from.count - 1) + Bin -> 2";
    let by_hand = |place: &str| {
        format!(
            "(if {{ {place} = Shelf }} then Cart.count + 1 else if {{ {place} = Cart }} then from.count - 1 else 2)"
        )
    };
    let store = |update: &str| {
        store(update).replace(" includes take(from), put(to)", " includes fill(from)")
        .replace(
            "  behavior move",
            &format!("  behavior fill(from: Place) {{ guard {{ from.count > 0, Cart.count < 6 }} update {{ count = {listed} }} }}\n  behavior move"),
        )
    };
    for (name, update, by_hand) in [
        ("listed", "last = to.(count')".to_owned(), by_hand("to")),
        (
            "listed-computed",
            "last = 2 * to.(count') + from.(count')".to_owned(),
            format!("2 * {} + {}", by_hand("to"), by_hand("from")),
        ),
        (
            "listed-removed",
            "last = #(to.(withoutKeys(count', from + Bin)))".to_owned(),
            "if { to != Bin } then 1 else 0".to_owned(),
        ),
        (
            "listed-added",
            "last = #(to.(count' + to -> (to.count + 4)))".to_owned(),
            format!("if {{ {} = to.count + 4 }} then 1 else 2", by_hand("to")),
        ),
    ] {
        agree(
            name,
            &store(&update),
            Some(&store(&format!("last = {by_hand}"))),
        );
    }
}

/// A row that the step changes again is not stored, so it may leave the
/// scope, whether the later change is of one row or of several.
#[test]
fn rows_that_several_rows_override_are_not_stored() {
    for (name, update) in [
        (
            "stored-over",
            "withoutKeys(withoutKeys(count, from) + from -> (from.count + 9), from + to)
      + from -> (from.count - 1) + to -> (to.count + 1)",
        ),
        (
            "stored-over-two",
            "withoutKeys(withoutKeys(count, from + to) + from -> (from.count + 9) + to -> (to.count + 1), from)
      + from -> (from.count - 1)",
        ),
    ] {
        let by_hand = store("last = 0").replace("last = 0 }\n  }", "}\n  }");
        let built = store(&format!("count = {update}")).replace(" includes take(from), put(to)", "");
        let guarded = built.replace("from != to", "from != to, from.count > 0, to.count < 2");
        agree(name, &guarded, Some(&by_hand));
    }
}

/// A row that the step removes is read where a condition shows a value.
#[test]
fn a_removed_row_is_computed_with_where_it_has_a_value() {
    let store = |update: &str| {
        store(update)
            .replace("count: Place -> one Nat", "count: Place -> lone Nat")
            .replace(
                "total(rows: Place -> one Int) = Shelf.rows + 2 * Cart.rows",
                "nothing = 0",
            )
            .replace("from.count > 0", "some from.count")
            .replace("to.count < 2", "some to.count")
            .replace(
                "count[from] = from.count - 1",
                "count = withoutKeys(count, from) ++ Bin -> (last + 1)",
            )
            .replace(", put(to)", "")
    };
    let read = "last = if { some to.(count') } then to.(count') + 1 else 4";
    let by_hand =
        "last = if { to = Bin } then last + 2 else if { some to.count } then to.count + 1 else 4";
    let answers = agree("removed-computed", &store(read), Some(&store(by_hand)));
    assert!(
        answers.contains(&"Four reachable 2".to_owned()),
        "{answers:?}"
    );
}

/// Two rows of one key hold two values: no value is chosen for the reader.
#[test]
fn rows_that_meet_are_read_as_both_values() {
    let rows =
        "to.(withoutKeys(count, from + to) + from -> (from.count - 1) + to -> (to.count + 1))";
    let store = |update: &str| {
        store(update)
            .replace("from != to", "last < 9")
            .replace(" includes take(from), put(to)", "")
    };
    let counted = agree("meet-count", &store(&format!("last = 2 * #({rows})")), None);
    // The step keeps the declarations, so the count of two is seen.
    assert!(
        counted.contains(&"Four reachable 1".to_owned()),
        "{counted:?}"
    );
    assert!(
        counted.contains(&"Declarations holds null".to_owned()),
        "{counted:?}"
    );
    let member = format!("last = if {{ 2 in {rows} and 0 in {rows} }} then 4 else 0");
    let member = agree("meet-member", &store(&member), None);
    assert!(
        member.contains(&"Four reachable 1".to_owned()),
        "{member:?}"
    );
    // One value is declared.
    let stored = agree("meet-stored", &store(&format!("last = {rows}")), None);
    assert!(
        stored.contains(&"Declarations violated 1".to_owned()),
        "{stored:?}"
    );
}

/// A step whose rows meet breaks the declaration of `count`, whatever its
/// other updates compute from them.
#[test]
fn a_step_that_breaks_the_declaration_still_computes() {
    let broken = |update: &str| store(update).replace("guard { from != to }", "");
    for (name, update) in [
        ("broken-value", "last = to.(count')"),
        ("broken-computed", "last = to.(count') + 1"),
        ("broken-below", "last = to.(count') - 1"),
        (
            "broken-condition",
            "last = if { to.(count') > 0 } then 1 else 0",
        ),
    ] {
        agree(name, &broken(update), None);
    }
    // The field of a record holds one value.
    let note = broken("note = Note { place: to, left: to.(count') }")
        .replace(
            "  var count",
            "  data Note = { place: Place, left: Int }\n  var note: lone Note\n  var count",
        )
        .replace("last = 0 }", "last = 0, no note }")
        .replace("scope Int = 0..6", "scope Int = 0..2")
        .replace("  reachable Four { last = 4 }\n", "");
    let note = agree("broken-field", &note, None);
    assert!(
        note.contains(&"Declarations violated 1".to_owned()),
        "{note:?}"
    );
    // Of `0` and `2`, only the greater leaves the scope. `explicit` computes
    // on with both and has no answer, as before.
    let path = write(
        "broken-scope",
        &broken("last = if { from = to } then 5 + to.(count') else 0"),
    );
    let expected = answers(&path, "reference");
    assert!(expected.contains(&"Declarations violated 1".to_owned()));
    assert_eq!(answers(&path, "rprob"), expected);
    std::fs::remove_file(path).unwrap();
}

/// A copy of the rows a step computes, without some of them (#425), in a
/// store whose places are the sort `places`, the third of them `third`.
fn copied(places: &str, third: &str, spare: &str) -> String {
    format!(
        "model Store {{
  {places}
  var count: Place -> one Nat
  var spare: Place -> lone Nat
  init {{ count = Place -> 1, no spare }}
  behavior take(from: Place) {{ guard {{ from.count > 0 }} update {{ count[from] = from.count - 1 }} }}
  behavior stash(from: Place, to: Place) includes take(from) {{ update {{ spare = {spare} }} }}
  behavior refill() {{ guard {{ {third}.count = 0 }} update {{ count = Place -> 2 }} }}
  invariant One {{ all p: Place | #(p.spare) <= 1 }}
  invariant Copied {{ all p: Place | p.spare in p.count }}
  reachable Empty {{ some p: Place | p.spare = 0 }}
  reachable Two {{ all p: Place | p != {third} implies p.spare = 2 }}
  reachable Third {{ some {third}.spare }}
  reachable Nothing {{ no spare and {third}.count = 0 }}
  scope Int = 0..4
}}\n"
    )
}

#[test]
fn computed_rows_are_stored_without_some_of_them() {
    for (sort, places, third) in [
        ("enum", "enum Place = Shelf | Cart | Bin", "Bin"),
        ("range", "entity Place = 1..3", "3"),
    ] {
        // `from + 3` is one integer.
        let both = |left: &str, right: &str| match sort {
            "enum" => format!("{left} + {right}"),
            _ => format!("{{{left}, {right}}}"),
        };
        let (last, ends) = (both("from", third), both("from", "to"));
        for (name, spare, by_hand) in [
            (
                "removed",
                format!("withoutKeys(count', {last})"),
                format!("if {{ p in {last} }} then none else p.count"),
            ),
            (
                "removed-computed",
                format!("withoutKeys(count', {third})"),
                format!(
                    "if {{ p = {third} }} then none else if {{ p = from }} then p.count - 1 else p.count"
                ),
            ),
            (
                "difference",
                "count' - from -> 0".to_owned(),
                "if { p = from } then (if { p.count = 1 } then none else p.count - 1) else p.count"
                    .to_owned(),
            ),
            (
                "intersection",
                "count' & count".to_owned(),
                "if { p = from } then none else p.count".to_owned(),
            ),
            (
                "part",
                format!("map(q: {ends} | q.(count'))"),
                "if { p = from } then p.count - 1 else if { p = to } then p.count else none"
                    .to_owned(),
            ),
            (
                "replaced",
                format!("withoutKeys(count', {ends}) + to -> (to.count + 1)"),
                "if { p = to } then p.count + 1 else if { p = from } then none else p.count"
                    .to_owned(),
            ),
            (
                "chosen",
                "(if { from = to } then count' else count) - from -> 0".to_owned(),
                "if { p != from or p.count = 0 } then p.count else if { from = to and p.count = 1 } then none else if { from = to } then p.count - 1 else p.count"
                    .to_owned(),
            ),
            // The row that is removed is not stored, so its value may leave
            // the scope.
            (
                "past-the-scope",
                "withoutKeys(count ++ from -> (from.count + 9), from) + from -> 0".to_owned(),
                "if { p = from } then 0 else p.count".to_owned(),
            ),
        ] {
            let by_hand = format!("map(p: Place | {by_hand})");
            agree(
                &format!("{name}-{sort}"),
                &copied(places, third, &spare),
                Some(&copied(places, third, &by_hand)),
            );
        }
    }
}

/// A key outside the range breaks the declaration, whatever else the step
/// removes, and a key that is only removed may lie outside.
#[test]
fn a_stored_key_outside_its_range_is_not_lost() {
    let store = |spare: &str| copied("entity Place = 1..3", "3", spare);
    // An integer that is written out is a key of the range or is not.
    agree(
        "written-key",
        &store("withoutKeys(count', 2) + 2 -> (to.count + 1)"),
        Some(&store(
            "map(p: Place | if { p = 2 } then to.count + 1 else if { p = from } then p.count - 1 else p.count)",
        )),
    );
    agree(
        "listed-keys",
        &store("map(p: {from, 2} | p.(count'))"),
        Some(&store(
            "map(p: Place | if { p = from } then p.count - 1 else if { p = 2 } then p.count else none)",
        )),
    );
    for outside in ["to + 1", "4"] {
        let rows = format!("withoutKeys(count', to) + ({outside}) -> (to.count + 1)");
        let path = write("outside", &store(&rows));
        let expected = answers(&path, "reference");
        assert!(
            expected.contains(&"Declarations violated 1".to_owned()),
            "{expected:?}"
        );
        let got = answers(&path, "rprob");
        assert!(
            got == expected || got[0].contains("no checker answers"),
            "{got:?}"
        );
        std::fs::remove_file(path).unwrap();
    }
    agree(
        "removed-outside",
        &store("withoutKeys(count', to + 1)"),
        None,
    );
}

/// A key of a range sort that is written as an integer reads the row that the
/// step changes, as a key with a name does.
#[test]
fn a_key_written_as_an_integer_reads_the_row_after_the_step() {
    let read = |ends: &str, last: &str| {
        format!(
            "model Read {{
  {ends}
  var count: Place -> one Nat
  var last: lone Nat
  init {{ count = Place -> 1, no last }}
  behavior take(from: Place) {{ guard {{ from.count > 0 }} update {{ count[from] = from.count - 1 }} }}
  behavior look(from: Place) includes take(from) {{ update {{ last = {last} }} }}
  invariant Read {{ some last implies last <= 1 }}
  reachable Zero {{ last = 0 }}
  reachable One {{ last = 1 and some 1.count and 1.count = 0 }}
  reachable Stale {{ last = 1 and some 2.count and 2.count = 0 }}
  scope Int = 0..4
}}\n"
        )
    };
    let fixed = "entity Place = 1..3";
    agree(
        "literal-key",
        &read(fixed, "2.(count')"),
        Some(&read(
            fixed,
            "if { from = 2 } then 2.count - 1 else 2.count",
        )),
    );
    // A key is written as a number outside the ends only where a config pins
    // them (#433).
    let pinned = "rel top: one Nat
  entity Place = 1..top
  config three { top = 3 }";
    agree(
        "literal-outside",
        &read(pinned, "4.(count')"),
        Some(&read(pinned, "none")),
    );
}
