//! `behavior b(…) -> name: T { … return e }` (#395): conformance compares
//! what the implementation returns with the model's result.
use idealis_check::conform::{
    Budget, Driver, Reply, Report, Status, conform, conform_observed, reachable_states,
};
use idealis_check::ir;
use serde_json::{Value, json};
use shop::{Item, Offer};
use std::collections::BTreeSet;

#[rustfmt::skip]
#[path = "generated/shop.rs"]
mod shop;

const SHOP: &str = include_str!("../../../fixtures/results/shop.ideal");

const RIGHT: u8 = 0;
/// Says that every offer was bought.
const OFFER: u8 = 1;
/// Returns the item now held.
const EQUIP: u8 = 2;
/// Lists what is owned.
const LIST: u8 = 3;
/// Returns the coins before the sale.
const SELL: u8 = 4;

struct Shop<const FAULT: u8> {
    gold: u64,
    owned: BTreeSet<Item>,
    held: Option<Item>,
}

fn price(item: Item) -> u64 {
    match item {
        Item::Bow => 1,
        Item::Sword => 2,
    }
}

impl<const FAULT: u8> shop::Shop for Shop<FAULT> {
    fn new(_: &shop::Config) -> Self {
        Self {
            gold: 3,
            owned: BTreeSet::new(),
            held: None,
        }
    }
    fn state(&self) -> shop::State {
        shop::State {
            gold: self.gold,
            owned: self.owned.clone(),
            held: self.held,
        }
    }
    fn offer(&mut self, item: Item) -> Option<bool> {
        if self.owned.contains(&item) {
            return None;
        }
        let bought = self.gold >= price(item);
        if bought {
            self.gold -= price(item);
            self.owned.insert(item);
        }
        Some(bought || FAULT == OFFER)
    }
    fn equip(&mut self, item: Item) -> Option<Option<Item>> {
        if !self.owned.contains(&item) {
            return None;
        }
        let before = self.held.replace(item);
        Some(if FAULT == EQUIP { self.held } else { before })
    }
    fn list(&mut self) -> Option<BTreeSet<Item>> {
        let owned = |item: &Item| self.owned.contains(item);
        Some(
            Item::ALL
                .into_iter()
                .filter(|item| owned(item) == (FAULT == LIST))
                .collect(),
        )
    }
    fn sell(&mut self, item: Item) -> Option<Offer> {
        if self.held == Some(item) || !self.owned.remove(&item) {
            return None;
        }
        let before = self.gold;
        self.gold += price(item);
        Some(Offer {
            item,
            price: if FAULT == SELL { before } else { self.gold },
        })
    }
    fn drop(&mut self) -> bool {
        self.held.take().is_some()
    }
}

#[test]
fn an_implementation_with_the_right_results_conforms() {
    let report = shop::conformance::<Shop<RIGHT>>(Budget::default());
    assert_eq!(report.status, Status::Matched, "{report:?}");
}

/// Every faulty implementation reaches the model's states: only what it
/// returns tells it apart.
#[test]
fn wrong_results_are_found() {
    for (report, length, result, expected, actual) in [
        (
            shop::conformance::<Shop<EQUIP>>(Budget::default()),
            2,
            "before",
            json!(null),
            json!("Bow"),
        ),
        (
            shop::conformance::<Shop<LIST>>(Budget::default()),
            1,
            "unsold",
            json!(["Bow", "Sword"]),
            json!([]),
        ),
        (
            shop::conformance::<Shop<SELL>>(Budget::default()),
            2,
            "sold",
            json!({"item": "Bow", "price": 3}),
            json!({"item": "Bow", "price": 2}),
        ),
    ] {
        assert_eq!(report.status, Status::Mismatch, "{result}: {report:?}");
        let failure = report.failure.unwrap();
        assert_eq!(failure.reason, format!("a different result {result}"));
        assert_eq!(failure.path.len(), length, "{failure:?}");
        assert_eq!((failure.expected, failure.actual), (expected, actual));
    }
    // With three coins every offer succeeds; with two, the last one fails.
    let poor = SHOP.replace("gold = 3,", "gold = 2,");
    let model = idealis_model::parse(&poor).unwrap();
    let mut driver = Poor(shop::Driver::<Shop<OFFER>>(None));
    let report = conform(&model, &mut driver, Budget::default());
    assert_eq!(report.status, Status::Mismatch, "{report:?}");
    let failure = report.failure.unwrap();
    assert_eq!(failure.reason, "a different result bought");
    assert_eq!(
        (failure.expected, failure.actual),
        (json!(false), json!(true))
    );
}

