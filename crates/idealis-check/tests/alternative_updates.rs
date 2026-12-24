//! `when { … } includes pay(item) { update { … } }` (#413): only the steps
//! of one alternative do its update, next to the one that all share.
use idealis_check::conform::{Budget, Driver, RefineStatus, Reply, Status, conform, refines};
use idealis_check::{ir, mutate};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::process::Command;

const SHOP: &str = include_str!("../../../fixtures/results/refusals.ideal");

fn parse(source: &str) -> idealis_model::Model {
    idealis_model::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

/// The same shop with one behavior for each step, without alternatives.
fn split() -> String {
    let start = SHOP.find("  behavior buy").unwrap();
    let steps = "  behavior buyPay(item: Item) includes pay(item) -> bought: Bool {
    guard { visits < 3, item not in owned, refused < 2 }
    update { if { not pay.ok } then { refused = refused + 1 } visits = visits + 1 }
    return pay.ok
  }
  behavior buyLook(item: Item) includes look(item) -> bought: Bool {
    guard { visits < 3, gold > 0 }
    update { visits = visits + 1 }
    return true
  }
  transition CountedPay on buyPay { bought or after(refused) = refused + 1 }
  transition CountedLook on buyLook { bought or after(refused) = refused + 1 }
  transition KeptPay on buyPay { bought implies after(refused) = refused }
  transition KeptLook on buyLook { bought implies after(refused) = refused }
  transition VisitedPay on buyPay { after(visits) = visits + 1 }
  transition VisitedLook on buyLook { after(visits) = visits + 1 }
  transition NeverPay expect violated on buyPay { after(refused) = refused }
  transition NeverLook on buyLook { after(refused) = refused }
  reachable Twice { refused = 2 }
  scope Int = 0..3
}\n";
    format!("{}{steps}", &SHOP[..start])
}

