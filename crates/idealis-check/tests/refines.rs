//! `refines` (#323): every step of a detailed model, seen through the
//! abstract model's variables, is a step of the abstract model or leaves
//! them unchanged, and every initial state is an abstract initial state.
use idealis_check::conform::{RefineStatus, refines};
use serde_json::json;

const JOB: &str = "
enum Phase = Idle | Running | Done
model Job {
  var phase: one Phase
  init { phase = Idle }
  behavior start() {
    guard { phase = Idle }
    update { phase = Running }
  }
  behavior finish() {
    guard { phase = Running }
    update { phase = Done }
  }
  behavior reset() {
    guard { phase = Done }
    update { phase = Idle }
  }
}";

/// Idle is split into Idle and Queued, and `tries` counts runs. `phase` is
/// a derive with the abstract variable's name: that is the mapping.
const QUEUE: &str = "
enum Phase = Idle | Running | Done
enum Stage = Fresh | Queued | Busy | Over
model Queue {
  var stage: one Stage
  var tries: one Nat
  init { stage = INIT, tries = 0 }
  derive phase = if { stage in Fresh + Queued } then Idle
    else if { stage = Busy } then Running
    else Done
  behavior enqueue() {
    guard { stage = Fresh }
    update { stage = Queued }
  }
  behavior run() {
    guard { stage = Queued, tries < 2 }
    update {
      stage = Busy
      tries = tries + 1
    }
  }
  behavior finish() {
    guard { stage = Busy }
    update { stage = Over }
  }
  behavior again() {
    guard { stage = Over }
    update { stage = Fresh }
  }
  EXTRA
  scope Int = 0..2
}";

fn queue(init: &str, extra: &str) -> idealis_model::Model {
    idealis_model::parse(&QUEUE.replace("INIT", init).replace("EXTRA", extra)).unwrap()
}

fn job() -> idealis_model::Model {
    idealis_model::parse(JOB).unwrap()
}

