//! A relation parameter of a `derive`, and the multiplicity an expression
//! keeps (#387).

fn model(declarations: &str) -> String {
    format!(
        "model Relations {{
  enum Kind = Sword | Bow
  enum Person = Ann | Bob
  enum Org = Acme
  type Party = Person + Org
  entity Slot = 1..2
  var owned: Kind -> one Nat
  var spare: Kind -> lone Nat
  var grid: Slot -> one Nat
  var age: Person -> one Nat
  var held: set Kind
  var p: one Party
  var n: one Int
  init {{ owned = Kind -> 0, no spare, grid = Slot -> 0, age = Person -> 0, no held, p = Ann, n = 0 }}
  derive score(items: Kind -> one Int) = sum(k: Kind | k.items)
  derive first(items: Kind -> lone Int) = Sword.items
  derive rows(items: Kind -> set Int) = #items
  derive filled(items: Kind -> some Int) = max(Sword.items)
  {declarations}
  scope Int = 0..4
}}\n"
    )
}

fn accepted(declarations: &str) {
    let source = model(declarations);
    idealis_syntax::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"));
}

fn error(declarations: &str) -> String {
    let source = model(declarations);
    match idealis_syntax::parse(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(error) => error.message,
    }
}

fn read(expression: &str) -> String {
    format!("behavior go(j: Kind, i: Int) {{ update {{ n = {expression} }} }}")
}

#[test]
fn a_changed_relation_keeps_one_value_for_each_key() {
    for relation in [
        "owned",
        "Kind -> 0",
        "owned ++ j -> 1",
        "owned ++ j -> (j.owned + i)",
        "owned ++ held -> 1",
        "spare ++ Kind -> 1",
        "withoutKeys(owned, j) + j -> 1",
        "map(k: Kind | k.owned + 1)",
        "map(k: Kind | (k.(owned ++ j -> 1)) + 1)",
        "if { j = Sword } then owned else owned ++ j -> 1",
        "map(k: Kind | if { some k.spare } then k.spare else 0)",
    ] {
        accepted(&read(&format!("score({relation})")));
        accepted(&format!(
            "behavior go(j: Kind, i: Int) {{ update {{ let next = {relation} n = j.next + 1 }} }}"
        ));
    }
}

#[test]
fn an_argument_that_may_miss_or_repeat_a_key_is_refused() {
    for (call, expected) in [
        ("score(spare)", "a value for every Kind, and items"),
        ("score(Sword -> 1)", "a value for every Kind, and items"),
        (
            "score(map(k: held | 1))",
            "a value for every Kind, and items",
        ),
        (
            "score(map(k: Kind | k.spare))",
            "a value for every Kind, and items",
        ),
        (
            "score(withoutKeys(owned, j))",
            "a value for every Kind, and items",
        ),
        ("score(owned + j -> 1)", "at most one value for each Kind"),
        ("first(owned + j -> 1)", "at most one value for each Kind"),
        (
            "score(Sword -> 1 + Sword -> 2)",
            "a value for every Kind and at most one",
        ),
        ("filled(spare)", "a value for every Kind, and items"),
    ] {
        let message = error(&read(call));
        assert!(
            message.contains("argument 1 is not known to hold") && message.contains(expected),
            "{call}: {message}"
        );
    }
    for call in [
        "rows(owned + j -> 1)",
        "first(withoutKeys(owned, j)) + 1",
        "first(owned - (j -> 0))",
        "filled(owned + j -> 1)",
    ] {
        // `first` may be empty, so only the call is meant to pass.
        let result = idealis_syntax::parse(&model(&read(call)));
        if let Err(error) = result {
            assert!(!error.message.contains("argument 1"), "{call}: {error}");
        }
    }
}

#[test]
fn the_types_of_an_argument_and_its_parameter_agree() {
    assert_eq!(
        error(&read("score(grid)")),
        "score: argument 1 is Slot -> Nat, but items is Kind -> Int"
    );
    assert_eq!(
        error(&read("score(j)")),
        "score: argument 1 is Set[Kind], but items is Kind -> Int"
    );
    assert_eq!(
        error(&format!(
            "derive small(items: Kind -> one Nat) = Bow.items\n  {}",
            read("small(owned ++ j -> i)")
        )),
        "small: argument 1 is Kind -> Int, but items is Kind -> Nat; only storage checks an integer against Nat, so declare items: Kind -> one Int to pass any integer"
    );
}

/// A key of a wider sort may have no row, so a changed relation gives it no
/// value to compute with.
#[test]
fn a_key_outside_the_relation_has_no_known_value() {
    for expression in [
        "p.(age ++ Ann -> 1) + 1",
        "i.(grid ++ 1 -> 1) + 1",
        "p.(map(q: Person | 1)) + 1",
    ] {
        let message = error(&read(expression));
        assert!(message.contains("may be empty"), "{expression}: {message}");
    }
    let message = error("derive old(r: Person -> one Int, q: Party) = q.r + 1");
    assert!(message.contains("may be empty"), "{message}");
}

#[test]
fn a_body_reads_a_parameter_with_its_declared_multiplicity() {
    let message = error("derive total(r: Kind -> lone Int) = sum(k: Kind | k.r)");
    assert!(
        message.contains("sum needs exactly one integer"),
        "{message}"
    );
    // A parameter passes on what it declares.
    accepted("derive more(items: Kind -> one Int) = score(items ++ Bow -> (Bow.items + 1))");
    let message = error("derive more(r: Kind -> lone Int) = score(r)");
    assert!(message.contains("a value for every Kind"), "{message}");
}

#[test]
fn a_relation_parameter_is_declared_like_a_relation() {
    for (declaration, expected) in [
        (
            "derive f(r: Kind -> Int) = #r",
            "derive f: r: Kind -> Int needs a multiplicity: Kind -> one Int",
        ),
        (
            "derive f(r: Kid -> one Int) = #r",
            "f: unknown sort Kid for r",
        ),
        (
            "derive f(r: Int -> lone Int) = #r",
            "f: r: a relation starts at atoms",
        ),
        (
            "derive f(owned: Kind -> one Int) = 1",
            "owned shadows another name",
        ),
        (
            "derive f(r: Kind -> one Int, r: Int) = 1",
            "r shadows another name",
        ),
        (
            "derive f(r: Int, r: Kind -> one Int) = 1",
            "r shadows another name",
        ),
        (
            "derive f(r: Kind -> one Int) = sum(r: Kind | 1)",
            "r shadows another name",
        ),
    ] {
        let message = error(declaration);
        assert!(message.contains(expected), "{declaration}: {message}");
    }
}
