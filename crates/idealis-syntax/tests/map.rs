//! `map(k: K | e)` (#318): the relation of the rows `k -> v` for every key
//! `k` of `K` and every value `v` of `e`, and its typing.

fn model(property: &str) -> String {
    format!(
        "model Board {{
  enum Worker = W1 | W2
  enum Task = T1 | T2
  var assigned: Worker -> set Task
  var done: set Task
  init {{ no assigned, no done }}
  invariant P {{ {property} }}
  scope Int = 0..2
}}\n"
    )
}

fn error(property: &str) -> String {
    match idealis_syntax::parse(&model(property)) {
        Ok(_) => panic!("accepted {property}"),
        Err(error) => error.message,
    }
}

#[test]
fn the_sort_of_the_keys_is_recorded() {
    let parsed = idealis_syntax::parse(&model("map(w: Worker | w.assigned) = assigned")).unwrap();
    let text = format!("{:?}", parsed.checks[0].formula);
    assert!(
        text.contains("Map(\"w\", \"Worker\", Name(\"Worker\")"),
        "{text}"
    );
}

#[test]
fn a_map_is_a_relation_from_the_keys_to_the_values() {
    // Compared with a relation of the same columns, joined with a key, and
    // counted like any other relation.
    for property in [
        "map(w: Worker | w.assigned - done) in assigned",
        "all w: Worker | w.(map(v: Worker | #v.assigned)) in 0..2",
        "#map(w: Worker | w.assigned) = #assigned",
        "keys(map(w: Worker | w.assigned)) in Worker",
    ] {
        idealis_syntax::parse(&model(property))
            .unwrap_or_else(|error| panic!("{property}: {error}"));
    }
    let message = error("map(w: Worker | w.assigned) = done");
    assert!(
        message.contains("comparison of different arities"),
        "{message}"
    );
}

#[test]
fn the_value_is_a_set_for_each_key() {
    let message = error("some map(w: Worker | assigned)");
    assert!(
        message.contains("map needs a set of values for each key"),
        "{message}"
    );
    let message = error("some map(w: Worker | none)");
    assert!(
        message.contains("map needs a set of values for each key"),
        "{message}"
    );
}

#[test]
fn the_keys_must_be_atoms() {
    let message = error("some map(w: assigned | done)");
    assert!(
        message.contains("map ranges over a sort or a set of atoms"),
        "{message}"
    );
}

#[test]
fn the_variable_must_not_shadow_a_name() {
    let message = error("some map(done: Worker | done)");
    assert!(message.contains("done shadows another name"), "{message}");
}

#[test]
fn map_is_still_a_name_where_no_binding_follows() {
    let source = "model Atlas {
  enum Place = P1 | P2
  var map: set Place
  init { no map }
  invariant Small { #map <= 2 }
}\n";
    idealis_syntax::parse(source).unwrap();
}

/// The integers in the rows of a map are computed, and may be outside the
/// scope (#467).
#[test]
fn the_integers_in_the_rows_are_bounded() {
    let far = 9_223_372_036_854_775_000_i64;
    for property in [
        format!("sum(v: 1.map(k: {{1}} | k + {far}) | v) > 0"),
        format!("all k: keys(map(k: {{{far}}} | W1)) | k + 1 > 0"),
        format!("all k: map(k: {{{far}}} | W1).{{W1}} | k + 1 > 0"),
        "all v: {1}.map(k: {1} | k + 100) | v + 1 > 0".to_owned(),
    ] {
        let parsed = idealis_syntax::parse(&model(&property));
        assert!(parsed.is_ok(), "{property}: {:?}", parsed.err());
    }
    for property in [
        format!("all v: {{1}}.map(k: {{1, 2}} | k + {far}) | v + 1000 > 0"),
        format!("all k: keys(map(k: {{{far}}} | W1)) | k + 1000 > 0"),
        format!("all k: map(k: {{{far}}} | W1).{{W1}} | k + 1000 > 0"),
        format!("all k: keys(map(k: {{1}} | W1) ++ map(k: {{{far}}} | W2)) | k + 1000 > 0"),
    ] {
        let message = error(&property);
        assert!(
            message.contains("may exceed the supported integer range"),
            "{property}: {message}"
        );
    }
}

/// So may those in the rows of a product, and in a field of a record that is
/// written out (#469).
#[test]
fn the_integers_in_the_rows_of_a_product_are_bounded() {
    let far = 9_223_372_036_854_775_000_i64;
    for (values, name) in [
        (format!("keys({{{far}}} -> W1)"), "key"),
        (format!("({{{far}}} -> W1).{{W1}}"), "key of a value"),
        (format!("{{W1}}.(W1 -> {{{far}}})"), "value"),
        (format!("{{W1}}.(W1 -> {{1}} ++ W1 -> {{{far}}})"), "value"),
    ] {
        let parsed = idealis_syntax::parse(&model(&format!("all v: {values} | v + 1 > 0")));
        assert!(parsed.is_ok(), "{name}: {:?}", parsed.err());
        let message = error(&format!("all v: {values} | v + 1000 > 0"));
        assert!(
            message.contains("may exceed the supported integer range"),
            "{name}: {message}"
        );
    }
}

/// An argument is one key, and a key of two relations is within the integers
/// of both (#469).
#[test]
fn the_keys_of_a_product_are_counted() {
    let far = 9_223_372_036_854_775_000_i64;
    for property in [
        format!("all n: 1..2 | sum(k: keys(n -> W1) | {far}) > 0"),
        format!("all k: keys(({{{far}}} -> W1) & ({{1}} -> W1)) | k + 1000 > 0"),
        format!("all v: {{W1}}.((W1 -> {{{far}}}) & (W1 -> {{1}})) | v + 1000 > 0"),
    ] {
        let parsed = idealis_syntax::parse(&model(&property));
        assert!(parsed.is_ok(), "{property}: {:?}", parsed.err());
    }
}

/// `reachableFrom` counts the values that the rows lead to, not the rows, so
/// that relations joined one after the other stay within the integers of a
/// checker with 32 bits (#469).
#[test]
fn the_values_that_joined_rows_lead_to_are_counted() {
    let limit = i64::from(i32::MAX);
    let next = "map(k: Tile | k.next)";
    for rows in [
        format!("({next}).(next).(next).(next)"),
        format!("(many).(many).({next})"),
        format!("({next}).({next}).({next}).(at -> at)"),
        "map(a: Tile | a.(map(b: Tile | b.(map(c: Tile | c.(many).(many))))))".to_owned(),
        format!("(if {{ some many }} then {next} else many).(many - next)"),
    ] {
        let model = idealis_syntax::parse(&format!(
            "model Walk {{
  entity Tile = 1..40
  var at: one Tile
  var next: Tile -> lone Tile
  var many: Tile -> set Tile
  init {{ at = 1, next = {{}}, many = {{}} }}
  invariant P {{ #reachableFrom(at, {rows}) < 41 }}
  scope Int = 0..41
}}"
        ))
        .unwrap_or_else(|error| panic!("{rows}: {}", error.message));
        let checked = idealis_syntax::validate_integer_bounds(&model, -limit..=limit);
        assert!(checked.is_ok(), "{rows}: {:?}", checked.err());
    }
}