/// The shop with two coins.
struct Poor<D>(D);
impl<const FAULT: u8> Driver for Poor<shop::Driver<Shop<FAULT>>> {
    fn reset(&mut self, config: &Value) -> Result<Value, String> {
        self.0.reset(config)?;
        let shop = self.0.0.as_mut().unwrap();
        shop.gold = 2;
        Ok(shop::Shop::state(shop).to_json())
    }
    fn apply(&mut self, command: &Value) -> Result<(bool, Value), String> {
        self.0.apply(command)
    }
    fn answer(&mut self, command: &Value) -> Result<Reply, String> {
        self.0.answer(command)
    }
}

/// A counter that answers with `reply` for every command.
struct Fixed {
    result: Option<Value>,
    old: bool,
    n: i64,
}
impl Driver for Fixed {
    fn reset(&mut self, _: &Value) -> Result<Value, String> {
        self.n = 0;
        Ok(json!({"n": 0}))
    }
    fn apply(&mut self, _: &Value) -> Result<(bool, Value), String> {
        if self.n == 2 {
            return Ok((false, json!({"n": 2})));
        }
        self.n += 1;
        Ok((true, json!({"n": self.n})))
    }
    fn answer(&mut self, command: &Value) -> Result<Reply, String> {
        let (accepted, state) = self.apply(command)?;
        // A driver written before results answers without one.
        let result = self.result.clone().filter(|_| !self.old);
        Ok(Reply {
            accepted,
            state,
            result,
        })
    }
}

fn counter(header: &str, end: &str) -> idealis_model::Model {
    let source = format!(
        "model Counter {{
  var n: one Nat
  init {{ n = 0 }}
  behavior inc(){header} {{ guard {{ n < 2 }} update {{ n = n + 1 }} {end} }}
  scope Int = 0..2
}}"
    );
    idealis_model::parse(&source).unwrap_or_else(|error| panic!("{error:?}\n{source}"))
}
fn fixed(model: &idealis_model::Model, result: Option<Value>, old: bool) -> Report {
    conform(model, &mut Fixed { result, old, n: 0 }, Budget::default())
}

#[test]
fn a_driver_without_the_result_is_an_error() {
    let model = counter(" -> small: Bool", "return n < 2");
    assert_eq!(
        fixed(&model, Some(json!(true)), false).status,
        Status::Matched
    );
    let report = fixed(&model, Some(json!(true)), true);
    assert_eq!(report.status, Status::Error, "{report:?}");
    assert_eq!(
        report.detail.as_deref(),
        Some("inc returns small, but the driver's answer has no result")
    );
}

/// The schema decides before the comparison, as for a state.
#[test]
fn a_result_that_does_not_fit_its_type_is_invalid() {
    let model = counter(" -> small: Bool", "return n < 2");
    let report = fixed(&model, Some(json!("true")), false);
    assert_eq!(report.status, Status::Invalid, "{report:?}");
    assert_eq!(
        report.failure.unwrap().expected,
        json!("the result of inc in the JSON Schema")
    );
}

/// A driver may answer more than the model asks: it keeps conforming when
/// the model has no result.
#[test]
fn an_extra_result_is_ignored() {
    let report = fixed(&counter("", ""), Some(json!(7)), false);
    assert_eq!(report.status, Status::Matched, "{report:?}");
}