/// The output of a command on a model written to its own file.
fn run(file: &str, text: &str, args: &[&str]) -> Value {
    let dir = std::env::temp_dir().join(format!("idealis-refusals-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    std::fs::write(&path, text).unwrap();
    let place = path.to_str().unwrap();
    let args = args
        .iter()
        .map(|one| if *one == "MODEL" { place } else { one });
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .output()
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("{file}: {}", String::from_utf8_lossy(&output.stderr)))
}

/// The verdict and depth of each question under each checker. SAT finds any
/// path within its bound, not the shortest.
type Answers = BTreeMap<(String, String), (String, Option<u64>)>;

fn answers(file: &str, text: &str) -> Answers {
    let report = run(file, text, &["MODEL", "--checker", "all"]);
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
fn every_checker_does_the_update_of_the_alternative_that_runs() {
    let found = answers("source.ideal", SHOP);
    let split = answers("split.ideal", &split());
    let mut asked = 0;
    for ((question, checker), answer) in &found {
        let of = |suffix: &str| split.get(&(format!("{question}{suffix}"), checker.clone()));
        let expected = match (of("Pay"), of("Look")) {
            (Some(pay), Some(look)) if pay.0 == "violated" => {
                assert_eq!(look.0, "holds", "{question} {checker}");
                pay
            }
            (Some(pay), Some(look)) => {
                assert_eq!(pay, look, "{question} {checker}");
                pay
            }
            _ => of("").unwrap(),
        };
        assert_eq!(answer, expected, "{question} {checker}");
        asked += 1;
    }
    // Five questions and the declarations, by four checkers.
    assert_eq!(asked, 24, "{found:?}");
    let verdict = |question: &str| &found[&(question.to_owned(), "explicit".to_owned())].0;
    assert_eq!(verdict("Counted"), "holds");
    assert_eq!(verdict("Never"), "violated");
    assert_eq!(verdict("Twice"), "reachable");

    // Also from the IR, which holds each step with both updates.
    let written = serde_json::to_string(&ir::to_ir(&parse(SHOP)).unwrap()).unwrap();
    assert_eq!(answers("read.json", &written), found);
}

/// `branches` reports the conditional of an alternative's update in the
/// steps of that alternative alone, and that of a guard's binding once.
#[test]
fn a_branch_belongs_to_the_steps_of_its_alternative() {
    let text = SHOP
        .replace(
            "guard { visits < 3 }",
            "guard { let more = if { visits > 0 } then 2 else 1, visits < 3 }",
        )
        .replace("refused = refused + 1 }", "refused = refused + more }")
        .replace("visits = visits + 1 }", "visits = more }")
        .replace("item) { return true }", "item) {\n      update { if { visits > 7 } then { refused = 0 } else expect unreachable \"three visits\" { refused = 1 } }\n      return true\n    }");
    let lines = |action: &str| -> Vec<u64> {
        let report = run("branches.ideal", &text, &["branches", "MODEL", action]);
        let branches = report["branches"].as_array().unwrap().iter();
        branches
            .map(|branch| {
                let source = branch["source"].as_str().unwrap();
                source.rsplit(':').nth(1).unwrap().parse().unwrap()
            })
            .collect()
    };
    let line = |part: &str| 1 + text[..text.find(part).unwrap()].matches('\n').count() as u64;
    let (pay, more) = (line("if { gold >= 2 }"), line("let more"));
    assert_eq!(lines("buy_pay"), [pay, more, line("if { not pay.ok }")]);
    assert_eq!(lines("buy_look"), [more, line("if { visits > 7 }")]);
}

#[test]
fn a_mutant_drops_the_update_of_one_alternative() {
    let report = mutate::mutate(
        &parse(SHOP),
        &idealis_check::Selection::Auto,
        idealis_check::Budget::default(),
    );
    let of = |id: &str| report.mutants.iter().find(|one| one.id == id);
    let mutant = of("update-drop:buy_pay.refused").unwrap();
    assert!(
        matches!(mutant.outcome, mutate::Outcome::Killed { .. }),
        "{mutant:?}"
    );
    assert!(of("update-drop:buy_look.visits").is_some());
    assert!(of("update-drop:buy_look.refused").is_none());
}

/// `refines` and `conform` take the state after both updates.
#[test]
fn an_abstract_model_changes_like_the_alternatives() {
    let whole = |counted: &str| {
        parse(&format!(
            "model Whole {{
  enum Item = Bow | Sword
  var gold: one Nat
  var owned: set Item
  var refused: one Nat
  var visits: one Nat
  init {{ gold = 3, no owned, refused = 0, visits = 0 }}
  behavior pay(item: Item) -> ok: Bool {{
    update {{ if {{ gold >= 2 }} then {{ gold = gold - 2, owned = owned + item }} }}
    return gold >= 2
  }}
  behavior look(item: Item) {{ guard {{ item in owned }} }}
  behavior buy(item: Item) -> bought: Bool {{
    guard {{ visits < 3 }}
    update {{
      visits = visits + 1
      if {{ item not in owned, gold >= 2 }} then {{ gold = gold - 2, owned = owned + item }}
      if {{ item not in owned, gold < 2 }} then {{ {counted} }}
    }}
    return bool {{ item in owned or gold >= 2 }}
  }}
  scope Int = 0..3
}}"
        ))
    };
    let status = |counted: &str| refines(&parse(SHOP), &whole(counted), usize::MAX).status;
    assert_eq!(status("refused = refused + 1"), RefineStatus::Refined);
    assert_eq!(status("refused = refused"), RefineStatus::Violated);
}

/// An implementation of refusals.ideal, which may forget to count.
struct Shop {
    forgets: bool,
    gold: u64,
    owned: Vec<String>,
    refused: u64,
    visits: u64,
}

impl Shop {
    fn state(&self) -> Value {
        json!({"gold": self.gold, "owned": self.owned, "refused": self.refused, "visits": self.visits})
    }
}

