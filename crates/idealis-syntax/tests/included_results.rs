//! `purchase.ok` in a behavior that includes `purchase` (#404): the result
//! of the included behavior, in the including one's update and `return`.
//! Each model is compared with the one that repeats the expression, which is
//! a `derive` here so that a Bool stands as one value in both.
use idealis_syntax::{Model, parse};

const HEAD: &str = "enum Item = Bow | Sword
  data Offer = { item: Item, price: Nat }
  variant Box = Empty | Full(Nat)
  var gold: one Nat
  var owned: set Item
  var held: lone Item
  var refused: one Nat
  var box: one Box
  init { gold = 3, no owned, no held, refused = 0, box = Empty() }
  derive sold(item: Item) = gold >= 2 and item not in owned
  behavior purchase(item: Item) -> ok: Bool {
    update { if { gold >= 2, item not in owned } then { gold = gold - 2, owned = owned + item } }
    return gold >= 2 and item not in owned
  }
  scope Int = -9..9\n";

fn source(body: &str) -> String {
    format!("model M {{\n  {HEAD}  {body}\n}}\n")
}
fn model(body: &str) -> Model {
    let source = source(body);
    parse(&source).unwrap_or_else(|error| panic!("{error:?}\n{source}"))
}
/// `read` is accepted, and the checked model is that of `repeated`.
fn same(read: &str, repeated: &str) {
    let checked = |body: &str| {
        let model = model(body);
        format!("{:?}\n{:?}", model.actions, model.transitions)
    };
    assert_eq!(checked(read), checked(repeated), "{read}");
}
fn rejects(body: &str, part: &str) {
    match parse(&source(body)) {
        Ok(_) => panic!("accepted {body}"),
        Err(error) => assert!(error.message.contains(part), "{body}\n{}", error.message),
    }
}

const SOLD: &str = "sold(item)";

#[test]
fn a_behavior_returns_what_the_included_one_returns() {
    let buy = |value: &str| {
        format!(
            "behavior buy(item: Item) includes purchase(item) -> bought: Bool {{ return {value} }}"
        )
    };
    same(&buy("purchase.ok"), &buy(SOLD));
    same(&buy("not purchase.ok"), &buy(&format!("not {SOLD}")));
    same(
        &buy("purchase.ok or (gold = 0)"),
        &buy(&format!("{SOLD} or (gold = 0)")),
    );
    // It is a value of the declared type like any other.
    let refund = |value: &str| {
        format!(
            "behavior sell(item: Item) -> offer: Offer {{
    guard {{ item in owned }}
    update {{ owned = owned - item }}
    return Offer {{ item: item, price: gold }}
  }}
  behavior refund(item: Item) includes sell(item) -> paid: Int {{ return {value} }}"
        )
    };
    same(
        &refund("sell.offer.price + 1"),
        &refund("(Offer { item: item, price: gold }).price + 1"),
    );
}

/// The arguments stand where the included behavior reads its parameters.
#[test]
fn the_result_is_the_one_for_the_arguments_passed() {
    let swap = |value: &str| {
        format!(
            "behavior give(what: Item, extra: Nat) -> left: Int {{
    guard {{ what in owned }}
    update {{ owned = owned - what }}
    return #(owned - what) + extra
  }}
  behavior swap(old: Item) includes give(old, gold) -> n: Int {{ return {value} }}"
        )
    };
    same(&swap("give.left"), &swap("#(owned - old) + gold"));
}

#[test]
fn a_set_and_a_value_that_may_be_missing_keep_their_type() {
    let both = |lone: &str, set: &str| {
        format!(
            "behavior equip(item: Item) -> before: lone Item {{ update {{ held = item }} return held }}
  behavior list() -> unsold: set Item {{ return Item - owned }}
  behavior a(item: Item) includes equip(item) -> old: lone Item {{ return {lone} }}
  behavior b() includes list() -> n: set Item {{ return {set} + Bow }}"
        )
    };
    same(
        &both("equip.before", "list.unsold"),
        &both("held", "(Item - owned)"),
    );
    rejects(
        "behavior equip(item: Item) -> before: lone Item { update { held = item } return held }
  behavior a(item: Item) includes equip(item) -> old: Item { return equip.before }",
        "old needs one value of Item",
    );
    rejects(
        "behavior a(item: Item) includes purchase(item) -> n: Nat { return purchase.ok }",
        "n is Set[Nat], but the value is Set[Bool]",
    );
}

