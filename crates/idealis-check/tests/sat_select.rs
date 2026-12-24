//! SAT answers a model that builds a set with `select`: it is written as an
//! Alloy comprehension, and SAT gives the reference checker's verdicts
//! within its steps. A model past ralloy's limits is unsupported, not an
//! error.
use std::process::Command;

/// The verdict and depth of each question, or why the checker gives none.
fn answers(name: &str, source: &str, checker: &str) -> Vec<(String, String, Option<u64>)> {
    let path = std::env::temp_dir().join(format!("sat-select-{name}-{}.ideal", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args([path.to_str().unwrap(), "--checker", "all"])
        .output()
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_else(|error| {
        panic!(
            "{name}: {error}: {stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        )
    });
    let list =
        |entry: &serde_json::Value, key: &str| entry[key].as_array().cloned().unwrap_or_default();
    let mut found = Vec::new();
    for entry in report.as_array().unwrap() {
        let question = entry["question"].as_str().unwrap().to_owned();
        for answer in list(entry, "answers") {
            if answer["checker"] == checker {
                let verdict = match answer["verdict"].as_str().unwrap() {
                    "error" => format!("error: {}", answer["detail"]),
                    verdict => verdict.to_owned(),
                };
                found.push((question.clone(), verdict, answer["depth"].as_u64()));
            }
        }
        for refusal in list(entry, "unsupported") {
            if refusal["checker"] == checker {
                let reason = refusal["reason"].as_str().unwrap();
                found.push((question.clone(), format!("unsupported: {reason}"), None));
            }
        }
    }
    found
}

/// SAT and the reference checker both give the expected verdicts, and a SAT
/// witness is no shorter than the reference checker's shortest one.
fn agrees(name: &str, source: &str, expected: &[(&str, &str)]) {
    let sat = answers(name, source, "sat");
    let reference = answers(name, source, "reference");
    let find = |answers: &[(String, String, Option<u64>)], question: &str| {
        answers
            .iter()
            .find(|(asked, ..)| asked == question)
            .cloned()
            .unwrap_or_else(|| panic!("no answer for {question}: {answers:?}"))
    };
    for (question, wanted) in expected {
        let (_, exact, shortest) = find(&reference, question);
        assert_eq!(exact, *wanted, "reference {question}: {reference:?}");
        let (_, bounded, depth) = find(&sat, question);
        assert_eq!(bounded, *wanted, "sat {question}: {sat:?}");
        assert_eq!(shortest.is_some(), depth.is_some(), "{question}");
        assert!(depth >= shortest, "{question}: {depth:?} < {shortest:?}");
    }
}

/// Selections in a guard, an update, an invariant, a count, and a nested
/// one whose predicate reads the outer variable. `open` is a domain read in
/// the current state.
const ROOMS: &str = "model Rooms {
  enum Room = Red | Green | Blue
  entity Person
  var at: Person -> lone Room
  var open: set Room
  var seen: set Person
  init { no at, open = {Red, Green}, no seen }
  derive crowd(r: Room) = select(p: Person | p.at = r)
  derive free = select(r: open | no crowd(r))
  derive alone = select(p: Person | one select(q: Person | q.at = p.at and some p.at))
  behavior enter(p: Person, r: Room) {
    guard { no p.at, r in free }
    update { at[p] = r }
  }
  behavior close(r: Room) {
    guard { some crowd(r) }
    update {
      open = open - r
      seen = seen + crowd(r)
      at = withoutKeys(at, crowd(r))
    }
  }
  invariant NoCrowd { all r: Room | #crowd(r) <= 1 }
  invariant EveryoneAlone { alone = keys(at) }
  invariant SomeFree { some free }
  reachable AllSeen { seen = Person }
  reachable BlueUsed { some crowd(Blue) }
  transition CloseEmpties on close {
    after(at) = withoutKeys(before(at), select(p: Person | before(p.at) = r))
  }
  transition CloseKeepsOpen on close {
    select(x: Room | x in before(open)) = select(x: Room | x in after(open))
  }
  scope Person = 2, steps = 4
}
";

#[test]
fn selections_of_atoms_are_answered() {
    agrees(
        "rooms",
        ROOMS,
        &[
            ("NoCrowd", "holds"),
            ("EveryoneAlone", "holds"),
            ("SomeFree", "violated"),
            ("AllSeen", "reachable"),
            ("BlueUsed", "unreachable"),
        ],
    );
    for (question, wanted) in [("CloseEmpties", "holds"), ("CloseKeepsOpen", "violated")] {
        for checker in ["sat", "explicit"] {
            let answers = answers("rooms-transition", ROOMS, checker);
            let (_, verdict, _) = answers
                .iter()
                .find(|(asked, ..)| asked == question)
                .unwrap_or_else(|| panic!("no answer for {question}: {answers:?}"));
            assert_eq!(verdict, wanted, "{checker} {question}: {answers:?}");
        }
    }
}

/// A variable over `Int` or `Nat` ranges over the scope, as a quantifier's
/// does, and one over a set of integers over that set.
#[test]
fn selections_of_integers_are_answered() {
    agrees(
        "integers",
        "model Stock {
  var stock: set Int
  var floor: one Nat
  init { stock = {0, 1, 2}, floor = 0 }
  derive low = select(n: stock | n < floor)
  behavior raise() { guard { floor < 2 } update { floor = floor + 1 } }
  behavior sweep() { guard { some low } update { stock = difference(stock, low) } }
  invariant NeverNegative { no select(n: Int | n < 0 and n in stock) }
  invariant NatIsTheScope { #select(n: Nat | n >= 0) = 3 }
  invariant IntIsTheScope { #select(n: Int | n = n) = 4 }
  invariant KeepsZero { 0 in stock }
  reachable OnlyTwo { stock = select(n: Nat | n > 1) }
  scope Int = -1..2, steps = 4
}
",
        &[
            ("NeverNegative", "holds"),
            ("NatIsTheScope", "holds"),
            ("IntIsTheScope", "holds"),
            ("KeepsZero", "violated"),
            ("OnlyTwo", "reachable"),
        ],
    );
}

/// `choose` from a selection a guard shows nonempty takes the first member
/// in the order of the declaration.
#[test]
fn a_choice_from_a_selection_is_answered() {
    agrees(
        "choice",
        "model Queue {
  enum Job = A | B | C
  var waiting: set Job
  var running: lone Job
  init { waiting = {B, C}, no running }
  derive ready = select(j: Job | j in waiting and no running)
  behavior start() {
    guard { some ready }
    update { running = choose(j: ready), waiting = waiting - choose(j: ready) }
  }
  behavior stop() { guard { some running } update { running = none } }
  invariant NeverA { running != A }
  invariant BBeforeC { C in running implies B not in waiting }
  reachable RunsC { running = C }
  scope steps = 4
}
",
        &[
            ("NeverA", "holds"),
            ("BBeforeC", "holds"),
            ("RunsC", "reachable"),
        ],
    );
}

/// The integers inside a choice take part in the bit width: 9 does not fit
/// the 4 bits that hold the other integers of the model, where it would
/// wrap to -7 and leave C alone in the set.
#[test]
fn a_number_inside_a_choice_does_not_wrap() {
    for bound in ["#waiting < 9", "9 > #waiting"] {
        agrees(
            "choice-width",
            &format!(
                "model Queue {{
  enum Job = A | B | C
  var waiting: set Job
  var next: lone Job
  init {{ waiting = C, no next }}
  behavior pick() {{ update {{ next = choose(j: C + select(k: Job | {bound})) }} }}
  invariant NeverA {{ next != A }}
  reachable PicksA {{ next = A }}
  scope steps = 1
}}
"
            ),
            &[("NeverA", "violated"), ("PicksA", "reachable")],
        );
    }
}

/// A model of one enum of `members` members and one var over it.
fn wide(members: usize) -> String {
    let names: Vec<String> = (0..members).map(|index| format!("M{index}")).collect();
    let last = members - 1;
    format!(
        "model Wide {{
  enum Member = {}
  var held: set Member
  init {{ no held }}
  behavior take(m: Member) {{ update {{ held = m }} }}
  invariant AtMostOne {{ lone held }}
  invariant NeverLast {{ M{last} not in held }}
  scope steps = 1
}}
",
        names.join(" | ")
    )
}

