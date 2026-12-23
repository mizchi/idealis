//! `match e { A | B => v, C(x) => w }` (#396): a value or an update for each
//! member of an enum or case of a variant. The type checker asks for every
//! member once, and the checked model is the one written with `if`.

const BASE: &str = "model Match {
  enum Economy = Flat | Interest | Advance
  enum Tone = Warm | Flat
  variant Order = Open | Paid(Int) | Sent(Economy)
  var gold: one Int
  var economy: one Economy
  var tone: one Tone
  var wish: lone Economy
  var order: one Order
  var each: Economy -> one Order
  init { gold = 0, economy = Flat, tone = Warm, no wish, order = Open(), each = Economy -> Open() }
  DECLARATIONS
  scope Int = 0..9
}\n";

fn model(declarations: &str) -> String {
    BASE.replace("DECLARATIONS", declarations)
}

fn parse(source: &str) -> idealis_syntax::Model {
    idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn same(with_match: &str, by_hand: &str) {
    assert_eq!(
        format!("{:?}", parse(&model(with_match))),
        format!("{:?}", parse(&model(by_hand)))
    );
}

fn error(declarations: &str) -> String {
    let source = model(declarations);
    match idealis_syntax::parse_diagnostic(&source) {
        Ok(_) => panic!("accepted:\n{source}"),
        Err(diagnostic) => {
            let at = diagnostic.offset.unwrap_or(0);
            let line = source.chars().take(at).filter(|c| *c == '\n').count() + 1;
            format!("{line}: {}", diagnostic.error.message)
        }
    }
}

#[test]
fn a_match_is_the_conditionals_in_the_order_of_its_arms() {
    for separator in ["\n", ", ", " "] {
        same(
            &format!(
                "derive bonus = match economy {{ Interest => gold / 5{separator}Flat => 1{separator}Advance => gold }}\ninvariant I {{ bonus >= 0 }}"
            ),
            "derive bonus = if { economy = Interest } then gold / 5 else if { economy = Flat } then 1 else gold\ninvariant I { bonus >= 0 }",
        );
    }
    same(
        "derive bonus = match economy { Flat | Interest => 1 Advance => 2 }",
        "derive bonus = if { economy = Flat or economy = Interest } then 1 else 2",
    );
    // One arm for every member leaves no conditional.
    same(
        "derive bonus = match economy { Flat | Interest | Advance => gold }",
        "derive bonus = gold",
    );
}

#[test]
fn a_match_stands_where_an_expression_does() {
    same(
        "invariant I { match economy { Flat => 1 Interest => 2 Advance => 3 } + gold < 13 }
invariant J { match economy { Flat => gold < 10 Interest => gold = 0 or gold > 0 Advance => true } }
derive nested(e: Economy) = match e { Flat => match tone { Warm => 1 Flat => 2 } Interest | Advance => 0 }
invariant K { all e: Economy | nested(e) in {0, 1, 2} }",
        "invariant I { (if { economy = Flat } then 1 else if { economy = Interest } then 2 else 3) + gold < 13 }
invariant J { if { economy = Flat } then gold < 10 else if { economy = Interest } then bool { gold = 0 or gold > 0 } else true }
derive nested(e: Economy) = if { e = Flat } then if { tone = Warm } then 1 else 2 else 0
invariant K { all e: Economy | nested(e) in {0, 1, 2} }",
    );
}

#[test]
fn an_arm_names_the_payload_of_its_case() {
    same(
        "derive due(o: Order) = match o { Open => 0 Paid(amount) => amount + 1 Sent(_) => gold }
invariant I { due(order) >= 0 and all e: Economy | due(e.each) >= 0 }",
        "derive due(o: Order) = if { is(o, Open) } then 0 else if { is(o, Paid) } then payload(o, Paid) + 1 else gold
invariant I { due(order) >= 0 and all e: Economy | due(e.each) >= 0 }",
    );
    // The last arm is the `else`, and there too the payload is one value.
    same(
        "derive due = match order { Open | Sent => 0 Paid(amount) => amount + 1 }",
        "derive due = if { is(order, Open) or is(order, Sent) } then 0 else payload(order, Paid) + 1",
    );
    // The name is apart from those of a caller.
    same(
        "derive due(o: Order) = match o { Paid(e) => sum(k: Economy | e) Open | Sent => 0 }
invariant I { all e: Economy | all k: Economy | due(e.each) + due(k.each) >= 0 }",
        "invariant I { all e: Economy | all k: Economy |
  (if { is(e.each, Paid) } then sum(_rmodel_bound_0: Economy | payload(e.each, Paid)) else 0)
    + (if { is(k.each, Paid) } then sum(_rmodel_bound_0: Economy | payload(k.each, Paid)) else 0) >= 0 }",
    );
}

#[test]
fn an_update_gives_each_variable_its_arms() {
    same(
        "behavior go() { update {
    match economy {
      Flat => { gold = 1, economy = Interest }
      Interest => { economy = Advance }
      Advance => {}
    }
    wish = economy
  } }",
        "behavior go() { update {
    if { economy = Flat } then { gold = 1, economy = Interest }
    else if { economy = Interest } then { gold = gold, economy = Advance }
    else { gold = gold }
    wish = economy
  } }",
    );
    same(
        "behavior go(e: Economy) { update {
    match order {
      Paid(amount) => { gold = amount, each[e] = Paid(amount) }
      Sent(to) => { if { to = e } then { gold = 2 } }
      Open => { order = Paid(1) }
    }
  } }",
        "behavior go(e: Economy) { update {
    if { is(order, Paid) } then { gold = payload(order, Paid), each[e] = Paid(payload(order, Paid)), order = order }
    else if { is(order, Sent) } then { if { payload(order, Sent) = e } then { gold = 2 } each = each, order = order }
    else { gold = gold, each = each, order = Paid(1) }
  } }",
    );
}