impl Driver for Shop {
    fn reset(&mut self, _: &Value) -> Result<Value, String> {
        (self.gold, self.refused, self.visits) = (3, 0, 0);
        self.owned.clear();
        Ok(self.state())
    }
    fn apply(&mut self, _: &Value) -> Result<(bool, Value), String> {
        // `look`, which has no result.
        Ok((!self.owned.is_empty(), self.state()))
    }
    fn answer(&mut self, command: &Value) -> Result<Reply, String> {
        let item = command["item"].as_str().unwrap().to_owned();
        let has = self.owned.contains(&item);
        let paid = self.gold >= 2;
        let kind = command["kind"].as_str().unwrap();
        let (accepted, result) = match kind {
            "pay" => (true, Some(paid)),
            "look" => (has, None),
            "buy_pay" => (self.visits < 3 && !has && self.refused < 2, Some(paid)),
            "buy_look" => (self.visits < 3 && has && self.gold > 0, Some(true)),
            other => return Err(format!("unknown command {other}")),
        };
        if accepted {
            if kind.ends_with("pay") && paid {
                self.gold -= 2;
                self.owned.push(item);
                self.owned.sort();
                self.owned.dedup();
            }
            if kind == "buy_pay" && !paid && !self.forgets {
                self.refused += 1;
            }
            self.visits += u64::from(kind.starts_with("buy"));
        }
        Ok(Reply {
            accepted,
            state: self.state(),
            result: result.map(|value| json!(value)),
        })
    }
}

#[test]
fn an_implementation_changes_like_the_alternative_that_runs() {
    let run = |forgets: bool| {
        let mut driver = Shop {
            forgets,
            gold: 0,
            owned: Vec::new(),
            refused: 0,
            visits: 0,
        };
        let report = conform(&parse(SHOP), &mut driver, Budget::default());
        let shown = format!("{report:?}");
        (report.status, shown)
    };
    let (right, report) = run(false);
    assert_eq!(right, Status::Matched, "{report}");
    let (wrong, report) = run(true);
    assert_eq!(wrong, Status::Mismatch, "{report}");
    assert!(report.contains("buy_pay"), "{report}");
}

/// An alternative of the root reads the instance that it includes, writes
/// only the root's variables, and a component's own alternative writes its.
#[test]
fn an_alternative_writes_the_variables_of_its_own_model() {
    let dir = std::env::temp_dir().join(format!("idealis-tills-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("till.ideal"),
        "export model Till {
  var n: one Nat
  var full: one Nat
  init { n = 0, full = 0 }
  behavior add(by: Nat) -> fits: Bool { update { if { n + by < 3 } then { n = n + by } } return n + by < 3 }
  behavior turn(by: Nat) {
    when { full < 2 } includes add(by) { update { if { not add.fits } then { full = full + 1 } } }
  }
}\n",
    )
    .unwrap();
    let load = |assignment: &str| {
        let root = dir.join("root.ideal");
        let text = format!(
            "import {{ Till }} from \"./till.ideal\"
model Root {{
  instance a = Till
  instance b = Till
  var total: one Nat
  init {{ total = 0 }}
  behavior step(k: Nat) {{
    when {{ k > 0 }} includes a.turn(k) {{ update {{ {assignment} }} }}
    or when {{ k = 0, total < 3 }} includes b.add(1) {{ update {{ if {{ b.add.fits }} then {{ total = total + 1 }} }} }}
  }}
  scope Int = 0..3
}}\n"
        );
        std::fs::write(&root, text).unwrap();
        idealis_check::project::load_model_source(root.to_str().unwrap()).map(|(model, _)| model)
    };
    let model = load("total = a.n'").unwrap_or_else(|error| panic!("{error}"));
    let assigned = |name: &str| -> Vec<&str> {
        let action = model.actions.iter().find(|action| action.name == name);
        let action = action.unwrap_or_else(|| panic!("{name}: {:?}", model.actions));
        (action.assignments.iter())
            .map(|(var, _)| var.as_str())
            .collect()
    };
    let steps: Vec<&str> = (model.actions.iter())
        .filter(|action| action.behavior == "step")
        .map(|action| action.name.as_str())
        .collect();
    assert_eq!(steps.len(), 2, "{steps:?}");
    assert_eq!(assigned(steps[0]).len(), 3, "{steps:?}");
    assert_eq!(assigned(steps[1]).len(), 2, "{steps:?}");
    let message = load("b.full = 0").expect_err("the root writes b");
    assert!(message.contains("cannot write"), "{message}");
}