/// An enum of more members than ralloy takes in an explicit scope, and a
/// model of more signatures than the 16 it took before.
#[test]
fn wide_enums_are_answered() {
    for members in [8, 9, 14, 15, 20] {
        agrees(
            &format!("wide-{members}"),
            &wide(members),
            &[("AtMostOne", "holds"), ("NeverLast", "violated")],
        );
    }
}

/// A limit of ralloy is met before the search, as an unsupported model.
#[test]
fn a_model_past_the_limits_is_unsupported() {
    let refusal = |members: usize| {
        let model = idealis_model::parse(&wide(members)).unwrap();
        let sat = idealis_check::checkers()
            .into_iter()
            .find(|checker| checker.name() == "sat")
            .unwrap();
        let question = &idealis_check::questions(&model)[0];
        match sat.supports(&model, question) {
            idealis_check::Support::Yes(_) => None,
            idealis_check::Support::No(reason) => Some(reason),
        }
    };
    // 47 members, World and the 16 integers of 4 bits are 64 atoms.
    assert_eq!(refusal(47), None);
    let reason = refusal(48).unwrap();
    assert!(reason.contains("65 atoms exceed"), "{reason}");
}

/// The largest universe is answered, so the limit above is not too low.
#[test]
fn the_largest_universe_is_answered() {
    let model = idealis_model::parse(&wide(47)).unwrap();
    let alloy = ralloy::Model::parse(&idealis_model::to_alloy(&model)).unwrap();
    let command = alloy
        .commands()
        .iter()
        .position(|command| command.label == idealis_model::alloy_label("NeverLast"))
        .unwrap();
    assert_eq!(
        alloy.analyze(command, 50_000_000).unwrap().status,
        ralloy::Status::Counterexample
    );
}
