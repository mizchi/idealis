//! `eventually always` (TLA+ `<>[]P`) and fairness over a group of
//! operations (`weak (a | b)`, TLA+ `WF_vars(A \/ B)`) (plan 0166).
//!
//! The expected verdicts are TLC's on the equivalent TLA+ specifications,
//! recorded in `crates/idealis-model/grammar-decisions.md`.
use idealis_check::{Budget, Coverage, Report, Selection, Verdict};

fn check(model: &idealis_model::Model, name: &str) -> Report {
    idealis_check::check(model, name, &Selection::All, Budget::default()).unwrap()
}

/// Both temporal checkers answer, agree with `expected`, and give a lasso
/// for a violation; the other checkers say why they do not answer.
fn assert_temporal(model: &idealis_model::Model, name: &str, expected: Verdict) {
    let report = check(model, name);
    let checkers: Vec<_> = report.answers.iter().map(|a| a.checker).collect();
    assert_eq!(checkers, ["explicit", "rprob"], "{name}: {report:?}");
    for answer in &report.answers {
        assert_eq!(answer.coverage, Coverage::Complete);
        assert_eq!(
            answer.verdict, expected,
            "{name} {}: {:?}",
            answer.checker, answer.detail
        );
        assert_eq!(
            answer.lasso.is_some(),
            expected == Verdict::Violated,
            "{name} {}: {:?}",
            answer.checker,
            answer.lasso
        );
    }
    assert!(!report.disagreement);
    let unsupported: Vec<_> = report
        .unsupported
        .iter()
        .map(|u| (u.checker, u.reason.as_str()))
        .collect();
    assert_eq!(
        unsupported,
        [
            (
                "reference",
                "the reference checker only checks state properties"
            ),
            (
                "sat",
                "the SAT lowering does not compile temporal properties"
            ),
        ]
    );
}

fn round_trip(model: &idealis_model::Model) -> idealis_model::Model {
    let ir = idealis_check::ir::to_ir(model).unwrap();
    let json = serde_json::to_string(&ir).unwrap();
    let (back, omitted) = idealis_check::ir::parse(&json).unwrap();
    assert!(omitted.is_empty());
    assert_eq!(idealis_check::ir::to_ir(&back).unwrap(), ir);
    back
}

const FLICKER: &str = "model Flicker {
var lit: one Bool
var latched: one Bool
init { lit = false latched = false }
behavior toggle() {
  guard { not latched }
  update { lit = if { lit } then false else true }
}
behavior latch() {
  guard { lit, not latched }
  update { latched = true }
}
eventually Lit with { weak toggle } { lit }
eventually always StaysLit expect violated with { weak toggle } { lit }
eventually always LatchesLit with { weak toggle strong latch } { lit }
eventually always WeakLatch expect violated with { weak toggle weak latch } { lit }
eventually always NoFairness expect violated with {} { lit }
scope steps = 4
}\n";

#[test]
fn eventually_always_requires_the_condition_to_hold_from_some_point_on() {
    let model = idealis_model::parse(FLICKER).unwrap();
    for model in [model.clone(), round_trip(&model)] {
        // `<>lit` holds: toggle turns the light on. `<>[]lit` does not:
        // toggle alone turns it off again forever.
        assert_temporal(&model, "Lit", Verdict::Holds);
        assert_temporal(&model, "StaysLit", Verdict::Violated);
        // latch is enabled whenever the light is on, which toggle keeps
        // repeating: strong fairness latches it, weak fairness does not.
        assert_temporal(&model, "LatchesLit", Verdict::Holds);
        assert_temporal(&model, "WeakLatch", Verdict::Violated);
        // Without fairness the behavior stutters in the initial state.
        assert_temporal(&model, "NoFairness", Verdict::Violated);
    }
}

#[test]
fn eventually_always_is_violated_by_a_run_that_stops_where_the_condition_is_false() {
    let model = idealis_model::parse(
        "model Halt {
         var lit: one Bool
         var done: one Bool
         init { lit = true done = false }
         behavior stop() {
           guard { not done }
           update { done = true lit = false }
         }
         eventually always StaysLit expect violated with { weak stop } { lit }
         eventually always StaysDone with { weak stop } { done }
         scope steps = 3\n}",
    )
    .unwrap();
    assert_temporal(&model, "StaysLit", Verdict::Violated);
    assert_temporal(&model, "StaysDone", Verdict::Holds);
}