#[test]
fn a_split_phase_refines_the_abstract_one() {
    let report = refines(&queue("Fresh", ""), &job(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    // enqueue changes no abstract variable; the rest are abstract steps.
    assert_eq!(
        serde_json::to_value(&report.actions).unwrap(),
        json!({
            "again": ["reset"],
            "enqueue": ["(stutter)"],
            "finish": ["finish"],
            "run": ["start"],
        })
    );
    assert!(report.stutters > 0, "{report:?}");
    assert_eq!(report.configurations, 1);
}

#[test]
fn a_model_refines_itself() {
    let report = refines(&job(), &job(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    assert_eq!(report.stutters, 0);
    assert_eq!(report.states, 3);
}

#[test]
fn a_step_the_abstract_model_lacks_is_a_violation_with_its_path() {
    let skip = "behavior skip() {
    guard { stage = Queued }
    update { stage = Over }
  }";
    let report = refines(&queue("Fresh", skip), &job(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
    let failure = report.failure.unwrap();
    assert_eq!(failure.path.len(), 2, "{failure:?}");
    assert_eq!(failure.path[1]["kind"], "skip", "{failure:?}");
    assert_eq!(failure.before, Some(json!({ "phase": "Idle" })));
    assert_eq!(failure.after, json!({ "phase": "Done" }));
}

#[test]
fn an_initial_state_the_abstract_model_lacks_is_a_violation() {
    let report = refines(&queue("Busy", ""), &job(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
    let failure = report.failure.unwrap();
    assert!(failure.path.is_empty());
    assert_eq!(failure.before, None);
    assert_eq!(failure.after, json!({ "phase": "Running" }));
}

#[test]
fn an_abstract_variable_the_detailed_model_does_not_define_is_an_error() {
    let report = refines(&job(), &queue("Fresh", ""), usize::MAX);
    assert_eq!(report.status, RefineStatus::Error, "{report:?}");
    assert!(
        report.detail.as_deref().unwrap().contains("stage"),
        "{report:?}"
    );
}

#[test]
fn running_out_of_states_is_unknown_not_refined() {
    let report = refines(&queue("Fresh", ""), &job(), 2);
    assert_eq!(report.status, RefineStatus::Unknown, "{report:?}");
}

#[test]
fn the_cli_exits_one_on_a_violation() {
    let dir = std::env::temp_dir().join(format!("idealis-refines-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let abstract_path = dir.join("job.ideal");
    std::fs::write(&abstract_path, JOB).unwrap();
    let run = |init: &str| {
        let path = dir.join(format!("queue-{init}.ideal"));
        std::fs::write(&path, QUEUE.replace("INIT", init).replace("EXTRA", "")).unwrap();
        std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg("refines")
            .arg(&path)
            .arg(&abstract_path)
            .output()
            .unwrap()
    };
    let refined = run("Fresh");
    assert_eq!(refined.status.code(), Some(0), "{refined:?}");
    let report: serde_json::Value = serde_json::from_slice(&refined.stdout).unwrap();
    assert_eq!(report["status"], "refined");
    let violated = run("Busy");
    assert_eq!(violated.status.code(), Some(1), "{violated:?}");
}

/// The composition of two counters, seen through its two outputs. Each
/// output gets a count from LOW up for a request it has not answered.
const OUTPUTS: &str = "
enum Request = R1 | R2
model Outputs {
  var o: Request -> lone Nat
  var p: Request -> lone Nat
  init { no o, no p }
  behavior answerO(q: Request, v: Nat) {
    guard { no q.o, LOW <= v }
    update { o = o ++ q -> v }
  }
  behavior answerP(q: Request, v: Nat) {
    guard { no q.p, 0 <= v }
    update { p = p ++ q -> v }
  }
  scope Int = 0..3
}";

fn system() -> idealis_model::Model {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/composition/counters/system.ideal");
    let (model, _) =
        idealis_check::project::load_configurable_model_source(path.to_str().unwrap()).unwrap();
    model.into_model()
}

#[test]
fn a_composition_refines_a_flat_model_of_its_outputs() {
    let outputs = idealis_model::parse(&OUTPUTS.replace("LOW", "0")).unwrap();
    let report = refines(&system(), &outputs, usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    let matched: Vec<_> = report.actions.values().flatten().collect();
    assert!(matched.contains(&&"answerO".to_owned()), "{report:?}");
    assert!(matched.contains(&&"answerP".to_owned()), "{report:?}");
}

#[test]
fn a_binary_value_the_abstract_model_forbids_is_a_violation() {
    // A counter answers its first request 0, before it counts it.
    let outputs = idealis_model::parse(&OUTPUTS.replace("LOW", "1")).unwrap();
    let report = refines(&system(), &outputs, usize::MAX);
    assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
    let failure = report.failure.unwrap();
    assert_eq!(failure.path.len(), 1, "{failure:?}");
    assert_eq!(
        failure.after["o"],
        json!({ "R1": 0, "R2": null }),
        "{failure:?}"
    );
}

/// A count up to `cap`, with every value of `cap` a configuration.
const CAPPED: &str = "
model Capped {
  rel cap: one Nat
  var n: one Nat
  init { n = 0 }
  behavior up() {
    guard { n < cap }
    update { n = n + 1 }
  }
  scope Int = 0..SCOPE
}";

/// The same count in steps of two halves; `cap` is pinned by its config.
const HALVES: &str = "
model Halves {
  rel cap: one Nat
  var n: one Nat
  var half: one Bool
  init { n = 0, half = false }
  behavior step() {
    guard { n < cap }
    update {
      half = not half
      n = if { half } then n + 1 else n
    }
  }
  config two { cap = CAP, scope Int = 0..3 }
}";

fn halves(cap: &str) -> idealis_model::Model {
    // Tests run in parallel: each load writes its own file.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "idealis-refines-halves-{}-{}.ideal",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::write(&path, HALVES.replace("CAP", cap)).unwrap();
    let (model, _) =
        idealis_check::project::load_configurable_model_source(path.to_str().unwrap()).unwrap();
    model.into_model().configured("two").unwrap()
}

#[test]
fn the_abstract_configuration_is_the_one_with_the_same_values() {
    let capped = idealis_model::parse(&CAPPED.replace("SCOPE", "3")).unwrap();
    let report = refines(&halves("2"), &capped, usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    assert_eq!(report.configurations, 1);
}

#[test]
fn a_configuration_the_abstract_model_lacks_is_an_error() {
    let capped = idealis_model::parse(&CAPPED.replace("SCOPE", "1")).unwrap();
    let report = refines(&halves("2"), &capped, usize::MAX);
    assert_eq!(report.status, RefineStatus::Error, "{report:?}");
    assert!(
        report.detail.as_deref().unwrap().contains("configuration"),
        "{report:?}"
    );
}

/// A shop that answers its callers (#401): whether an offer was bought, and
/// whether an item is owned.
const SHOP: &str = "
enum Item = Bow | Sword
model Shop {
  var gold: one Nat
  var owned: set Item
  init { gold = 3, no owned }
  derive price(item: Item) = match item { Bow => 1  Sword => 2 }
  behavior buy(item: Item) -> bought: Bool {
    update { if { gold >= price(item), item not in owned } then { gold = gold - price(item)  owned = owned + item } }
    return gold >= price(item) and item not in owned
  }
  behavior owns(item: Item) -> yes: Bool { return item in owned }
  behavior missing() -> left: set Item { return Item - owned }
  behavior forget() { guard { some owned } update { owned = none } }
  scope Int = 0..3
}";

/// The shop with a log, and `BUY`, `OWNS`, `MISSING` and `EXTRA` in place.
fn detailed(changes: &[(&str, &str)]) -> idealis_model::Model {
    let mut source = SHOP
        .replace("enum Item = Bow | Sword", "enum Item = Sword | Bow")
        .replace(
            "  init { gold",
            "  var calls: one Nat\n  init { calls = 0, gold",
        )
        .replace(
            "  scope",
            "  behavior tick() { guard { calls < 1 } update { calls = calls + 1 } }\n  scope",
        );
    for (from, to) in changes {
        assert!(source.contains(from), "{from}");
        source = source.replace(from, to);
    }
    idealis_model::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn shop() -> idealis_model::Model {
    idealis_model::parse(SHOP).unwrap()
}

#[test]
fn the_same_answers_refine() {
    let report = refines(&detailed(&[]), &shop(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    // A refused offer and a question change nothing, but they answer.
    assert_eq!(
        serde_json::to_value(&report.actions).unwrap(),
        json!({
            "buy": ["buy"],
            "forget": ["forget"],
            "missing": ["missing"],
            "owns": ["owns"],
            "tick": ["(stutter)"],
        })
    );
    assert!(report.stutters < report.transitions, "{report:?}");
}

/// The states are the same in all of these: only an answer differs.
#[test]
fn a_different_answer_is_a_violation() {
    for (from, to, name, expected, actual) in [
        // Each answer is the right one for the other item.
        (
            "{ return item in owned }",
            "{ return Item - item in owned }",
            "yes",
            json!(true),
            json!(false),
        ),
        (
            "{ return item in owned }",
            "{ return item not in owned }",
            "yes",
            json!(false),
            json!(true),
        ),
        (
            "return gold >= price(item) and item not in owned",
            "return gold >= price(item)",
            "bought",
            json!(false),
            json!(true),
        ),
        (
            "{ return Item - owned }",
            "{ return owned }",
            "left",
            json!(["Bow", "Sword"]),
            json!([]),
        ),
    ] {
        let report = refines(&detailed(&[(from, to)]), &shop(), usize::MAX);
        assert_eq!(report.status, RefineStatus::Violated, "{to}: {report:?}");
        assert!(report.uncompared.is_empty(), "{report:?}");
        let failure = report.failure.unwrap();
        assert_eq!(failure.reason, format!("a different result {name}"));
        assert_eq!(failure.expected, Some(expected), "{to}");
        assert_eq!(failure.actual, Some(actual), "{to}");
        assert_eq!(failure.before, Some(failure.after), "{to}");
    }
}

/// `sell` may answer no where `buy` has to answer yes: an answer belongs to
/// the behavior that was called.
#[test]
fn an_answer_of_another_behavior_does_not_count() {
    let source = "model Shop {
  var gold: one Nat
  init { gold = 1 }
  behavior look() -> ok: Bool { return (gold = 1) }
  behavior sell() -> ok: Bool { return (gold = 0) }
  scope Int = 0..1
}";
    let shop = |source: &str| idealis_model::parse(source).unwrap();
    let report = refines(&shop(source), &shop(source), usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    let wrong = source.replace("(gold = 1)", "(gold = 0)");
    let report = refines(&shop(&wrong), &shop(source), usize::MAX);
    assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
    assert_eq!(report.failure.unwrap().path[0]["kind"], "look");
}

/// The abstract shop refuses to sell what is owned; the detailed one sells
/// it again, with a result of its own.
#[test]
fn a_call_the_abstract_behavior_refuses_is_a_violation() {
    let guarded = SHOP.replace(
        "-> bought: Bool {\n",
        "-> bought: Bool {\n    guard { item not in owned }\n",
    );
    let guarded = idealis_model::parse(&guarded).unwrap();
    let report = refines(&shop(), &guarded, usize::MAX);
    assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
    let failure = report.failure.unwrap();
    assert_eq!(
        failure.reason,
        "a step that buy of the abstract model does not take"
    );
    assert_eq!(failure.expected, None);
    // The other way round, the detailed shop only refuses more.
    let report = refines(&guarded, &shop(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
}

#[test]
fn a_behavior_that_does_not_answer_is_an_error() {
    let silent = "behavior owns(item: Item) { guard { item in owned } }";
    let answer = "behavior owns(item: Item) -> yes: Bool { return item in owned }";
    let report = refines(&detailed(&[(answer, silent)]), &shop(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Error, "{report:?}");
    assert_eq!(
        report.detail.as_deref(),
        Some("owns returns yes in the abstract model and nothing in the detailed one")
    );
    // The abstract shop does not say what owns answers.
    let quiet = idealis_model::parse(&SHOP.replace(answer, silent)).unwrap();
    let report = refines(&detailed(&[]), &quiet, usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    // A detailed model without the behavior asks nothing, and the report
    // says that nothing was compared: the name may be misspelt.
    assert!(report.uncompared.is_empty(), "{report:?}");
    let misspelt = answer.replace("owns", "own");
    for changed in ["", &misspelt] {
        let report = refines(&detailed(&[(answer, changed)]), &shop(), usize::MAX);
        assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
        assert_eq!(
            serde_json::to_value(&report).unwrap()["uncompared"],
            json!(["owns"])
        );
    }
}

/// The same with alternatives (#405), whose steps have names of their own.
#[test]
fn a_behavior_with_alternatives_that_does_not_answer_is_an_error() {
    let parse = |source: &str| idealis_model::parse(source).unwrap_or_else(|e| panic!("{e}"));
    let model = |behaviors: &str| {
        parse(&format!(
            "model Purse {{
  var gold: one Nat
  init {{ gold = 1 }}
  {behaviors}
  scope Int = 0..1
}}"
        ))
    };
    let parts = "behavior has() { guard { gold > 0 } }
  behavior lacks() { guard { gold = 0 } }
  behavior pay() { guard { gold > 0 } update { gold = gold - 1 } }";
    // A question changes nothing, so its alternatives were stutters.
    let asked = model("behavior rich() -> yes: Bool { return gold > 0 }");
    let alternatives = "when { gold > 0 } includes has() or when { gold = 0 } includes lacks()";
    let silent = model(&format!("{parts} behavior rich() {{ {alternatives} }}"));
    // An offer changes gold, so its alternatives were steps of another name.
    let bought = model(
        "behavior buy() -> bought: Bool {
    update { if { gold > 0 } then { gold = gold - 1 } }
    return gold > 0
  }",
    );
    let paid = "when { gold > 0 } includes pay() or when { gold = 0 } includes lacks()";
    let quiet = model(&format!("{parts} behavior buy() {{ {paid} }}"));
    for (detailed, abstract_, detail) in [
        (&silent, &asked, "rich returns yes"),
        (&quiet, &bought, "buy returns bought"),
    ] {
        let report = refines(detailed, abstract_, usize::MAX);
        assert_eq!(report.status, RefineStatus::Error, "{report:?}");
        assert_eq!(
            report.detail,
            Some(format!(
                "{detail} in the abstract model and nothing in the detailed one"
            ))
        );
    }
    // A behavior that only looks like an alternative of rich is another one.
    let other = model("behavior rich_has() { guard { gold > 0 } }");
    let report = refines(&other, &asked, usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    assert_eq!(report.uncompared.len(), 1, "{report:?}");
}

/// A step under another name is matched by the states alone, so it cannot
/// be one that answers; a behavior of the abstract name wraps it.
#[test]
fn a_behavior_of_another_name_does_not_take_an_answering_step() {
    let renamed = [("behavior buy(", "behavior purchase(")];
    let report = refines(&detailed(&renamed), &shop(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
    let failure = report.failure.unwrap();
    assert_eq!(
        failure.reason,
        "a step that only buy of the abstract model takes, and buy returns bought: \
         return it from a behavior named buy"
    );
    let wrapped = [
        renamed[0],
        (
            "  behavior tick",
            "  behavior buy(item: Item) includes purchase(item) -> bought: Bool {
    return gold' < gold
  }
  behavior tick",
        ),
    ];
    let report = refines(&detailed(&wrapped), &shop(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
}

/// The alternatives of a behavior answer as the behavior, in either model.
#[test]
fn alternatives_answer_as_their_behavior() {
    let split = "enum Item = Bow | Sword
model Split {
  var gold: one Nat
  var owned: set Item
  init { gold = 3, no owned }
  derive price(item: Item) = match item { Bow => 1  Sword => 2 }
  behavior pay(item: Item) {
    guard { gold >= price(item), item not in owned }
    update { gold = gold - price(item), owned = owned + item }
  }
  behavior refuse(item: Item) { guard { gold < price(item) or item in owned } }
  behavior buy(item: Item) -> bought: Bool {
    when { gold > 0 } includes pay(item)
    or when { gold >= 0 } includes refuse(item)
    return ANSWER
  }
  scope Int = 0..3
}";
    let split = |answer: &str| idealis_model::parse(&split.replace("ANSWER", answer)).unwrap();
    let report = refines(&split("gold' != gold"), &shop(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    assert_eq!(
        serde_json::to_value(&report.actions).unwrap(),
        json!({ "buy_pay": ["buy"], "buy_refuse": ["buy"] })
    );
    let buying = detailed(&[
        (
            "behavior owns(item: Item) -> yes: Bool { return item in owned }",
            "",
        ),
        (
            "behavior missing() -> left: set Item { return Item - owned }",
            "",
        ),
        (
            "behavior forget() { guard { some owned } update { owned = none } }",
            "",
        ),
    ]);
    let report = refines(&buying, &split("gold' != gold"), usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    let report = refines(&split("gold > 0"), &shop(), usize::MAX);
    assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
}

/// An argument the detailed behavior does not take may be any in the
/// abstract one, so one of several answers is enough.
#[test]
fn one_of_several_answers_is_enough() {
    let die = "model Die {
  var last: one Int
  init { last = 1 }
  behavior roll(n: 1..3) -> shown: lone Int { update { last = n } return n }
  scope Int = 0..4
}";
    let turning = |shown: &str| {
        format!(
            "model Turning {{
  var last: one Int
  init {{ last = 1 }}
  behavior roll() -> face: Int {{
    update {{ last = if {{ last = 3 }} then 1 else last + 1 }}
    return {shown}
  }}
  scope Int = 0..4
}}"
        )
    };
    let parse = |source: &str| idealis_model::parse(source).unwrap_or_else(|e| panic!("{e}"));
    let report = refines(&parse(&turning("last'")), &parse(die), usize::MAX);
    assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    // The face before the turn is one the die may show, but not then.
    let report = refines(&parse(&turning("last")), &parse(die), usize::MAX);
    assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
    let failure = report.failure.unwrap();
    assert_eq!(
        (failure.expected, failure.actual),
        (Some(json!(2)), Some(json!(1)))
    );
}

/// A behavior of an instance answers under its composed name.
#[test]
fn a_composition_answers_as_the_behavior_that_wraps_the_instance() {
    let dir = std::env::temp_dir().join(format!("idealis-refines-parts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (item, model) = SHOP.trim().split_once('\n').unwrap();
    std::fs::write(dir.join("types.ideal"), format!("export {item}")).unwrap();
    let import = "import { Item } from \"./types.ideal\"\nexport model Shop {";
    let part = model
        .replace("model Shop {", import)
        .replace("  scope Int = 0..3\n", "");
    std::fs::write(dir.join("shop.ideal"), part).unwrap();
    let load = |name: &str, bought: &str, yes: &str| {
        let source = format!(
            "model Mall {{
  import {{ Item }} from \"./types.ideal\"
  import {{ Shop }} from \"./shop.ideal\"
  instance east = Shop steps none
  derive gold = east.gold
  derive owned = east.owned
  behavior buy(item: Item) includes east.buy(item) -> bought: Bool {{ return {bought} }}
  behavior owns(item: Item) -> yes: Bool {{ return {yes} }}
  scope Int = 0..3
}}"
        );
        let path = dir.join(name);
        std::fs::write(&path, source).unwrap();
        let (model, _) =
            idealis_check::project::load_configurable_model_source(path.to_str().unwrap())
                .unwrap_or_else(|error| panic!("{error}"));
        model.into_model()
    };
    // #404: the wrapper returns what the instance returns.
    let bought = "east.buy.bought";
    for bought in ["east.gold' < east.gold", bought] {
        let mall = load("mall.ideal", bought, "item in east.owned");
        let report = refines(&mall, &shop(), usize::MAX);
        assert_eq!(report.status, RefineStatus::Refined, "{report:?}");
    }
    for (bought, yes, reason) in [
        (bought, "item in Item", "a different result yes"),
        (
            "not east.buy.bought",
            "item in east.owned",
            "a different result bought",
        ),
    ] {
        let report = refines(&load("wrong.ideal", bought, yes), &shop(), usize::MAX);
        assert_eq!(report.status, RefineStatus::Violated, "{report:?}");
        assert_eq!(report.failure.unwrap().reason, reason);
    }
}