/// The included behavior's guard shows that `payload` is one value, in its
/// own `return` and in the including behavior (#412).
#[test]
fn a_result_needs_no_guard_of_the_including_behavior() {
    let open = |value: &str, bonus: &str| {
        format!(
            "behavior take() -> got: Nat {{
    guard {{ is(box, Full) }}
    update {{ box = Empty() }}
    return payload(box, Full)
  }}
  behavior open() includes take() -> sum: Int {{
    {bonus}
    return {value}
  }}
  transition Sum on open {{ sum > 0 }}"
        )
    };
    let checked = model(&open("take.got + 1", ""));
    let text = format!("{checked:?}");
    assert!(!text.contains("take"), "{text}");
    same(
        &open("take.got + 1", ""),
        &open("payload(box, Full) + 1", ""),
    );
    // Without that guard, the including behavior has to look into the box.
    rejects(
        "behavior empty() { update { box = Empty() } }
  behavior open() includes empty() -> sum: Int { return payload(box, Full) + 1 }",
        "exactly one integer",
    );
    let looked = "guard { is(box, Full) }";
    same(
        &open("take.got + 1", looked),
        &open("payload(box, Full) + 1", looked),
    );
}

/// `x'` is the value after the whole step, in the update the one that the
/// included update assigns.
#[test]
fn a_result_reads_the_state_after_the_step() {
    let pay = |update: &str, value: &str| {
        format!(
            "behavior spend(n: Nat) -> left: Nat {{ guard {{ n <= gold }} update {{ gold = gold - n }} return gold' }}
  behavior pay() includes spend(1) -> rest: Nat {{ update {{ refused = {update} }} return {value} }}"
        )
    };
    same(&pay("spend.left", "spend.left"), &pay("gold'", "gold'"));
    let pass = |update: &str, value: &str| {
        format!(
            "behavior look() -> seen: Nat {{ return refused' }}
  behavior pass() includes look() -> n: Nat {{ update {{ {update} }} return {value} }}"
        )
    };
    // The including behavior changes what the result reads.
    same(
        &pass("refused = refused + 1", "look.seen"),
        &pass("refused = refused + 1", "refused'"),
    );
    // Nothing changes it, so it has one value.
    same(
        &pass("gold = look.seen", "look.seen"),
        &pass("gold = refused", "refused'"),
    );
    rejects(
        &pass("refused = look.seen", "look.seen"),
        "pass: refused reads look.seen, which reads refused after the step",
    );
}

#[test]
fn an_update_reads_the_result() {
    let buy = |value: &str| {
        format!(
            "behavior buy(item: Item) includes purchase(item) {{
    update {{
      let done = {value}
      if {{ not done }} then {{ refused = refused + 1 }}
      held = if {{ {value} }} then item else held
    }}
  }}"
        )
    };
    same(&buy("purchase.ok"), &buy(SOLD));
}

#[test]
fn results_pass_through_nested_includes() {
    let nested = |inner: &str, outer: &str| {
        format!(
            "behavior outer(b: Item) includes inner(b, b) -> both: Bool {{ return {outer} }}
  behavior inner(a: Item, c: Item) includes purchase(a) -> fine: Bool {{ return {inner} and (c = Bow) }}
  transition Fine on outer {{ both implies b in after(owned) }}"
        )
    };
    same(
        &nested("purchase.ok", "inner.fine"),
        &nested("sold(a)", "bool { sold(b) and (b = Bow) }"),
    );
}