#[test]
fn eventually_always_quantifies_over_parameters() {
    let model = idealis_model::parse(
        "model Settle {
         entity Client
         var done: set Client
         init { no done }
         behavior settle(c: Client) {
           guard { c not in done }
           update { done = done + c }
         }
         behavior reset(c: Client) {
           guard { c in done }
           update { done = done - c }
         }
         eventually always Settled(c: Client) expect violated with { weak settle } { c in done }
         scope Client = 2, steps = 3\n}",
    )
    .unwrap();
    // Reset takes a settled client out again, forever.
    assert_temporal(&model, "Settled", Verdict::Violated);
    let without_reset = idealis_model::parse(
        "model Settle {
         entity Client
         var done: set Client
         init { no done }
         behavior settle(c: Client) {
           guard { c not in done }
           update { done = done + c }
         }
         eventually always Settled(c: Client) with { weak settle } { c in done }
         eventually always Unfair(c: Client) expect violated with {} { c in done }
         scope Client = 2, steps = 3\n}",
    )
    .unwrap();
    assert_temporal(&without_reset, "Settled", Verdict::Holds);
    assert_temporal(&without_reset, "Unfair", Verdict::Violated);
}

#[test]
fn eventually_always_keeps_its_form_in_the_ir() {
    let model = idealis_model::parse(FLICKER).unwrap();
    let ir = serde_json::to_value(idealis_check::ir::to_ir(&model).unwrap()).unwrap();
    let temporal = ir["temporal"].as_array().unwrap();
    assert_eq!(temporal[0]["always"], serde_json::Value::Null);
    assert_eq!(temporal[1]["always"], true);
}

#[test]
fn eventually_always_witnesses_are_replayable_lassos() {
    let model = idealis_model::parse(FLICKER).unwrap();
    for witness in [
        idealis_check::conform::witness(&model, "StaysLit", 2_000).unwrap(),
        idealis_check::conform::rprob_witness(&model, "StaysLit", 2_000).unwrap(),
    ] {
        assert_eq!(witness["verdict"], "violated", "{witness}");
        let trace = &witness["trace"];
        let loop_start = trace["loopStart"].as_u64().unwrap() as usize;
        let commands = trace["commands"].as_array().unwrap();
        assert!(loop_start < commands.len(), "{witness}");
        // The loop repeats toggles, so the light goes off in every round.
        assert!(
            commands[loop_start..]
                .iter()
                .any(|command| command["kind"] == "toggle"),
            "{witness}"
        );
        assert!(
            commands.iter().all(|command| command["kind"] != "latch"),
            "{witness}"
        );
    }
}

/// `left` and `right` are each enabled only half the time while `toggle`
/// runs, but one of them always is until `done`. `flip` stays enabled after
/// `done` whenever `turn` is set.
const ALTERNATION: &str = "model Alternation {
var turn: one Bool
var done: one Bool
var hits: one Bool
init { turn = false done = false hits = false }
behavior toggle() { update { turn = if { turn } then false else true } }
behavior left() { guard { not turn, not done } update { done = true } }
behavior right() { guard { turn, not done } update { done = true } }
behavior flip() { guard { turn } update { hits = if { hits } then false else true } }
eventually WeakGroup with { weak toggle weak (left | right) } { done }
eventually WeakEach expect violated with { weak toggle weak left weak right } { done }
eventually WeakSingle expect violated with { weak toggle weak (left) } { done }
eventually StrongGroup expect violated with { weak toggle strong (left | flip) } { done }
eventually StrongEach with { weak toggle strong left strong flip } { done }
eventually always WeakGroupForever with { weak toggle weak (left | right) } { done }
eventually always WeakEachForever expect violated with { weak toggle weak left weak right } { done }
scope steps = 4
}\n";