/// Two hidden states show the same; the result tells which one the
/// implementation is in, and the search keeps only that one.
#[test]
fn a_result_narrows_the_hidden_states() {
    const MODEL: &str = "model Coin {
  enum Side = Heads | Tails
  var side: one Side
  var shown: one Bool
  init { shown = false }
  behavior look() -> seen: Side { guard { not shown } update { shown = true } return side }
  behavior again() -> seen: Side { guard { shown } return side }
}";
    struct Coin {
        second: &'static str,
        shown: bool,
    }
    impl Driver for Coin {
        fn reset(&mut self, _: &Value) -> Result<Value, String> {
            self.shown = false;
            Ok(json!({"shown": false}))
        }
        fn apply(&mut self, _: &Value) -> Result<(bool, Value), String> {
            unreachable!("conform asks for the result")
        }
        fn answer(&mut self, command: &Value) -> Result<Reply, String> {
            let look = command["kind"] == "look";
            let accepted = look != self.shown;
            self.shown |= look;
            Ok(Reply {
                accepted,
                state: json!({"shown": self.shown}),
                result: Some(json!(if look { "Heads" } else { self.second })),
            })
        }
    }
    let model = idealis_model::parse(MODEL).unwrap();
    let run = |second| {
        let mut coin = Coin {
            second,
            shown: false,
        };
        conform_observed(&model, &mut coin, Budget::default(), &["shown".into()])
    };
    let same = run("Heads");
    assert_eq!(same.status, Status::Matched, "{same:?}");
    let changed = run("Tails");
    assert_eq!(changed.status, Status::Mismatch, "{changed:?}");
    let failure = changed.failure.unwrap();
    assert_eq!(failure.reason, "a different result seen");
    assert_eq!(failure.expected, json!("Heads"));
}

/// The result is no part of the state: the same model without results has
/// the same states and the same IR apart from the results.
#[test]
fn results_change_neither_states_nor_properties() {
    let with = idealis_model::parse(SHOP).unwrap();
    let mut without = with.clone();
    for action in &mut without.actions {
        action.result = None;
    }
    assert_eq!(
        reachable_states(&with).unwrap(),
        reachable_states(&without).unwrap()
    );
    let mut stripped = ir::to_ir(&with).unwrap();
    for action in &mut stripped.actions {
        action.result = None;
    }
    assert_eq!(
        serde_json::to_value(&stripped).unwrap(),
        serde_json::to_value(ir::to_ir(&without).unwrap()).unwrap()
    );
}

/// The IR carries the result, with the assigned value in place of `x'`.
#[test]
fn the_ir_round_trips_a_result() {
    let model = idealis_model::parse(SHOP).unwrap();
    let ir = ir::to_ir(&model).unwrap();
    let json = serde_json::to_value(&ir).unwrap();
    let results: Vec<_> = json["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|action| (&action["result"]["name"], &action["result"]["mult"]))
        .collect();
    assert_eq!(
        json!(results),
        json!([
            ["bought", "one"],
            ["before", "lone"],
            ["unsold", "set"],
            ["sold", "one"],
            [null, null]
        ])
    );
    assert!(json["actions"][4].get("result").is_none());
    let back = ir::from_ir(&ir).unwrap();
    assert_eq!(
        serde_json::to_value(ir::to_ir(&back).unwrap()).unwrap(),
        json
    );
    // `x'` of a Nat holds an integer expression that storage checks.
    let model = counter(" -> now: Nat", "return n'");
    let back = ir::from_ir(&ir::to_ir(&model).unwrap()).unwrap();
    assert_eq!(back.actions[0].result, model.actions[0].result);
}

/// `Results` is a definition of the schema, and a sort of that name moves.
#[test]
fn a_sort_named_results_keeps_a_definition() {
    let source = "model M {
  enum Results = Won | Lost
  var last: one Results
  init { last = Won }
  behavior play(next: Results) -> before: Results { update { last = next } return last }
}";
    let model = idealis_model::parse(source).unwrap();
    let schema: Value =
        serde_json::from_str(&idealis_model::bindings::json_schema(&model)).unwrap();
    assert_eq!(
        schema["$defs"]["__idealis_Results"]["enum"],
        json!(["Won", "Lost"])
    );
    idealis_check::schema::validate_at(
        &schema,
        "/$defs/Results/properties/play",
        "/result",
        &json!("Won"),
    )
    .unwrap();
}