/// Every alternative includes what stands after the parameters.
#[test]
fn alternatives_share_the_result_of_a_header_include() {
    let split = |value: &str| {
        format!(
            "behavior praise() {{ guard {{ gold > 0 }} update {{ refused = 0 }} }}
  behavior scold() {{ guard {{ gold = 0 }} update {{ refused = 1 }} }}
  behavior buy(item: Item) includes purchase(item) -> bought: Bool {{
    when {{ gold > 0 }} includes praise() or when {{ gold = 0 }} includes scold()
    return {value}
  }}
  transition Bought on buy {{ bought implies item in after(owned) }}"
        )
    };
    same(&split("purchase.ok"), &split(SOLD));
    let one = |value: &str| {
        format!(
            "behavior buy(item: Item) -> bought: Bool {{
    when {{ gold > 0 }} includes purchase(item)
    return {value}
  }}"
        )
    };
    same(&one("purchase.ok"), &one(SOLD));
    rejects(
        "behavior skip() { guard { gold = 0 } }
  behavior buy(item: Item) -> bought: Bool {
    when { gold > 0 } includes purchase(item) or when { gold = 0 } includes skip()
    return purchase.ok
  }",
        "purchase.ok: an alternative includes purchase, and all alternatives share the update and the return after them; read it in the update or the return of the alternative: includes purchase(…) { return purchase.ok }",
    );
}

#[test]
fn a_result_is_read_only_where_its_step_is_included() {
    let include = "includes purchase(item) -> bought: Bool";
    let only = "purchase.ok is what purchase returns: the update and return of a behavior that includes purchase read it, and a transition on purchase reads it as ok";
    for body in [
        format!(
            "behavior buy(item: Item) {include} {{ guard {{ purchase.ok }} return (gold = 0) }}"
        ),
        "behavior look() -> r: Bool { return purchase.ok }".to_owned(),
        "invariant Sold { purchase.ok }".to_owned(),
        "derive could = purchase.ok".to_owned(),
        "transition Sold on purchase { purchase.ok }".to_owned(),
    ] {
        rejects(&body, only);
    }
    rejects(
        &format!("behavior buy(item: Item) {include} {{ return ok }}"),
        "unknown name ok: write purchase.ok to read what purchase returns",
    );
    rejects(
        &format!("behavior buy(item: Item) {include} {{ return purchase.fine }}"),
        "purchase returns ok, not fine",
    );
    rejects(
        "behavior wait() { guard { gold = 0 } }
  behavior nap() includes wait() -> n: Nat { return wait.n }",
        "wait returns nothing; declare it after the parameters: behavior wait(…) -> n: Type",
    );
    rejects(
        &format!("behavior buy(item: Item) {include} {{ return purchase.ok' }}"),
        "purchase.ok is one value of the step; read it without '",
    );
    let twice =
        "behavior both(a: Item, b: Item) includes list(a), list(b) -> n: Bool { return VALUE }
  behavior list(item: Item) -> old: Bool { return item in owned }";
    model(&twice.replace("VALUE", "(a = b)"));
    rejects(
        &twice.replace("VALUE", "list.old"),
        "list is included more than once, so list.old may be the result of either",
    );
}

/// The names of the including behavior do not meet those of the result.
#[test]
fn names_do_not_capture() {
    let ask = |value: &str| {
        format!(
            "behavior count(low: Item) -> n: Bool {{ return all item: owned | item != low or gold > 0 }}
  behavior ask(item: Item) includes count(item) -> r: Bool {{ return {value} }}"
        )
    };
    same(
        &ask("count.n"),
        &ask("all _rmodel_bound_0: owned | _rmodel_bound_0 != item or gold > 0"),
    );
    // Inside a binder of the same name, too: a model read back from the IR
    // may not have one inside the other.
    let each = |value: &str| {
        format!(
            "behavior count(low: Item) -> n: Bool {{ return all x: owned | x != low or gold > 0 }}
  behavior ask(item: Item) includes count(item) -> r: Bool {{
    update {{ refused = #select(x: Item | {value} and x != item) }}
    return some x: Item | {value} and (x = item)
  }}"
        )
    };
    same(
        &each("count.n"),
        &each("bool { all _rmodel_bound_0: owned | _rmodel_bound_0 != item or gold > 0 }"),
    );
    // The including behavior may name its own binding as the result.
    let buy = |value: &str| {
        format!(
            "behavior buy(item: Item) includes purchase(item) -> bought: Bool {{
    update {{ let ok = refused + 1  refused = ok }}
    return {value}
  }}"
        )
    };
    same(&buy("purchase.ok"), &buy(SOLD));
}

