//! `inductive` (#323, plans 0170 and 0171): whether an invariant is kept by
//! initialization and every step, for every integer value, with a CTI the
//! reference semantics confirms when it is not.
use idealis_check::inductive::{Answer, inductive};

const WORK: u32 = idealis_check::inductive::DEFAULT_WORK;

fn fixture(path: &str, config: Option<&str>) -> idealis_model::Model {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    let (model, _) =
        idealis_check::project::load_configurable_model_source(path.to_str().unwrap()).unwrap();
    let model = model.into_model();
    match config {
        Some(name) => model.configured(name).unwrap(),
        None => model,
    }
}

fn answer(report: &idealis_check::inductive::Report, name: &str) -> Answer {
    report
        .invariants
        .iter()
        .find(|invariant| invariant.name == name)
        .unwrap_or_else(|| panic!("no invariant {name}: {report:?}"))
        .answer
}

/// A count below a limit that no config pins: no scope covers every limit.
const BELOW: &str = "
model Below {
  rel limit: one Nat
  var count: one Nat
  init { count = 0 }
  behavior up() {
    guard { count < limit }
    update { count = count + 1 }
  }
  invariant WithinLimit { count <= limit }
  scope Int = 0..3
}";

/// Steps of two from 0 never reach 5, but from 3 they do.
const EVEN: &str = "
model Even {
  var x: one Nat
  init { x = 0 }
  behavior step() { update { x = x + 2 } }
  invariant NeverFive { x != 5 }
  scope Int = 0..8
}";

