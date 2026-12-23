//! `when { … } includes pay(item) { return pay.ok }` (#409): the steps of
//! one behavior return different values, and every reader of a result takes
//! that of the step.
use idealis_check::conform::{Budget, Driver, RefineStatus, Reply, Status, conform, refines};
use idealis_check::{ir, mutate};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::process::Command;

const COUNTER: &str = include_str!("../../../fixtures/results/counter.ideal");
const EXPANDED: &str = include_str!("../../../fixtures/results/counter-expanded.ideal");

fn parse(source: &str) -> idealis_model::Model {
    idealis_model::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

/// The verdict and depth of each question under each checker. SAT finds any
/// path within its bound, not the shortest.
type Answers = BTreeMap<(String, String), (String, Option<u64>)>;

fn answers(file: &str, text: &str) -> Answers {
    let dir = std::env::temp_dir().join(format!("idealis-counter-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    std::fs::write(&path, text).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg(&path)
        .args(["--checker", "all"])
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("{file}: {}", String::from_utf8_lossy(&output.stderr)));
    std::fs::remove_file(&path).unwrap();
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    (report.as_array().unwrap().iter())
        .flat_map(|entry| {
            let question = text(&entry["question"]);
            let answers = entry["answers"].as_array().unwrap().iter();
            answers.map(move |answer| {
                let key = (question.clone(), text(&answer["checker"]));
                let depth = answer["depth"].as_u64().filter(|_| key.1 != "sat");
                (key, (text(&answer["verdict"]), depth))
            })
        })
        .collect()
}

#[test]
fn every_checker_judges_a_step_by_the_value_it_returns() {
    let found = answers("source.ideal", COUNTER);
    let split = answers("expanded.ideal", EXPANDED);
    let mut asked = 0;
    for ((question, checker), answer) in &found {
        let of = |suffix: &str| split.get(&(format!("{question}{suffix}"), checker.clone()));
        let expected = match (of("Pay"), of("Refuse")) {
            // The property holds where it holds in the steps of both, and
            // is violated as early as in either.
            (Some(pay), Some(refuse)) => {
                let violated = |one: &&(String, Option<u64>)| one.0 == "violated";
                let first = [pay, refuse].into_iter().filter(violated);
                first.min_by_key(|one| one.1).unwrap_or(pay)
            }
            _ => of("").unwrap(),
        };
        assert_eq!(answer, expected, "{question} {checker}");
        asked += 1;
    }
    // Eight questions, each of the reference, explicit, SAT and rprob.
    assert_eq!(asked, 32, "{found:#?}");
    for checker in ["reference", "explicit", "sat", "rprob"] {
        let verdict = |question: &str| {
            let (verdict, depth) = &found[&(question.to_owned(), checker.to_owned())];
            (verdict.as_str(), *depth)
        };
        assert_eq!(verdict("Bought"), ("holds", None));
        let at = |depth: u64| (checker != "sat").then_some(depth);
        assert_eq!(verdict("Paid"), ("violated", at(2)));
        assert_eq!(verdict("Always"), ("violated", at(1)));
        assert_eq!(verdict("Never"), ("violated", at(1)));
    }
    // A config, and the IR of either, answer as the source does.
    let config = COUNTER.replace("  scope", "  config small { }\n  scope");
    assert_eq!(answers("config.ideal", &config), found);
    for model in [parse(COUNTER), parse(&config).configured("small").unwrap()] {
        let json = serde_json::to_string(&ir::to_ir(&model).unwrap()).unwrap();
        assert_eq!(answers("model.json", &json), found);
    }
}

/// Two steps that change the same state and return different values.
#[test]
fn the_step_and_not_the_change_of_state_decides() {
    let source = |formula: &str| {
        format!(
            "model Votes {{
  var open: one Bool
  init {{ open = true }}
  behavior close() {{ guard {{ open }} update {{ open = false }} }}
  behavior vote(late: Bool) -> yes: Bool {{
    when {{ not late }} includes close() {{ return true }}
    or when {{ late }} includes close() {{ return false }}
  }}
  transition T on vote {{ {formula} }}
}}"
        )
    };
    for (formula, verdict) in [
        ("yes iff not late", "holds"),
        ("yes", "violated"),
        ("not yes", "violated"),
        ("not after(open)", "holds"),
    ] {
        let found = answers("votes.ideal", &source(formula));
        let asked: Vec<_> = (found.iter())
            .filter(|((question, _), _)| question == "T")
            .collect();
        assert!(asked.len() >= 4, "{found:#?}");
        for ((_, checker), (answer, _)) in asked {
            assert_eq!(answer, verdict, "{checker}: {formula}");
        }
    }
}