#[test]
fn fairness_groups_differ_from_fairness_for_each_member() {
    let model = idealis_model::parse(ALTERNATION).unwrap();
    for model in [model.clone(), round_trip(&model)] {
        // WF(left \/ right): the group is enabled in every state before
        // done, so it must happen. WF(left) /\ WF(right): toggle forever
        // never keeps either enabled.
        assert_temporal(&model, "WeakGroup", Verdict::Holds);
        assert_temporal(&model, "WeakEach", Verdict::Violated);
        // A group of one is the plain form.
        assert_temporal(&model, "WeakSingle", Verdict::Violated);
        // SF(left \/ flip) is met by flip alone while left starves;
        // SF(left) /\ SF(flip) is not.
        assert_temporal(&model, "StrongGroup", Verdict::Violated);
        assert_temporal(&model, "StrongEach", Verdict::Holds);
        assert_temporal(&model, "WeakGroupForever", Verdict::Holds);
        assert_temporal(&model, "WeakEachForever", Verdict::Violated);
    }
}

#[test]
fn model_fairness_accepts_groups() {
    let source = ALTERNATION
        .replace(
            "eventually WeakGroup with { weak toggle weak (left | right) }",
            "fairness weak toggle\nfairness weak (left | right)\neventually WeakGroup",
        )
        .replace(
            "eventually always WeakGroupForever with { weak toggle weak (left | right) }",
            "eventually always WeakGroupForever",
        );
    let model = idealis_model::parse(&source).unwrap();
    assert_eq!(model.fairness.len(), 2);
    assert_temporal(&model, "WeakGroup", Verdict::Holds);
    assert_temporal(&model, "WeakGroupForever", Verdict::Holds);
}

#[test]
fn fairness_group_witnesses_satisfy_the_group() {
    let model = idealis_model::parse(ALTERNATION).unwrap();
    for witness in [
        idealis_check::conform::witness(&model, "StrongGroup", 2_000).unwrap(),
        idealis_check::conform::rprob_witness(&model, "StrongGroup", 2_000).unwrap(),
    ] {
        assert_eq!(witness["verdict"], "violated", "{witness}");
        let trace = &witness["trace"];
        let loop_start = trace["loopStart"].as_u64().unwrap() as usize;
        let cycle = &trace["commands"].as_array().unwrap()[loop_start..];
        // The group is taken in the loop through flip; left never is.
        assert!(cycle.iter().any(|c| c["kind"] == "flip"), "{witness}");
        assert!(cycle.iter().all(|c| c["kind"] != "left"), "{witness}");
    }
}

#[test]
fn fairness_groups_reject_repeats_and_per_argument_members() {
    let model = |fairness: &str| {
        idealis_model::parse(&format!(
            "model Groups {{
             entity Worker
             var done: one Bool
             init {{ done = false }}
             behavior a(w: Worker) {{ update {{ done = true }} }}
             behavior b() {{ update {{ done = true }} }}
             eventually Done with {{ {fairness} }} {{ done }}
             scope Worker = 1\n}}"
        ))
        .map(|_| ())
        .map_err(|error| error.to_string())
    };
    assert!(model("weak (a | b)").is_ok());
    assert!(model("strong (a | b)").is_ok());
    // A group and one of its members alone are different assumptions.
    assert!(model("weak a weak (a | b)").is_ok());
    for (fairness, message) in [
        ("weak (a | a)", "duplicate fairness for a"),
        (
            "weak (a | b) strong (b | a)",
            "duplicate fairness for (b | a)",
        ),
        ("weak a weak (a)", "duplicate fairness for a"),
        ("weak (a | c)", "fairness refers to unknown action c"),
        (
            "weak (a(*) | b)",
            "a fairness group cannot use (*): write weak a(*) on its own",
        ),
        ("weak ()", "expected a name"),
    ] {
        let error = model(fairness).unwrap_err();
        assert!(error.contains(message), "{fairness}: {error}");
    }
}

#[test]
fn a_property_may_still_be_named_always() {
    let model = idealis_model::parse(
        "model Named {
         var done: one Bool
         init { done = false }
         behavior finish() { update { done = true } }
         eventually always with { weak finish } { done }
         scope steps = 2\n}",
    )
    .unwrap();
    assert_eq!(model.temporal[0].name, "always");
    assert!(!model.temporal[0].always);
}