#[test]
fn a_behavior_that_includes_itself_is_still_refused() {
    rejects(
        "behavior a() includes b() -> n: Nat { return b.n }
  behavior b() includes a() -> n: Nat { return a.n }",
        "includes itself",
    );
}

/// A composition renames a result that has the name of a declaration of the
/// root, and every `behavior.result` that reads it (#227).
#[test]
fn a_read_belongs_to_the_result_it_names() {
    let source = "model M {
  data Pair = { left: Nat, ok: Bool }
  var ok: one Nat
  init { ok = 0 }
  behavior a(left: Nat) -> ok: Bool { return (left = 0) }
  behavior b(left: Nat) includes a(left) -> both: Bool { return a.ok and left > 0 }
  behavior c(p: Pair) -> r: Bool { return p.ok }
}";
    let binders = idealis_syntax::binders(source).unwrap();
    let text = |offset: usize| &source[offset - 2..offset + 2];
    let result = (binders.iter())
        .find(|binder| binder.name == "ok" && binder.parameter_of.as_deref() == Some("a"))
        .unwrap();
    assert!(result.shadows);
    assert_eq!(
        result.uses.iter().map(|&at| text(at)).collect::<Vec<_>>(),
        ["a.ok"]
    );
    assert!(result.ambiguous.is_empty(), "{result:?}");
}

/// A config and a model read back from the IR are checked with the value in
/// place of the result, so the source is, too.
#[test]
fn the_value_is_checked_where_it_is_read() {
    let look = |value: &str, config: &str| {
        format!(
            "behavior look() -> seen: lone Nat {{ return {value} }}
  behavior next() includes look() -> n: Int {{
    update {{ refused = if {{ some look.seen }} then look.seen + 1 else 0 }}
    return if {{ some look.seen }} then look.seen + 1 else 0
  }}
  {config}"
        )
    };
    for config in ["", "config small { }"] {
        model(&look("if { some held } then gold else none", config));
        rejects(
            &look("none", config),
            "next: with the value returned in the place of look.seen: arithmetic needs integers",
        );
    }
}

/// What one alternative assigns and another leaves is the value after the
/// step that each of them is.
#[test]
fn an_update_reads_the_step_of_its_alternative() {
    let go = |value: &str, more: &str| {
        format!(
            "behavior look() -> seen: Nat {{ return gold' }}
  behavior up() {{ guard {{ gold < 2 }} update {{ gold = gold + 1 }} }}
  behavior stay() {{ guard {{ gold >= 2 }} {more} }}
  behavior go() includes look() {{
    when {{ refused = 0 }} includes up() or when {{ refused = 0 }} includes stay()
    update {{ refused = {value} }}
  }}"
        )
    };
    let checked = model(&go("look.seen", ""));
    let refused = |action: &str| {
        let action = checked.actions.iter().find(|a| a.name == action).unwrap();
        let (_, value) = action
            .assignments
            .iter()
            .find(|(var, _)| var == "refused")
            .unwrap();
        format!("{value:?}")
    };
    assert_eq!(refused("go_stay"), r#"Name("gold")"#);
    assert!(
        refused("go_up").starts_with("Arith(Add, Name(\"gold\")"),
        "{}",
        refused("go_up")
    );
    // `x'` written by hand needs an included update in every alternative.
    rejects(&go("gold'", ""), "no included behavior assigns it");
    same(
        &go("look.seen", "update { gold = 2 }"),
        &go("gold'", "update { gold = 2 }"),
    );
}

/// A binding of the update is not read by the name of a field or a result.
#[test]
fn a_return_reads_a_field_with_the_name_of_an_update_binding() {
    model(
        "behavior sell(offer: Offer) -> r: Nat { update { let price = gold + 1  gold = price } return offer.price }",
    );
    rejects(
        "behavior sell() -> r: Int { update { let price = gold + 1  gold = price } return price }",
        "sell: return reads price, a binding of sell's update; bind it in guard",
    );
}