#[test]
fn the_ir_has_a_formula_for_each_step() {
    let written = serde_json::to_value(ir::to_ir(&parse(COUNTER)).unwrap()).unwrap();
    let read = |ir: &Value| ir::parse(&ir.to_string()).map(|(model, _)| model);
    let again = serde_json::to_value(ir::to_ir(&read(&written).unwrap()).unwrap()).unwrap();
    assert_eq!(again, written);
    let transition = |name: &str| {
        let all = written["transitions"].as_array().unwrap();
        all.iter().position(|one| one["name"] == name).unwrap()
    };
    let (bought, spent) = (transition("Bought"), transition("Spent"));
    let one = &written["transitions"][bought];
    assert_eq!(one["actions"], json!(["buy_pay", "buy_refuse"]));
    assert_eq!(one["formulas"].as_array().unwrap().len(), 2);
    assert!(one.get("formula").is_none() && one.get("named").is_some());
    let one = &written["transitions"][spent];
    assert!(one.get("formulas").is_none() && one.get("named").is_none());

    let refused = |change: &dyn Fn(&mut Value), message: &str| {
        let mut ir = written.clone();
        change(&mut ir);
        let error = read(&ir).unwrap_err();
        assert!(error.contains(message), "{error}");
    };
    let one_or_each = "transition Bought: give one formula, or formulas for its actions";
    refused(
        &|ir| {
            let one = &mut ir["transitions"][bought];
            one["formula"] = one["formulas"][0].clone();
        },
        one_or_each,
    );
    refused(
        &|ir| {
            let one = ir["transitions"][bought].as_object_mut().unwrap();
            one.remove("formulas");
        },
        one_or_each,
    );
    refused(
        &|ir| ir["transitions"][bought]["formulas"] = json!([one["formula"]]),
        one_or_each,
    );
    // A formula for each action, of which there are two.
    refused(
        &|ir| {
            let one = &mut ir["transitions"][bought];
            let more = one["formulas"][0].clone();
            one["formulas"].as_array_mut().unwrap().push(more);
            one.as_object_mut().unwrap().remove("named");
        },
        "Bought: 3 formulas for 2 actions",
    );
    let disagrees = "transition Bought: formula is not named with the result's value";
    refused(
        &|ir| {
            let each = ir["transitions"][bought]["formulas"].as_array_mut();
            each.unwrap().swap(0, 1);
        },
        disagrees,
    );
    refused(
        &|ir| {
            let actions = ir["actions"].as_array_mut().unwrap();
            let at = |name: &str| actions.iter().position(|one| one["name"] == name).unwrap();
            let (pay, refuse) = (at("buy_pay"), at("buy_refuse"));
            actions[refuse]["result"]["value"] = actions[pay]["result"]["value"].clone();
        },
        disagrees,
    );
}

#[test]
fn a_mutant_changes_what_one_alternative_returns() {
    let ids = |source: &str| -> Vec<String> {
        let all = mutate::mutants(&parse(source)).into_iter();
        all.map(|(id, _)| id)
            .filter(|id| id.contains("return"))
            .collect()
    };
    assert_eq!(
        ids(COUNTER),
        [
            "compare:buy_pay.return.0",
            "return-state:buy_pay.gold",
            "compare:buy_refuse.return.0",
            "return-state:buy_refuse.refused",
        ]
    );
    // What all alternatives return changes in all of them.
    let shared = COUNTER
        .replace(" { return pay.ok }", "")
        .replace("{ return refuse.count > 1 }", "return gold >= 2");
    assert_eq!(
        ids(&shared),
        ["compare:buy.return.0", "return-state:buy.gold"]
    );
    let report = mutate::mutate(
        &parse(COUNTER),
        &idealis_check::Selection::Auto,
        idealis_check::Budget::default(),
    );
    for id in ids(COUNTER) {
        let mutant = report.mutants.iter().find(|one| one.id == id).unwrap();
        assert!(
            matches!(mutant.outcome, mutate::Outcome::Killed { .. }),
            "{mutant:?}"
        );
    }
}

/// `refines` compares the answer of the behavior, whichever step gives it.
#[test]
fn an_abstract_model_answers_like_the_alternatives() {
    let detailed = |returned: &str| {
        parse(&format!(
            "model Detailed {{
  enum Item = Bow | Sword
  var gold: one Nat
  var owned: set Item
  init {{ gold = 3, no owned }}
  behavior pay(item: Item) -> ok: Bool {{
    guard {{ gold >= 2 }}
    update {{ gold = gold - 2, owned = owned + item }}
    return item not in owned
  }}
  behavior skip() {{ }}
  behavior buy(item: Item) -> bought: Bool {{
    when {{ item not in owned }} includes pay(item) {{ return pay.ok }}
    or when {{ item not in owned, gold < 2 }} includes skip() {{ return {returned} }}
  }}
  scope Int = 0..3
}}"
        ))
    };
    let whole = parse(
        "model Whole {
  enum Item = Bow | Sword
  var gold: one Nat
  var owned: set Item
  init { gold = 3, no owned }
  behavior buy(item: Item) -> bought: Bool {
    guard { item not in owned }
    update { if { gold >= 2 } then { gold = gold - 2, owned = owned + item } }
    return gold >= 2
  }
  scope Int = 0..3
}",
    );
    let status = |returned: &str| refines(&detailed(returned), &whole, usize::MAX).status;
    assert_eq!(status("false"), RefineStatus::Refined);
    assert_eq!(status("true"), RefineStatus::Violated);
}