/// A component's result may have the name of a declaration of the root; the
/// composition renames it and shows it as the component writes it.
#[test]
fn a_component_result_keeps_its_written_name() {
    let dir = std::env::temp_dir().join(format!("idealis-results-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("counter.ideal"),
        "export model Counter {
  var n: one Nat
  init { n = 0 }
  behavior inc() -> total: Int { guard { n < 2 } update { n = n + 1 } return n + 1 }
}\n",
    )
    .unwrap();
    let root = dir.join("root.ideal");
    std::fs::write(
        &root,
        "import { Counter } from \"./counter.ideal\"
model Root {
  instance a = Counter
  instance b = Counter
  var total: one Nat
  init { total = 0 }
  behavior twice() includes a.inc() -> sum: Int { update { total = total + 1 } return a.n' + total' }
  behavior reset() -> last: Nat { update { total = 0 } return total }
  scope Int = 0..3
}\n",
    )
    .unwrap();
    let model = idealis_check::project::load_model_source(root.to_str().unwrap());
    let (model, _) = model.unwrap_or_else(|error| panic!("{error}"));
    std::fs::remove_dir_all(&dir).unwrap();
    let ir = ir::to_ir(&model).unwrap();
    let shown: Vec<_> = ir
        .actions
        .iter()
        .map(|action| {
            let result = action.result.as_ref().unwrap();
            (
                action.name.as_str(),
                result.written.as_deref().unwrap_or(&result.name),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [("twice", "sum"), ("reset", "last"), ("b_inc", "total")]
    );
}

/// A transition on a behavior reads its result by name (#400). The checked
/// model holds the value, so every checker and the JSON IR judge it.
#[test]
fn every_checker_judges_a_transition_that_reads_a_result() {
    let source = SHOP.replace(
        "  invariant Coins",
        "  transition Paid on offer { bought iff item in after(owned) }
  transition AlwaysBought on offer expect violated { bought }
  transition Swapped on equip { no before or before in owned, after(held) = item }
  transition Complete on list { all i: Item | i in unsold iff i not in owned }
  transition Refunded on sell { sold.item = item, sold.price = gold + price(item) }
  invariant Coins",
    );
    let source = source.replace(
        "transition AlwaysBought on offer expect violated",
        "transition AlwaysBought expect violated on offer",
    );
    // With two coins an offer can be refused.
    let source = source.replace("gold = 3,", "gold = 2,");
    let model = idealis_model::parse(&source).unwrap_or_else(|error| panic!("{error}"));
    let dir = std::env::temp_dir().join(format!("idealis-result-reads-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("shop.ideal"), &source).unwrap();
    let ir = serde_json::to_string(&ir::to_ir(&model).unwrap()).unwrap();
    std::fs::write(dir.join("shop.json"), ir).unwrap();
    for file in ["shop.ideal", "shop.json"] {
        for checker in ["reference", "explicit", "rprob"] {
            let output = std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
                .args([dir.join(file).to_str().unwrap(), "--checker", checker])
                .output()
                .unwrap();
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            let verdicts: Vec<_> = report
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| {
                    (
                        entry["question"].as_str().unwrap(),
                        entry["answers"][0]["verdict"].as_str().unwrap(),
                    )
                })
                .filter(|(question, _)| !["Coins", "Declarations"].contains(question))
                .collect();
            assert_eq!(
                verdicts,
                [
                    ("Paid", "holds"),
                    ("AlwaysBought", "violated"),
                    ("Swapped", "holds"),
                    ("Complete", "holds"),
                    ("Refunded", "holds"),
                ],
                "{file} {checker}"
            );
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// In a composition the root and the component read the result as the
/// component writes it, although the composition renames it.
#[test]
fn a_composition_reads_the_result_of_an_instance() {
    let dir = std::env::temp_dir().join(format!("idealis-result-parts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("counter.ideal"),
        "export model Counter {
  var n: one Nat
  init { n = 0 }
  behavior inc() -> total: Int { guard { n < 2 } update { n = n + 1 } return n' }
  transition Counts on inc { total = n + 1 }
}\n",
    )
    .unwrap();
    let root = dir.join("root.ideal");
    std::fs::write(
        &root,
        "import { Counter } from \"./counter.ideal\"
model Root {
  instance a = Counter
  instance b = Counter
  var total: one Nat
  init { total = 0 }
  behavior both() includes a.inc() { update { total = total + 1 } }
  transition Seen on b.inc { total = after(b.n) }
  scope Int = 0..3
}\n",
    )
    .unwrap();
    let loaded = idealis_check::project::load_model_source(root.to_str().unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
    let (model, _) = loaded.unwrap_or_else(|error| panic!("{error}"));
    let judged: Vec<_> = model
        .transitions
        .iter()
        .map(|check| (check.name.as_str(), check.actions.concat()))
        .collect();
    assert_eq!(
        judged,
        [
            ("Seen", "b_inc".to_owned()),
            ("a_Counts", "both".to_owned()),
            ("b_Counts", "b_inc".to_owned())
        ]
    );
    // `total` is the result, as a parameter's name is the parameter; the
    // root's variable of that name is read in a transition on no behavior.
    for check in &model.transitions {
        assert!(!format!("{:?}", check.formulas).contains("total"));
    }
    // #402: a mutant changes the instance's result in both properties.
    let report = idealis_check::mutate::mutate(
        &model,
        &idealis_check::Selection::Auto,
        idealis_check::Budget::default(),
    );
    let mutant = (report.mutants.iter())
        .find(|mutant| mutant.id == "return-state:b_inc.b_n")
        .unwrap_or_else(|| panic!("{report:?}"));
    assert!(
        matches!(&mutant.outcome, idealis_check::mutate::Outcome::Killed { by } if by == "Seen"),
        "{mutant:?}"
    );
}

/// #404: the root reads the results of two instances of one component, and
/// the component those of its own behaviors, by the names it writes.
#[test]
fn a_composition_returns_the_results_of_its_instances() {
    let dir = std::env::temp_dir().join(format!("idealis-result-wrap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("counter.ideal"),
        "export model Counter {
  var n: one Nat
  init { n = 0 }
  behavior inc(by: Nat) -> total: Int { guard { n + by < 3 } update { n = n + by } return n' }
  behavior twice() includes inc(2) -> size: Int { return inc.total * 2 }
}\n",
    )
    .unwrap();
    let load = |body: &str| {
        let root = dir.join("root.ideal");
        std::fs::write(
            &root,
            format!(
                "import {{ Counter }} from \"./counter.ideal\"
model Root {{
  instance a = Counter
  instance b = Counter
  var total: one Nat
  init {{ total = 0 }}
  {body}
  scope Int = 0..3
}}\n"
            ),
        )
        .unwrap();
        idealis_check::project::load_model_source(root.to_str().unwrap()).map(|(model, _)| model)
    };
    let results = |model: &idealis_model::Model| -> Vec<_> {
        (model.actions.iter())
            .map(|action| {
                let result = action.result.as_ref().map(|result| result.value.clone());
                (action.name.clone(), action.assignments.clone(), result)
            })
            .collect()
    };
    let both = |total: &str, sum: &str| {
        let body = format!(
            "behavior both(k: Nat) includes a.inc(k), b.inc(1) -> sum: Int {{
    update {{ total = {total} }}
    return {sum}
  }}
  behavior double() includes a.twice() -> size: Int {{ return a.twice.size }}"
        );
        results(&load(&body).unwrap_or_else(|error| panic!("{error}")))
    };
    assert_eq!(
        both("a.inc.total", "a.inc.total - b.inc.total"),
        both("a.n'", "a.n' - b.n'")
    );
    let error = |body: &str| load(body).expect_err("an error");
    let message = error("behavior only() includes a.inc(1) -> sum: Int { return b.inc.total }");
    assert!(
        message.contains("b.inc.total is what b.inc returns: the update and return of a behavior that includes b.inc read it"),
        "{message}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// #404: a wrapper that returns what the wrapped behavior returns, in every
/// checker and read back from the IR.
#[test]
fn every_checker_judges_a_wrapped_result() {
    let source = SHOP.replace(
        "  invariant Coins",
        "  var refused: one Nat
  init { refused = 0 }
  behavior ask(item: Item) includes offer(item) -> sold: Bool {
    guard { refused < 2 }
    update { refused = if { offer.bought } then refused else refused + 1 }
    return offer.bought and gold' >= 0
  }
  transition Sold on ask { sold iff item in after(owned) }
  transition Counted on ask { sold iff after(refused) = refused }
  transition AlwaysSold expect violated on ask { sold }
  invariant Coins",
    );
    // With two coins an offer can be refused.
    let source = source.replace("gold = 3,", "gold = 2,");
    let model = idealis_model::parse(&source).unwrap_or_else(|error| panic!("{error}"));
    let ir = ir::to_ir(&model).unwrap();
    let again = ir::to_ir(&ir::from_ir(&ir).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(&again).unwrap(),
        serde_json::to_value(&ir).unwrap()
    );
    let dir = std::env::temp_dir().join(format!("idealis-result-ask-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("shop.ideal"), &source).unwrap();
    std::fs::write(dir.join("shop.json"), serde_json::to_string(&ir).unwrap()).unwrap();
    for file in ["shop.ideal", "shop.json"] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .args([dir.join(file).to_str().unwrap(), "--checker", "all"])
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        for (question, verdict) in [
            ("Sold", "holds"),
            ("Counted", "holds"),
            ("AlwaysSold", "violated"),
        ] {
            let entry = (report.as_array().unwrap().iter())
                .find(|entry| entry["question"] == question)
                .unwrap();
            let answers = entry["answers"].as_array().unwrap();
            assert!(answers.len() >= 3, "{file} {entry}");
            for answer in answers {
                assert_eq!(answer["verdict"], verdict, "{file} {question} {answer}");
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// #402: the implementation's results tell every mutant of a result apart.
#[test]
fn conformance_kills_the_mutants_of_a_result() {
    use idealis_check::mutate::{Outcome, Status};
    let model = idealis_model::parse(SHOP).unwrap();
    let mut driver = shop::Driver::<Shop<RIGHT>>(None);
    let report = idealis_check::mutate::conform(&model, &mut driver, Budget::default(), None);
    assert_eq!(report.status, Status::Completed, "{report:?}");
    let returned: Vec<_> = (report.mutants.iter())
        .filter(|mutant| mutant.id.contains("return"))
        .map(|mutant| (mutant.id.as_str(), &mutant.outcome))
        .collect();
    let killed = Outcome::Killed {
        by: "conform mismatch".into(),
    };
    assert_eq!(
        returned,
        [
            ("compare:offer.return.0", &killed),
            ("compare:offer.return.1", &killed),
            ("return-state:offer.gold", &killed),
            ("return-drop:equip", &killed),
            ("return-state:equip.held", &killed),
            ("return-drop:list", &killed),
            ("return-state:sell.gold", &killed),
        ]
    );
}

/// #402: a reader of the IR answers a property with `formula`, and `mutate`
/// with `named`, so the two have to agree; so do the alternatives on what
/// the behavior declares.
#[test]
fn an_ir_whose_results_disagree_is_refused() {
    let source = "model M {
  var gold: one Nat
  init { gold = 1 }
  behavior keep() { guard { gold < 9 } }
  behavior spend() { guard { gold > 0 } update { gold = gold - 1 } }
  behavior act(up: Bool) -> left: Nat {
    when { up } includes keep() or when { not up } includes spend()
    return gold'
  }
  transition Left on act { left = after(gold) }
  scope Int = 0..1
}";
    let model = idealis_model::parse(source).unwrap();
    let written = serde_json::to_value(ir::to_ir(&model).unwrap()).unwrap();
    let read = |ir: &Value| ir::parse(&ir.to_string()).map(|(model, _)| model);
    let again = serde_json::to_value(ir::to_ir(&read(&written).unwrap()).unwrap()).unwrap();
    assert_eq!(again, written);
    let index = |name: &str| {
        let actions = written["actions"].as_array().unwrap();
        actions.iter().position(|a| a["name"] == name).unwrap()
    };
    let (keep, spend) = (index("act_keep"), index("act_spend"));
    assert_eq!(written["actions"][keep]["behavior"], "act");
    // The others are behaviors of their own name.
    let named = |action: &Value| action.get("behavior").is_some();
    let actions = written["actions"].as_array().unwrap();
    assert_eq!(actions.iter().filter(|action| named(action)).count(), 2);

    let refused = |change: &dyn Fn(&mut Value), message: &str| {
        let mut ir = written.clone();
        change(&mut ir);
        let error = read(&ir).unwrap_err();
        assert!(error.contains(message), "{error}");
    };
    let before = json!({"op": "name", "name": "gold"});
    for changed in [vec![spend], vec![keep, spend]] {
        refused(
            &|ir| {
                for action in &changed {
                    ir["actions"][*action]["result"]["value"] = before.clone();
                }
            },
            "transition Left: formula is not named with the result's value",
        );
    }
    // Each may return a value of its own (#409), of the one result.
    refused(
        &|ir| ir["actions"][spend]["result"]["name"] = json!("right"),
        "act_spend: act declares another result in another alternative",
    );
    refused(
        &|ir| ir["actions"][keep]["behavior"] = json!("act_spend"),
        "act_keep: an alternative of act_spend, which is another behavior",
    );
    // #405: one alternative cannot answer for the behavior alone.
    for silent in [keep, spend] {
        refused(
            &|ir| {
                ir["actions"][silent]
                    .as_object_mut()
                    .unwrap()
                    .remove("result");
            },
            "act declares another result in another alternative",
        );
    }
}