#[test]
fn a_transition_matches_before_the_step() {
    same(
        "behavior go() { update { gold = 1 } }
transition Kept { match before(order) { Paid(amount) => amount <= after(gold) Open | Sent => true } }",
        "behavior go() { update { gold = 1 } }
transition Kept { if { is(before(order), Paid) } then payload(before(order), Paid) <= after(gold) else true }",
    );
}

/// `Flat` is a member of two enums; the subject says which.
#[test]
fn a_shared_member_is_the_one_of_the_subject() {
    same(
        "derive n = match tone { Flat => 1 Warm => 2 }
derive other(t: Tone) = match t { Warm => Flat Flat => Interest }
invariant I { economy = other(tone) or n > 0 }",
        "derive n = if { tone = Flat } then 1 else 2
derive other(t: Tone) = if { t = Warm } then Flat else Interest
invariant I { economy = other(tone) or n > 0 }",
    );
}

#[test]
fn every_member_is_named_once() {
    for (arms, message) in [
        (
            "Flat => 1",
            "match does not say what to do for Interest, Advance of Economy",
        ),
        (
            "Flat => 1 Interest | Flat => 2 Advance => 3",
            "match has Flat twice",
        ),
        (
            "Flat => 1 Warm => 2",
            "Warm is not a member of Economy, which match reads",
        ),
        (
            "Flat => 1 else => 2",
            "match has no else arm, so that a new member is not taken by it: list the members, A | B => value",
        ),
        (
            "Flat => 1 _ => 2",
            "match has no _ arm, so that a new member is not taken by it: list the members, A | B => value",
        ),
        (
            "",
            "match needs an arm for each member: match e { A => 1 B => 2 }",
        ),
        (
            "Flat(n) => 1 Interest => 2 Advance => 3",
            "Flat has no payload to name n",
        ),
        ("Flat -> 1", "expected =>, got \"->\""),
    ] {
        assert_eq!(
            error(&format!("derive n = match economy {{ {arms} }}")),
            format!("12: {message}")
        );
    }
    assert_eq!(
        error("derive n = match tone { Warm => 1 }"),
        "12: match does not say what to do for Flat of Tone"
    );
    for (arms, message) in [
        (
            "Open => 1 Paid(n) => n",
            "match does not say what to do for Sent of Order",
        ),
        ("Open() => 1", "a case without a payload is written Open =>"),
        (
            "Open | Paid(n) => 1",
            "a case listed with others cannot name its payload; give Paid its own arm",
        ),
        (
            "Paid(n) | Open => 1",
            "a case listed with others cannot name its payload; give Paid its own arm",
        ),
        (
            "Open(n) => 1 Paid | Sent => 2",
            "Open has no payload to name n",
        ),
        (
            "Paid(gold) => 1 Open | Sent => 2",
            "gold shadows another name",
        ),
        ("Paid(n) => 1 Open | Sent => n", "unknown name n"),
    ] {
        assert_eq!(
            error(&format!("derive x = match order {{ {arms} }}")),
            format!("12: {message}")
        );
    }
}

#[test]
fn the_subject_is_one_value_of_an_enum_or_a_variant() {
    assert!(
        error("derive n = match wish { Flat => 1 Interest => 2 Advance => 3 }")
            .contains("match needs one Economy. This value may be empty")
    );
    assert!(
        error("derive n = match gold { Flat => 1 }")
            .contains("match needs one value of an enum or a variant, got")
    );
    // Known to be there after `some`.
    same(
        "derive n = if { some wish } then match wish { Flat => 1 Interest | Advance => 2 } else 0",
        "derive n = if { some wish } then if { wish = Flat } then 1 else 2 else 0",
    );
}

#[test]
fn match_is_still_a_name() {
    let source = model(
        "var match: one Economy
  derive twice(match2: Economy) = match2
  behavior go() { guard { match = Flat economy = match } update { match = Interest economy = match } }
  invariant I { match != Advance or match in {Flat, Advance} }",
    );
    parse(&source.replace("gold = 0,", "gold = 0, match = Flat,"));
}

/// Each match repeats its subject, so nested ones stop at the size limit.
#[test]
fn an_expansion_is_bounded() {
    let mut subject = "economy".to_owned();
    for _ in 0..20 {
        subject = format!(
            "match {subject} {{ Flat => Interest Interest => Advance Advance => economy }}"
        );
    }
    let message = error(&format!("derive n = {subject}"));
    assert!(
        message.contains("nodes") || message.contains("limits"),
        "{message}"
    );
}

/// `is` in a condition shows that a payload is there, also written by hand.
#[test]
fn is_shows_the_payload() {
    parse(&model(
        "derive n = if { is(order, Paid) } then payload(order, Paid) + 1 else 0
behavior go() { guard { is(order, Paid) } update { gold = payload(order, Paid) } }",
    ));
    assert!(
        error("derive n = if { is(order, Sent) } then payload(order, Paid) + 1 else 0")
            .contains("may be empty")
    );
    assert!(
        error("derive n = if { is(order, Sent) } then 0 else payload(order, Paid) + 1")
            .contains("may be empty")
    );
}

/// The inner match is inside an arm that excluded `Open` and `Paid`, so its
/// last arm is never reached, and still has to be well typed.
#[test]
fn a_match_inside_an_arm_repeats_the_excluded_cases() {
    parse(&model(
        "derive n = match order {
    Open => 0
    Paid(a) => a
    Sent => match order { Sent => 1 Open => 2 Paid(b) => b + 1 }
  }",
    ));
}