/// An implementation of counter.ideal, which may say of a refused offer what
/// the other alternative would return.
struct Counter {
    faulty: bool,
    gold: u64,
    owned: Vec<String>,
    refused: u64,
}

impl Counter {
    fn state(&self) -> Value {
        json!({"gold": self.gold, "owned": self.owned, "refused": self.refused})
    }
}

impl Driver for Counter {
    fn reset(&mut self, _: &Value) -> Result<Value, String> {
        (self.gold, self.refused) = (3, 0);
        self.owned.clear();
        Ok(self.state())
    }
    fn apply(&mut self, _: &Value) -> Result<(bool, Value), String> {
        unreachable!("every behavior has a result")
    }
    fn answer(&mut self, command: &Value) -> Result<Reply, String> {
        let item = command["item"].as_str().unwrap().to_owned();
        let paid = self.gold >= 2;
        let (accepted, result) = match command["kind"].as_str().unwrap() {
            "buy_pay" => {
                let accepted = !self.owned.contains(&item);
                if accepted && paid {
                    self.gold -= 2;
                    self.owned.push(item);
                    self.owned.sort();
                }
                (accepted, paid)
            }
            "buy_refuse" => {
                let accepted = self.gold < 3 && self.refused < 2;
                self.refused += u64::from(accepted);
                (accepted, if self.faulty { paid } else { self.refused > 1 })
            }
            other => return Err(format!("unknown command {other}")),
        };
        Ok(Reply {
            accepted,
            state: self.state(),
            result: Some(json!(result)),
        })
    }
}

#[test]
fn an_implementation_answers_like_the_alternative_that_runs() {
    let status = |faulty: bool| {
        let mut driver = Counter {
            faulty,
            gold: 0,
            owned: Vec::new(),
            refused: 0,
        };
        let report = conform(&parse(COUNTER), &mut driver, Budget::default());
        let shown = format!("{report:?}");
        (report.status, shown)
    };
    let (right, report) = status(false);
    assert_eq!(right, Status::Matched, "{report}");
    let (wrong, report) = status(true);
    assert_eq!(wrong, Status::Mismatch, "{report}");
    assert!(report.contains("buy_refuse"), "{report}");
}

/// The alternatives of the root read the instance that each includes, and a
/// component's own alternatives return by the names it writes.
#[test]
fn an_alternative_returns_the_result_of_an_instance() {
    let dir = std::env::temp_dir().join(format!("idealis-counters-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("counter.ideal"),
        "export model Counter {
  var n: one Nat
  init { n = 0 }
  behavior inc(by: Nat) -> total: Int { guard { n + by < 3 } update { n = n + by } return n' }
  behavior reset() -> lost: Int { update { n = 0 } return n }
  behavior turn(by: Nat) -> moved: Int {
    when { n + by < 3 } includes inc(by) { return inc.total }
    or when { n + by >= 3 } includes reset() { return 0 - reset.lost }
  }
}\n",
    )
    .unwrap();
    let load = |body: &str| {
        let root = dir.join("root.ideal");
        let text = format!(
            "import {{ Counter }} from \"./counter.ideal\"
model Root {{
  instance a = Counter
  instance b = Counter
  var total: one Nat
  init {{ total = 0 }}
  {body}
  scope Int = 0..3
}}\n"
        );
        std::fs::write(&root, text).unwrap();
        idealis_check::project::load_model_source(root.to_str().unwrap()).map(|(model, _)| model)
    };
    let returned = |body: &str| -> Vec<_> {
        let model = load(body).unwrap_or_else(|error| panic!("{error}"));
        (model.actions.into_iter())
            .filter(|action| action.behavior == "step" || action.behavior.ends_with("turn"))
            .map(|action| (action.name, action.result.unwrap().value))
            .collect()
    };
    let step = |left: &str, right: &str| {
        returned(&format!(
            "behavior step(k: Nat) -> sum: Int {{
    when {{ k > 0 }} includes a.inc(k) {{ return {left} }}
    or when {{ k = 0 }} includes b.inc(1) {{ return {right} }}
  }}"
        ))
    };
    let read = step("a.inc.total + total", "b.inc.total");
    assert_eq!(read, step("a.n' + total", "b.n'"));
    let values = |suffix: &str| {
        read.iter()
            .filter(|(name, _)| name.contains(suffix))
            .count()
    };
    // `a.turn` and `b.turn` have two steps each, and `step` has two.
    assert_eq!((read.len(), values("turn"), values("step")), (6, 4, 2));

    let message = load(
        "behavior step(k: Nat) -> sum: Int {
    when { k > 0 } includes a.inc(k) { return b.inc.total }
    or when { k = 0 } includes b.inc(1) { return b.inc.total }
  }",
    )
    .expect_err("another alternative includes b.inc");
    assert!(
        message.contains("b.inc.total: another alternative includes b.inc, not this one"),
        "{message}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