#[test]
fn a_bound_by_an_unpinned_limit_is_inductive_for_every_limit() {
    let model = idealis_model::parse(BELOW).unwrap();
    let report = inductive(&model, WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
}

#[test]
fn an_invariant_that_holds_but_is_not_inductive_has_a_confirmed_cti() {
    let model = idealis_model::parse(EVEN).unwrap();
    let report = inductive(&model, WORK);
    assert_eq!(report.status, Answer::NotInductive, "{report:?}");
    let cti = report.invariants[0].cti.as_ref().unwrap();
    assert_eq!(cti.state["x"], 3, "{cti:?}");
    assert_eq!(cti.command.as_ref().unwrap()["kind"], "step");
}

#[test]
fn the_handshake_answers_per_config_over_unbounded_counts() {
    let path = "fixtures/composition/timed-wait/handshake.ideal";
    let alternating = inductive(&fixture(path, Some("alternating")), WORK);
    assert_eq!(answer(&alternating, "OwedIsPending"), Answer::Inductive);
    let saturating = inductive(&fixture(path, Some("saturating")), WORK);
    assert_eq!(answer(&saturating, "OwedIsPending"), Answer::NotInductive);
    let invariant = &saturating.invariants[0];
    assert_eq!(
        invariant.cti.as_ref().unwrap().command.as_ref().unwrap()["kind"],
        "request"
    );
}

#[test]
fn an_invariant_expected_violated_is_its_own_induction_hypothesis() {
    // Without itself in the state before, the CTI would already break it,
    // and the reference semantics would not confirm it (plan 0170).
    let report = inductive(
        &fixture("fixtures/derive-params/saturate.ideal", None),
        WORK,
    );
    assert_eq!(
        answer(&report, "NeverSaturated"),
        Answer::NotInductive,
        "{report:?}"
    );
}

/// Visiting along a fixed graph from its root (plan 0176).
const GRAPH: &str = "
entity Node
model Walk {
  rel root: one Node
  rel edges: Node -> set Node
  var visited: set Node
  init { visited = root }
  behavior visit(n: Node) {
    guard { some m: visited | n in m.edges }
    update { visited = visited + n }
  }
  invariant WithinReach { visited in reachableFrom(root, edges) }
  invariant WithinClosure expect violated { visited in root.closure(edges) }
  scope Node = 3
}";

#[test]
fn reachable_from_and_closure_are_in_the_fragment() {
    let alone = |drop: &str| {
        let source = GRAPH.replace(drop, "");
        inductive(&idealis_model::parse(&source).unwrap(), WORK)
    };
    let reach = alone("invariant WithinClosure expect violated { visited in root.closure(edges) }");
    assert_eq!(
        answer(&reach, "WithinReach"),
        Answer::Inductive,
        "{reach:?}"
    );
    let report = alone("invariant WithinReach { visited in reachableFrom(root, edges) }");
    // The root is visited but lies on no cycle: a confirmed CTI at init.
    let closure = report
        .invariants
        .iter()
        .find(|invariant| invariant.name == "WithinClosure")
        .unwrap();
    assert_eq!(closure.answer, Answer::NotInductive, "{report:?}");
    assert!(
        closure.cti.as_ref().unwrap().command.is_none(),
        "{closure:?}"
    );
}

/// Releasing items removes their rows (plan 0176).
const LOANS: &str = "
entity Item
entity Person
model Loans {
  var owner: Item -> lone Person
  var lent: set Item
  init { no owner, no lent }
  behavior lend(i: Item, p: Person) {
    guard { i not in lent }
    update {
      owner[i] = p
      lent = lent + i
    }
  }
  behavior returnAll() {
    guard { some lent }
    update {
      owner = withoutKeys(owner, lent)
      lent = none
    }
  }
  invariant OwnedIsLent { keys(owner) = lent }
  scope Item = 2, Person = 2
}";

#[test]
fn without_keys_is_in_the_fragment() {
    let report = inductive(&idealis_model::parse(LOANS).unwrap(), WORK);
    assert_eq!(
        answer(&report, "OwnedIsLent"),
        Answer::Inductive,
        "{report:?}"
    );
}

/// A counter kept equal to the number of waiting clients (plan 0176).
const QUEUE: &str = "
entity Client
model Queue {
  var waiting: set Client
  var size: one Nat
  init { no waiting, size = 0 }
  behavior enter(c: Client) {
    guard { c not in waiting }
    update {
      waiting = waiting + c
      size = size + 1
    }
  }
  behavior leave(c: Client) {
    guard { c in waiting }
    update {
      waiting = waiting - c
      size = size - 1
    }
  }
  invariant SizeCounts { size = #waiting }
  invariant AtMostTwo expect violated { #waiting <= 2 }
  scope Client = 3, Int = 0..3
}";

#[test]
fn a_count_of_atoms_is_in_the_fragment() {
    // Each invariant alone: one expected violated is not assumed of the
    // other, which would make it only relative.
    let alone = |drop: &str| {
        let source = QUEUE.replace(drop, "");
        inductive(&idealis_model::parse(&source).unwrap(), WORK)
    };
    let counted = alone("invariant AtMostTwo expect violated { #waiting <= 2 }");
    assert_eq!(
        answer(&counted, "SizeCounts"),
        Answer::Inductive,
        "{counted:?}"
    );
    let bounded = alone("invariant SizeCounts { size = #waiting }");
    assert_eq!(
        answer(&bounded, "AtMostTwo"),
        Answer::NotInductive,
        "{bounded:?}"
    );
}

#[test]
fn running_out_of_work_is_budget_not_inductive() {
    let model = idealis_model::parse(BELOW).unwrap();
    let report = inductive(&model, 1);
    assert_eq!(report.status, Answer::Budget, "{report:?}");
}

#[test]
fn a_model_without_invariants_is_not_a_pass() {
    let model = idealis_model::parse(
        "model Empty {
  var x: one Nat
  init { x = 0 }
  behavior step() { update { x = x + 1 } }
  scope Int = 0..3
}",
    )
    .unwrap();
    let report = inductive(&model, WORK);
    assert_eq!(report.status, Answer::Unsupported, "{report:?}");
}

#[test]
fn the_cli_exits_by_the_answer() {
    let dir = std::env::temp_dir().join(format!("idealis-inductive-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let run = |name: &str, source: &str, extra: &[&str]| {
        let path = dir.join(format!("{name}.ideal"));
        std::fs::write(&path, source).unwrap();
        std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
            .arg("inductive")
            .arg(&path)
            .args(extra)
            .output()
            .unwrap()
    };
    let below = run("below", BELOW, &[]);
    assert_eq!(below.status.code(), Some(0), "{below:?}");
    let report: serde_json::Value = serde_json::from_slice(&below.stdout).unwrap();
    assert_eq!(report["status"], "inductive");
    assert_eq!(run("even", EVEN, &[]).status.code(), Some(1));
    assert_eq!(
        run("budget", BELOW, &["--max-work", "1"]).status.code(),
        Some(2)
    );
}

#[test]
fn reachability_over_many_nodes_is_ranked_and_agrees_with_the_small_graph() {
    // 17 nodes: past the squared matrix, reachability is a set closed
    // under the edges whose members each have a predecessor of lower rank
    // (plan 0177).
    let members: Vec<String> = (1..=17).map(|i| format!("N{i}")).collect();
    let large = GRAPH
        .replace(
            "entity Node",
            &format!("enum Node = {}", members.join(" | ")),
        )
        .replace("scope Node = 3", "");
    let alone = |drop: &str| {
        let source = large.replace(drop, "");
        inductive(&idealis_model::parse(&source).unwrap(), WORK)
    };
    let reach = alone("invariant WithinClosure expect violated { visited in root.closure(edges) }");
    assert_eq!(
        answer(&reach, "WithinReach"),
        Answer::Inductive,
        "{reach:?}"
    );
    let closure = alone("invariant WithinReach { visited in reachableFrom(root, edges) }");
    assert_eq!(
        answer(&closure, "WithinClosure"),
        Answer::NotInductive,
        "{closure:?}"
    );
}

#[test]
fn counts_and_closures_inside_quantifiers_stay_within_the_declarations() {
    // Four parties, but every quantified `from(p)` and `#owns` used to
    // declare its own auxiliary Booleans (plan 0177).
    let report = inductive(
        &fixture("fixtures/closure-lowering/sum-closure.ideal", None),
        WORK,
    );
    assert!(
        report
            .invariants
            .iter()
            .all(|invariant| invariant.answer != Answer::Rejected),
        "{report:?}"
    );
}

#[test]
fn without_a_config_each_config_scope_is_checked() {
    // `two` has two named handlers, `three` adds an unnamed one that can
    // be read first. The model's own scope is `two`'s; an answer for it
    // alone would call both invariants inductive (plan 0176).
    let report = inductive(
        &fixture("fixtures/named-members/named-sat.ideal", None),
        WORK,
    );
    assert_eq!(
        answer(&report, "NamedFirst"),
        Answer::NotInductive,
        "{report:?}"
    );
    assert_eq!(
        answer(&report, "AtMostTwo"),
        Answer::NotInductive,
        "{report:?}"
    );
    let two = inductive(
        &fixture("fixtures/named-members/named-sat.ideal", Some("two")),
        WORK,
    );
    assert_eq!(two.status, Answer::Inductive, "{two:?}");
}

/// Workers taken in declaration order (plan 0177).
const PICK: &str = "
model Pick {
  entity Worker { W1, W2, W3 }
  var idle: set Worker
  var busy: set Worker
  init { idle = Worker, no busy }
  behavior assign() {
    guard { some idle }
    update {
      idle = idle - choose(x: idle)
      busy = busy + choose(x: idle)
    }
  }
  invariant Partition { no idle & busy }
  invariant Cover { idle + busy = Worker }
  invariant InOrder { W2 in busy implies W1 in busy }
}";

#[test]
fn a_choose_from_a_set_known_nonempty_takes_the_first_atom() {
    // InOrder is inductive only if choose takes the least idle worker:
    // taking W2 leaves W1 out of idle, so in busy by Cover.
    let report = inductive(&idealis_model::parse(PICK).unwrap(), WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
}

#[test]
fn a_step_that_chooses_from_an_empty_set_is_a_confirmed_cti() {
    // The reference semantics reports choosing from an empty set as an
    // error; the step is not left out as if its guard were false.
    let source = PICK.replace("guard { some idle }\n", "");
    let report = inductive(&idealis_model::parse(&source).unwrap(), WORK);
    let invariant = &report.invariants[0];
    assert_eq!(invariant.answer, Answer::NotInductive, "{report:?}");
    assert!(
        invariant.reason.as_deref().unwrap_or("").contains("choose"),
        "{report:?}"
    );
}

#[test]
fn an_invariant_that_may_choose_from_an_empty_set_is_not_shown() {
    for (path, name) in [
        ("fixtures/choose/verify-invariant.ideal", "I"),
        ("fixtures/choose/empty-property.ideal", "FirstIsJ1"),
        ("fixtures/choose/empty-update.ideal", "NothingRuns"),
    ] {
        let report = inductive(&fixture(path, None), WORK);
        assert_eq!(
            answer(&report, name),
            Answer::NotInductive,
            "{path}: {report:?}"
        );
    }
}

#[test]
fn a_choose_behind_a_false_premise_is_not_evaluated() {
    // `W1 in idle implies first = W1` reads `first`, a choose from `idle`,
    // only when `idle` holds W1, as the reference evaluator does.
    let report = inductive(&fixture("fixtures/choose/places.ideal", None), WORK);
    for name in ["FirstIsIdle", "W1BeforeOthers"] {
        assert_eq!(
            answer(&report, name),
            Answer::Inductive,
            "{name}: {report:?}"
        );
    }
}

/// A counter clamped to a range set by a rel (plan 0177).
const CLAMP: &str = "
model Clamp {
  rel hi: one Nat
  var u: one Int
  init { u = 0 }
  behavior up() {
    guard { u + 1 in 0..hi }
    update { u = u + 1 }
  }
  behavior down() {
    guard { u - 1 in 0..hi }
    update { u = u - 1 }
  }
  invariant InRange { u in 0..hi }
  scope Int = -1..4
}";

#[test]
fn membership_in_a_range_is_a_pair_of_bounds() {
    let report = inductive(&idealis_model::parse(CLAMP).unwrap(), WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
    let loose = CLAMP.replace("guard { u + 1 in 0..hi }", "guard { u + 1 in 0..hi + 1 }");
    let report = inductive(&idealis_model::parse(&loose).unwrap(), WORK);
    assert_eq!(report.status, Answer::NotInductive, "{report:?}");
}

/// Offers paid from a stored set of integers (plan 0177).
const OFFERS: &str = "
model Offers {
  var spent: one Nat
  var offers: set Nat
  init { spent = 0, offers = {1, 2} }
  behavior pay(n: offers) {
    guard { spent + n <= 3 }
    update {
      spent = spent + n
      offers = difference(offers, n)
    }
  }
  invariant SpentBound { spent <= 3 }
  invariant FewOffers { #offers <= 2 }
  scope Int = 0..3
}";

#[test]
fn a_set_of_integers_is_encoded_within_the_scope_and_says_so() {
    let report = inductive(&idealis_model::parse(OFFERS).unwrap(), WORK);
    assert_eq!(
        answer(&report, "SpentBound"),
        Answer::Inductive,
        "{report:?}"
    );
    // Paying only removes offers from a state that has at most two.
    assert_eq!(
        answer(&report, "FewOffers"),
        Answer::Inductive,
        "{report:?}"
    );
    // The elements of offers range over scope Int only, not every integer.
    assert_eq!(report.bounded, vec!["offers".to_string()], "{report:?}");
}

/// Tickets taken from the least free number (plan 0177).
const TICKETS: &str = "
model Tickets {
  var free: set Nat
  var taken: set Nat
  var last: lone Nat
  init { free = {1, 2, 3}, no taken, no last }
  behavior take() {
    guard { some free }
    update {
      last = choose(n: free)
      free = difference(free, choose(n: free))
      taken = union(taken, choose(n: free))
    }
  }
  behavior giveBack(n: taken) {
    update {
      taken = difference(taken, n)
      free = union(free, n)
    }
  }
  invariant Apart { no free & taken }
  invariant LastBelowFree { all n: free | some last implies last < n }
  scope Int = 0..3
}";

#[test]
fn the_least_of_a_set_of_integers_is_chosen() {
    let alone = |drop: &str| {
        let source = TICKETS.replace(drop, "");
        inductive(&idealis_model::parse(&source).unwrap(), WORK)
    };
    let apart = alone("invariant LastBelowFree { all n: free | some last implies last < n }");
    assert_eq!(apart.status, Answer::Inductive, "{apart:?}");
    // Taking the least keeps the rest above it, but giving back a smaller
    // number breaks it: a CTI only if choose takes the least.
    let below = alone("invariant Apart { no free & taken }");
    let cti = below.invariants[0].cti.as_ref().expect("a CTI");
    assert_eq!(
        cti.command.as_ref().unwrap()["kind"],
        "giveBack",
        "{below:?}"
    );
}

/// Two counters whose sum is bounded (plan 0177).
const SUM: &str = "
model Sum {
  var x: one Nat
  var y: one Nat
  init { x = 0, y = 0 }
  behavior moveX() {
    guard { y > 0 }
    update {
      x = x + 1
      y = y - 1
    }
  }
  behavior addY() {
    guard { x + y < 10 }
    update { y = y + 1 }
  }
  invariant Total { x + y <= 10 }
  scope Int = 0..10
}";

#[test]
fn a_sum_of_two_counters_is_linear_arithmetic() {
    let report = inductive(&idealis_model::parse(SUM).unwrap(), WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
    let loose = SUM.replace("guard { x + y < 10 }", "guard { x + y <= 10 }");
    let report = inductive(&idealis_model::parse(&loose).unwrap(), WORK);
    assert_eq!(report.status, Answer::NotInductive, "{report:?}");
}

/// A balance as a record with an integer field (plan 0177).
const WALLET: &str = "
model Wallet {
  enum Currency = JPY | USD
  data Money = { amount: Nat, currency: Currency }
  var balance: one Money
  var spent: one Nat
  init { balance = Money { amount: 10, currency: JPY }, spent = 0 }
  behavior pay(n: Nat) {
    guard { n <= balance.amount }
    update {
      balance = Money { amount: balance.amount - n, currency: balance.currency }
      spent = spent + n
    }
  }
  invariant Conserved { balance.amount + spent = 10 }
  invariant Yen { balance.currency = JPY }
  scope Int = 0..10
}";

#[test]
fn a_record_with_an_integer_field_is_a_tuple_of_its_fields() {
    let report = inductive(&idealis_model::parse(WALLET).unwrap(), WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
    let leak = WALLET.replace("spent = spent + n\n", "spent = spent + n + 1\n");
    let report = inductive(&idealis_model::parse(&leak).unwrap(), WORK);
    assert_eq!(
        answer(&report, "Conserved"),
        Answer::NotInductive,
        "{report:?}"
    );
    let cti = report.invariants[0].cti.as_ref().expect("a CTI");
    assert_eq!(cti.state["balance"]["currency"], "JPY", "{report:?}");
    let yen = leak.replace("invariant Conserved { balance.amount + spent = 10 }", "");
    let report = inductive(&idealis_model::parse(&yen).unwrap(), WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
}

/// Replies per part, records of finite fields (plan 0177).
const REPLIES: &str = "
model Replies {
  entity Part { P1, P2 }
  enum Tag = Fresh | Stale
  enum Status = Ok | Failed
  data Reply = { tag: Tag, status: Status }
  var replies: Part -> lone Reply
  init { no replies }
  behavior answer(p: Part, s: Status) {
    guard { no p.replies }
    update { replies = replies + p -> Reply { tag: Fresh, status: s } }
  }
  behavior age(p: Part) {
    guard { some p.replies }
    update { replies = replies ++ p -> Reply { tag: Stale, status: p.replies.status } }
  }
  invariant OkFresh { all p: Part | some p.replies implies p.replies.tag = Fresh }
  invariant Known { all p: Part | some p.replies implies p.replies.status in Ok + Failed }
}";

#[test]
fn records_of_finite_fields_are_values_of_a_relation() {
    let known = REPLIES.replace(
        "invariant OkFresh { all p: Part | some p.replies implies p.replies.tag = Fresh }",
        "",
    );
    let report = inductive(&idealis_model::parse(&known).unwrap(), WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
    let report = inductive(&idealis_model::parse(REPLIES).unwrap(), WORK);
    let cti = report.invariants[0].cti.as_ref().expect("a CTI");
    assert_eq!(cti.command.as_ref().unwrap()["kind"], "age", "{report:?}");
}

/// A level wrapping an integer with a refinement (plan 0177).
const LEVELS: &str = "
model Levels {
  data Level = Int where { 0 <= value <= 2 }
  var level: one Level
  init { level = Level(0) }
  behavior up() {
    guard { level.value < 2 }
    update { level = Level(level.value + 1) }
  }
  behavior reset() {
    update { level = Level(0) }
  }
  invariant NotNegative { level.value >= 0 }
  invariant BelowTwo { level.value < 2 }
  scope Int = 0..3
}";

#[test]
fn a_wrapped_integer_keeps_its_refinement_in_every_state() {
    let alone = LEVELS.replace("invariant BelowTwo { level.value < 2 }", "");
    let report = inductive(&idealis_model::parse(&alone).unwrap(), WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
    let report = inductive(&idealis_model::parse(LEVELS).unwrap(), WORK);
    let cti = report.invariants[1].cti.as_ref().expect("a CTI");
    assert_eq!(cti.state["level"]["value"], 1, "{report:?}");
    // Without the guard, up from 2 would make Level(3); the refinement
    // leaves that step out, as the reference reports it as a broken
    // declaration rather than a state.
    let unguarded = alone.replace("guard { level.value < 2 }\n", "").replace(
        "invariant NotNegative { level.value >= 0 }",
        "invariant AtMostTwo { level.value <= 2 }",
    );
    let report = inductive(&idealis_model::parse(&unguarded).unwrap(), WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
}

/// An outcome as a variant with payloads (plan 0177).
const OUTCOME: &str = "
model Outcome {
  data Amount = { units: Nat }
  enum Reason = Declined | Offline
  variant Result = Pending | Paid(Amount) | Rejected(Reason)
  var result: one Result
  init { result = Pending() }
  behavior pay(n: Nat) {
    guard {
      is(result, Pending)
      n > 0
    }
    update { result = Paid(Amount { units: n }) }
  }
  behavior reject(r: Reason) {
    guard { is(result, Pending) }
    update { result = Rejected(r) }
  }
  invariant NoZeroPayment { payload(result, Paid) != Amount { units: 0 } }
  scope Int = 0..2
}";

#[test]
fn a_variant_is_its_tag_and_payload() {
    let report = inductive(&idealis_model::parse(OUTCOME).unwrap(), WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
    let zero = OUTCOME.replace("      n > 0\n", "");
    let report = inductive(&idealis_model::parse(&zero).unwrap(), WORK);
    let cti = report.invariants[0].cti.as_ref().expect("a CTI");
    assert_eq!(cti.state["result"]["tag"], "Pending", "{report:?}");
    assert_eq!(cti.command.as_ref().unwrap()["n"], 0, "{report:?}");
}

/// A queue of clients as a bounded sequence (plan 0177).
const FIFO: &str = "
model Fifo {
  enum Client = C1 | C2 | C3
  sequence Waiters = Client, max = 2
  var waiting: one Waiters
  var served: set Client
  init { waiting = Waiters[], no served }
  behavior join(c: Client) {
    guard { c not in elements(waiting), c not in served, len(waiting) < 2 }
    update { waiting = append(waiting, c) }
  }
  behavior serve() {
    guard { len(waiting) > 0 }
    update {
      served = served + at(waiting, 0)
      waiting = tail(waiting)
    }
  }
  behavior drop(c: Client) {
    update { waiting = removeAll(waiting, c) }
  }
  invariant Apart { no elements(waiting) & served }
  invariant Distinct { len(waiting) = 2 implies at(waiting, 0) != at(waiting, 1) }
  invariant Short { len(waiting) <= 1 }
  scope Int = 0..3
}";

#[test]
fn a_bounded_sequence_is_one_row_per_length_and_elements() {
    let apart = FIFO.replace("invariant Short { len(waiting) <= 1 }", "");
    let report = inductive(&idealis_model::parse(&apart).unwrap(), WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
    let short = FIFO
        .replace("invariant Apart { no elements(waiting) & served }", "")
        .replace(
            "invariant Distinct { len(waiting) = 2 implies at(waiting, 0) != at(waiting, 1) }",
            "",
        );
    let report = inductive(&idealis_model::parse(&short).unwrap(), WORK);
    let cti = report.invariants[0].cti.as_ref().expect("a CTI");
    assert_eq!(cti.command.as_ref().unwrap()["kind"], "join", "{report:?}");
    assert_eq!(
        cti.state["waiting"]["$sequence"].as_array().unwrap().len(),
        1,
        "{report:?}"
    );
}

#[test]
fn a_quantifier_over_nat_ranges_over_the_scope() {
    // The reference evaluator binds `Nat` to the nonnegative scope values,
    // so `index` may run past the queue; `at` is then empty.
    let first = FIFO.replace(
        "invariant Short { len(waiting) <= 1 }",
        "invariant Head { all c: Client | (some index: Nat | at(waiting, index) = c and (all earlier: Nat | earlier < index implies at(waiting, earlier) != c)) implies c in elements(waiting) }",
    );
    let report = inductive(&idealis_model::parse(&first).unwrap(), WORK);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
    let wrong = FIFO.replace(
        "invariant Short { len(waiting) <= 1 }",
        "invariant Below { all index: Nat | index < 2 }",
    );
    let report = inductive(&idealis_model::parse(&wrong).unwrap(), WORK);
    let below = report
        .invariants
        .iter()
        .find(|i| i.name == "Below")
        .unwrap();
    assert_eq!(below.answer, Answer::NotInductive, "{report:?}");
}

#[test]
fn the_integers_of_a_lone_value_are_one_term_across_its_templates() {
    // 341 values of Pending each with a retries field: a field per template
    // made the comparison of two checkpoints quadratic in the templates.
    let model = idealis_model::parse(
        "
model Restart {
  enum Work = First | Second | Third | Fourth
  sequence Pending = Work, max = 4
  data Checkpoint = { pending: Pending, retries: Nat }
  var saved: one Checkpoint
  var restored: lone Checkpoint
  init { no restored }
  behavior restart() {
    guard { no restored, saved.retries > 0 }
    update { restored = Checkpoint { pending: saved.pending, retries: saved.retries - 1 } }
  }
  invariant Consumes { some restored implies restored.retries + 1 = saved.retries }
  scope Int = 0..7
}",
    )
    .unwrap();
    let report = inductive(&model, 20_000_000);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
}

#[test]
fn a_reach_kept_by_a_step_is_inductive_past_the_squared_closure() {
    // 30 nodes are ranked, not squared; the reach before and after the
    // step agree only by induction on the ranks, which the lemma of the
    // least lost member states (plan 0177).
    let nodes: Vec<String> = (1..=30).map(|i| format!("N{i}")).collect();
    let chain: Vec<String> = (1..15).map(|i| format!("(N{i} -> N{})", i + 1)).collect();
    let model = idealis_model::parse(&format!(
        "
model Chain {{
  enum Node = {}
  var r: Node -> lone Node
  init {{ r = {} }}
  behavior extend() {{
    update {{ r = if {{ (N15 -> N16) in r }} then r - (N15 -> N16) else r + (N15 -> N16) }}
  }}
  invariant End {{ N15 in reachableFrom(N1, r) }}
}}",
        nodes.join(" | "),
        chain.join(" + ")
    ))
    .unwrap();
    let report = inductive(&model, 20_000_000);
    assert_eq!(report.status, Answer::Inductive, "{report:?}");
}

/// A reply is shown only after its request is stored, through the pending
/// replies, which no invariant mentions (plan 0178).
const UPLOAD: &str = "
model Upload {
  enum Request = Old | New
  var stored: set Request
  var replyPending: set Request
  var writing: set Request
  var shown: lone Request
  init { no stored, no replyPending, no writing, no shown }
  behavior write(r: Request) {
    guard { r not in writing + stored }
    update { writing = writing + r }
  }
  behavior persist(r: Request) {
    guard { r in writing }
    update {
      writing = writing - r
      stored = stored + r
      replyPending = replyPending + r
    }
  }
  behavior deliver(r: Request) {
    guard { r in replyPending }
    update { replyPending = replyPending - r, shown = r }
  }
  invariant VisibleWasStored { shown in stored }
}";

#[test]
fn an_invariant_shown_with_lemmas_is_strengthened() {
    let report = inductive(&idealis_model::parse(UPLOAD).unwrap(), WORK);
    let visible = &report.invariants[0];
    assert_eq!(visible.answer, Answer::Strengthened, "{report:?}");
    assert!(
        visible
            .lemmas
            .iter()
            .any(|lemma| lemma.contains("replyPending") && lemma.contains("stored")),
        "{report:?}"
    );
}

#[test]
fn a_violated_invariant_is_not_strengthened() {
    let model = UPLOAD.replace(
        "invariant VisibleWasStored { shown in stored }",
        "invariant VisibleWasStored { shown in stored }\n  invariant NothingShown { no shown }",
    );
    let report = inductive(&idealis_model::parse(&model).unwrap(), WORK);
    let nothing = report
        .invariants
        .iter()
        .find(|i| i.name == "NothingShown")
        .unwrap();
    assert_eq!(nothing.answer, Answer::NotInductive, "{report:?}");
    assert_eq!(
        report.invariants[0].answer,
        Answer::Strengthened,
        "{report:?}"
    );
}

#[test]
fn lemmas_may_name_records_of_atoms() {
    // `captured` holds receipts, records of two enums: its rows are as
    // finite as atoms, and the proof needs `captured` within `old`, by its
    // rows or by each key being nonempty.
    let model = idealis_model::parse(include_str!(
        "../../../examples/model-patterns/crash-recovery/receipt-migration.ideal"
    ))
    .unwrap();
    let report = inductive(&model, WORK);
    let kept = report
        .invariants
        .iter()
        .find(|i| i.name == "MigratedReceiptsKeepTheirMeaning")
        .unwrap();
    assert_eq!(kept.answer, Answer::Strengthened, "{report:?}");
    assert!(
        kept.lemmas
            .iter()
            .any(|lemma| lemma.contains("captured implies") && lemma.contains("old")),
        "{report:?}"
    );
    assert!(
        kept.lemmas.iter().any(|lemma| lemma.contains("Receipt {")),
        "{report:?}"
    );
}

/// The answer and lemmas of one invariant of an example model.
fn shown(source: &str, name: &str) -> (Answer, Vec<String>) {
    let model = idealis_model::parse(source).unwrap();
    let report = inductive(&model, WORK);
    let invariant = report.invariants.iter().find(|i| i.name == name).unwrap();
    (invariant.answer, invariant.lemmas.clone())
}

#[test]
fn lemmas_may_compare_an_integer_with_a_constant() {
    // A release is counted only once work settles: before, the count is 0.
    let (answer, lemmas) = shown(
        include_str!("../../../examples/model-patterns/http-drain/deadline.ideal"),
        "SettledWorkReleasesOnce",
    );
    assert_eq!(answer, Answer::Strengthened, "{lemmas:?}");
    assert!(
        lemmas
            .iter()
            .any(|lemma| lemma.contains("releaseCount = 0")),
        "{lemmas:?}"
    );
}

#[test]
fn lemmas_may_compare_a_keys_image_with_a_variable() {
    // While open, no pending request is of the current generation.
    let (answer, lemmas) = shown(
        include_str!("../../../examples/model-patterns/circuit-breaker/half-open.ideal"),
        "CurrentTrialIsUnique",
    );
    assert_eq!(answer, Answer::Strengthened, "{lemmas:?}");
    assert!(
        lemmas
            .iter()
            .any(|lemma| lemma.contains(".pending = generation")),
        "{lemmas:?}"
    );
}

#[test]
fn lemmas_may_say_a_relation_of_integer_records_is_nonempty() {
    // `accepted` holds a snapshot with an integer revision: no row of it can
    // be named, but whether it is empty can.
    let (answer, lemmas) = shown(
        include_str!("../../../examples/model-patterns/subscriptions/delivery-revision.ideal"),
        "WitnessMatchesWinner",
    );
    assert_eq!(answer, Answer::Strengthened, "{lemmas:?}");
    assert!(
        lemmas.iter().any(|lemma| lemma.contains("some accepted")),
        "{lemmas:?}"
    );
}

#[test]
fn lemmas_may_be_found_by_blocking_ctis() {
    // A reply is promised for a sealed registration it was sent to: a
    // clause of three rows for each registration, outside the two-row
    // candidates, found by blocking the states that break the invariant.
    let (answer, lemmas) = shown(
        include_str!("../../../examples/model-patterns/crash-recovery/decoder-membership.ideal"),
        "SafeRetirement",
    );
    assert_eq!(answer, Answer::Strengthened, "{lemmas:?}");
    assert!(
        lemmas
            .iter()
            .any(|lemma| lemma.contains(" and ") && lemma.ends_with("in promised")),
        "{lemmas:?}"
    );
}

/// Shown inductive, alone or with lemmas: another invariant's CTI leaves
/// an inductive one `relative` until the lemma search shows it.
fn shown_inductive(report: &idealis_check::inductive::Report, name: &str) -> bool {
    matches!(
        answer(report, name),
        Answer::Inductive | Answer::Strengthened
    )
}

#[test]
fn a_relation_keyed_by_records_of_atoms_has_a_row_per_record() {
    let report = inductive(&fixture("fixtures/record-keys/damage.ideal", None), WORK);
    assert!(shown_inductive(&report, "TwoStarsHitHarder"), "{report:?}");
    assert!(shown_inductive(&report, "Total"), "{report:?}");
    assert_eq!(answer(&report, "Alive"), Answer::NotInductive, "{report:?}");
    assert!(report.bounded.is_empty(), "{report:?}");
}

#[test]
fn a_relation_keyed_by_records_of_integers_is_keyed_within_the_scope() {
    for config in ["tiny", "two"] {
        let model = fixture("fixtures/record-keys/board.ideal", Some(config));
        let report = inductive(&model, WORK);
        assert!(shown_inductive(&report, "OnBoard"), "{config}: {report:?}");
        // The CTI holds a key past the scope's other values only empty.
        assert_eq!(
            answer(&report, "NotFull"),
            Answer::NotInductive,
            "{config}: {report:?}"
        );
        assert_eq!(report.bounded, ["board"], "{config}: {report:?}");
    }
}

#[test]
fn a_key_of_a_range_a_config_fixes_has_a_row_per_cell() {
    for config in ["tiny", "two"] {
        let model = fixture("fixtures/record-keys/grid.ideal", Some(config));
        let report = inductive(&model, WORK);
        assert!(shown_inductive(&report, "Cells"), "{config}: {report:?}");
        assert_eq!(
            answer(&report, "NotFull"),
            Answer::NotInductive,
            "{config}: {report:?}"
        );
    }
    // Without a config the range has no ends, so each config is checked
    // with its own, and each invariant keeps its weakest answer.
    let report = inductive(&fixture("fixtures/record-keys/grid.ideal", None), WORK);
    assert!(shown_inductive(&report, "Cells"), "{report:?}");
    assert_eq!(
        answer(&report, "NotFull"),
        Answer::NotInductive,
        "{report:?}"
    );
}

#[test]
fn a_fold_visits_the_elements_of_a_sequence_in_order() {
    let report = inductive(&fixture("fixtures/fold/shop.ideal", None), WORK);
    assert_eq!(
        answer(&report, "BoughtWithinOffers"),
        Answer::Inductive,
        "{report:?}"
    );
}

/// A fold over a range of fixed ends: the sum 0 + 1 + 2 + 3 is 6 only if
/// every element is visited once, and `total` can only be that sum.
const TRIANGLE: &str = "
model Triangle {
  var total: one Int
  init { total = 0 }
  behavior add() {
    update { total = fold(i: 0..3, acc = 0 | acc + i) }
  }
  invariant Six { total = 0 or total = 6 }
  invariant NotSeven { total != 7 }
  scope Int = 0..8
}";

#[test]
fn a_fold_over_a_range_adds_each_integer_once() {
    let report = inductive(&idealis_model::parse(TRIANGLE).unwrap(), WORK);
    assert_eq!(answer(&report, "Six"), Answer::Inductive, "{report:?}");
    let wrong = TRIANGLE.replace("total = 0 or total = 6", "total = 0 or total = 5");
    let report = inductive(&idealis_model::parse(&wrong).unwrap(), WORK);
    assert_eq!(answer(&report, "Six"), Answer::NotInductive, "{report:?}");
}

#[test]
fn a_divisor_that_configs_fix_is_any_positive_integer_without_one() {
    // Every config fixes `every`, but without `--config` it is free: the
    // invariants that divide by the literal 3 are still shown.
    let report = inductive(&fixture("fixtures/division/growth.ideal", None), WORK);
    for name in ["NothingIsLost", "PlainsBelowAMerge"] {
        assert_eq!(
            answer(&report, name),
            Answer::Inductive,
            "{name}: {report:?}"
        );
    }
}

/// A quotient by a const no config fixes is at most what it divides.
const SHARE: &str = "
model Share {
  const parts: one Nat
  var total: one Nat
  var each: one Nat
  init { total = 0, each = 0 }
  behavior grow() { update { total = total + 1, each = (total + 1) / parts } }
  invariant AtMostTotal { each <= total }
  invariant Remainder { total % parts < parts }
  config halves { parts = 2 }
  config thirds { parts = 3 }
  scope Int = 0..4
}";

#[test]
fn a_quotient_by_an_unfixed_divisor_is_bounded_by_what_it_divides() {
    let report = inductive(&idealis_model::parse(SHARE).unwrap(), WORK);
    for name in ["AtMostTotal", "Remainder"] {
        assert_eq!(
            answer(&report, name),
            Answer::Inductive,
            "{name}: {report:?}"
        );
    }
}

#[test]
fn a_sequence_of_too_many_values_picks_each_element() {
    // 341 batches make 116,623 journals: each position picks a batch.
    let path = "examples/model-patterns/crash-recovery/deduplicate-batch.ideal";
    let report = inductive(&fixture(path, None), WORK);
    assert!(shown_inductive(&report, "NoDuplicateBatches"), "{report:?}");
}

/// As deduplicate-batch.ideal, without the check that keeps a batch once.
const DUPLICATES: &str = "
model Duplicates {
  enum Work = First | Second | Third | Fourth
  sequence Batch = Work, max = 4
  sequence Journal = Batch, max = 2
  var applied: one Journal
  init { applied = Journal[Batch[First, Second]] }
  behavior receive(batch: Batch) {
    guard { batch = Batch[First, Second] or batch = Batch[First, Third] }
    update {
      if { len(applied) < 2 } then { applied = append(applied, batch) }
    }
  }
  invariant NoDuplicateBatches { #elements(applied) = len(applied) }
  scope Int = 0..2
}";

#[test]
fn a_picked_element_is_compared_by_its_choice() {
    let report = inductive(&idealis_model::parse(DUPLICATES).unwrap(), WORK);
    assert_eq!(
        answer(&report, "NoDuplicateBatches"),
        Answer::NotInductive,
        "{report:?}"
    );
}

/// sparse-domain.ideal without the invariant on reach: a closure over 80
/// nodes, more than the encoding builds.
fn transitive(toggled: &str) -> String {
    let nodes: Vec<String> = (1..=80).map(|n| format!("N{n}")).collect();
    format!(
        "model Transitive {{
  enum Node = {}
  var r: Node -> lone Node
  var cur: one Node
  init {{ no r, cur = N1 }}
  behavior hop(n: Node) {{
    guard {{ n not in cur }}
    update {{ cur = n }}
  }}
  behavior toggle() {{
    update {{ r = if {{ some r }} then none else ({toggled}) }}
  }}
  invariant ClosureSmall {{ closure(r) in r }}
}}",
        nodes.join(" | ")
    )
}

#[test]
fn a_closure_too_large_to_build_is_any_relation_between_its_bounds() {
    let report = inductive(
        &idealis_model::parse(&transitive("N1 -> N2")).unwrap(),
        WORK,
    );
    assert_eq!(
        answer(&report, "ClosureSmall"),
        Answer::Inductive,
        "{report:?}"
    );
}

#[test]
fn a_closure_too_large_to_build_still_finds_a_step_that_breaks_it() {
    let model = transitive("N1 -> N2 + N2 -> N3");
    let report = inductive(&idealis_model::parse(&model).unwrap(), WORK);
    assert_eq!(
        answer(&report, "ClosureSmall"),
        Answer::NotInductive,
        "{report:?}"
    );
}

#[test]
fn a_relation_of_more_rows_than_pairs_allow_is_strengthened_with_single_memberships() {
    let nodes: Vec<String> = (1..=10).map(|n| format!("N{n}")).collect();
    let chain: Vec<String> = (1..5).map(|n| format!("(N{n} -> N{})", n + 1)).collect();
    let source = format!(
        "model Chain {{
  enum Node = {}
  var r: Node -> lone Node
  init {{ r = {} }}
  behavior extend() {{
    update {{ r = if {{ (N5 -> N6) in r }} then r - (N5 -> N6) else r + (N5 -> N6) }}
  }}
  invariant NothingPastTheChain {{ no reachableFrom(N1, r) & N7 }}
}}",
        nodes.join(" | "),
        chain.join(" + ")
    );
    let report = inductive(&idealis_model::parse(&source).unwrap(), WORK);
    let shown = report
        .invariants
        .iter()
        .find(|invariant| invariant.name == "NothingPastTheChain")
        .unwrap();
    assert_eq!(shown.answer, Answer::Strengthened, "{report:?}");
    assert!(
        shown.lemmas.iter().any(|lemma| lemma == "no N6.r"),
        "{:?}",
        shown.lemmas
    );
}

fn squares(invariant: &str) -> idealis_model::Model {
    idealis_model::parse(&format!(
        "model Squares {{
  const side: one Nat
  var x: one Int
  init {{ x = 0 }}
  behavior up() {{ update {{ x = x + 1 }} }}
  behavior down() {{ update {{ x = x - 1 }} }}
  invariant {invariant}
  config small {{ side = 2 }}
  scope Int = -4..4
}}"
    ))
    .unwrap()
}

#[test]
fn a_product_of_two_terms_keeps_the_sign_of_its_factors() {
    let report = inductive(&squares("Square { x * x >= 0 }"), WORK);
    assert_eq!(answer(&report, "Square"), Answer::Inductive, "{report:?}");
}

#[test]
fn a_product_of_two_terms_is_exact_for_small_factors() {
    let report = inductive(&squares("Area { x * side < 9 }"), WORK);
    assert_eq!(answer(&report, "Area"), Answer::NotInductive, "{report:?}");
}
