// `scope steps = k` bounds the traces of every checker to k transitions
// (issue #284). A violation or a goal at depth k lies inside the bound, and
// one at depth k + 1 lies outside it.
use idealis_check::{Answer, Budget, Coverage, Selection, Verdict};

fn growing(steps: usize, checks: &str) -> idealis_model::Model {
    let source = format!(
        "model C {{\n\
         entity W\n\
         var done: set W\n\
         init {{ no done }}\n\
         behavior go(w: W) {{ guard {{ w not in done }} update {{ done = done + w }} }}\n\
         {checks}\n\
         scope W = 4, steps = {steps}\n}}\n"
    );
    idealis_model::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn ask(model: &idealis_model::Model, question: &str, checker: &str) -> Answer {
    let report = idealis_check::check(
        model,
        question,
        &Selection::Named(checker.into()),
        Budget::default(),
    )
    .unwrap_or_else(|error| panic!("{checker} {question}: {error}"));
    report.answers.into_iter().next().unwrap()
}

fn sat(model: &idealis_model::Model, question: &str) -> (Verdict, Coverage) {
    let answer = ask(model, question, "sat");
    (answer.verdict, answer.coverage)
}

#[test]
fn sat_finds_an_invariant_violation_at_the_bound() {
    for k in 1..=3 {
        let model = growing(
            k,
            &format!(
                "invariant AtBound {{ #done < {k} }}\ninvariant Beyond {{ #done < {} }}",
                k + 1
            ),
        );
        let bounded = Coverage::Bounded { steps: k };
        assert_eq!(
            sat(&model, "AtBound"),
            (Verdict::Violated, bounded),
            "k = {k}"
        );
        assert_eq!(sat(&model, "Beyond"), (Verdict::Holds, bounded), "k = {k}");
        // The reference evaluator puts the violation at depth k.
        let reference = ask(&model, "AtBound", "reference");
        assert_eq!(reference.verdict, Verdict::Violated, "k = {k}");
        assert_eq!(reference.depth, Some(k), "k = {k}");
    }
}

#[test]
fn sat_reaches_a_goal_at_the_bound() {
    for k in 1..=3 {
        let model = growing(
            k,
            &format!(
                "reachable AtBound {{ #done = {k} }}\nreachable Beyond {{ #done = {} }}",
                k + 1
            ),
        );
        let bounded = Coverage::Bounded { steps: k };
        assert_eq!(
            sat(&model, "AtBound"),
            (Verdict::Reachable, bounded),
            "k = {k}"
        );
        assert_eq!(
            sat(&model, "Beyond"),
            (Verdict::Unreachable, bounded),
            "k = {k}"
        );
    }
}

#[test]
fn sat_checks_the_transition_into_the_bound() {
    for k in 1..=3 {
        let model = growing(
            k,
            &format!(
                "transition AtBound {{ #after(done) < {k} }}\ntransition Beyond {{ #after(done) < {} }}",
                k + 1
            ),
        );
        let bounded = Coverage::Bounded { steps: k };
        assert_eq!(
            sat(&model, "AtBound"),
            (Verdict::Violated, bounded),
            "k = {k}"
        );
        assert_eq!(sat(&model, "Beyond"), (Verdict::Holds, bounded), "k = {k}");
    }
}

/// The Alloy counterexample is a trace of k + 1 states, one `go` per
/// transition, as in the reference evaluator's witness.
#[test]
fn the_sat_counterexample_has_k_transitions() {
    for k in 1..=3 {
        let model = growing(k, &format!("invariant AtBound {{ #done < {k} }}"));
        let alloy = ralloy::Model::parse(&idealis_model::to_alloy(&model)).unwrap();
        let label = idealis_model::alloy_label("AtBound");
        let index = alloy
            .commands()
            .iter()
            .position(|command| command.label == label)
            .unwrap();
        let analysis = alloy.analyze(index, 50_000_000).unwrap();
        assert_eq!(analysis.status, ralloy::Status::Counterexample, "k = {k}");
        let instance = analysis.instance.expect("a counterexample");
        assert_eq!(instance.trace.len(), k + 1, "k = {k}: {instance:?}");
        // Re-evaluated, the trace keeps the facts and breaks the assertion.
        let checked = alloy.check_instance(index, &instance, 50_000_000).unwrap();
        assert_eq!(checked.status, ralloy::CheckStatus::Mismatch, "k = {k}");
        // `done` grows by one W per transition up to the violation at k.
        let sizes: Vec<usize> = instance
            .trace
            .iter()
            .map(|state| state.get("r_done").map_or(0, Vec::len))
            .collect();
        assert_eq!(sizes, (0..=k).collect::<Vec<_>>(), "k = {k}: {instance:?}");
    }
}

/// Every checker that reads `steps` bounds a negative answer to k
/// transitions: a counter that leaves `Int = 0..k` at depth k + 1 holds
/// within `steps = k`, and is unknown with `steps = k + 1`.
#[test]
fn the_finite_checkers_bound_k_transitions() {
    for k in 1..=3 {
        let model = |steps: usize| {
            let source = format!(
                "model counter {{\n\
                 var n: one Nat\n\
                 init {{ n = 0 }}\n\
                 behavior inc() {{ update {{ n = n + 1 }} }}\n\
                 invariant NonNeg {{ n >= 0 }}\n\
                 scope Int = 0..{k}, steps = {steps}\n}}\n"
            );
            idealis_model::parse(&source).unwrap()
        };
        for checker in ["reference", "explicit", "rprob"] {
            let within = ask(&model(k), "NonNeg", checker);
            assert_eq!(
                (within.verdict.clone(), within.coverage),
                (Verdict::Holds, Coverage::Bounded { steps: k }),
                "{checker} k = {k}: {within:?}"
            );
            let beyond = ask(&model(k + 1), "NonNeg", checker);
            assert_eq!(
                beyond.verdict,
                Verdict::Unknown,
                "{checker} k = {k}: {beyond:?}"
            );
        }
    }
}

/// Alloy takes at most 32 states, so `steps` reaches 31 transitions.
#[test]
fn sat_accepts_at_most_31_steps() {
    let model = growing(31, "invariant Small { #done < 5 }");
    idealis_model::alloy_supports(&model).unwrap();
    ralloy::Model::parse(&idealis_model::to_alloy(&model)).unwrap();
    let model = growing(32, "invariant Small { #done < 5 }");
    assert_eq!(
        idealis_model::alloy_supports(&model).unwrap_err(),
        "Alloy steps must be in 1..=31"
    );
}

/// A deadlock at depth k, the bound itself, is answered only by a complete
/// search: SAT declines deadlock properties, and no checker answers one
/// within `steps`, since the last level's behaviors are not examined.
#[test]
fn a_deadlock_at_the_bound_gets_no_bounded_answer() {
    for k in 1..=3 {
        let source = format!(
            "model C {{\n\
             entity W\n\
             var done: set W\n\
             init {{ no done }}\n\
             behavior go(w: W) {{ guard {{ w not in done }} update {{ done = done + w }} }}\n\
             deadlock Stuck\n\
             scope W = {k}, steps = {k}\n}}\n"
        );
        let model = idealis_model::parse(&source).unwrap();
        for checker in ["reference", "explicit", "rprob"] {
            let answer = ask(&model, "Stuck", checker);
            assert_eq!(
                (answer.verdict.clone(), answer.coverage, answer.depth),
                (Verdict::Violated, Coverage::Complete, Some(k)),
                "{checker} k = {k}: {answer:?}"
            );
        }
        let declined = idealis_check::check(
            &model,
            "Stuck",
            &Selection::Named("sat".into()),
            Budget::default(),
        );
        assert!(
            matches!(&declined, Err(error) if format!("{error:?}").contains("deadlock")),
            "k = {k}: {declined:?}"
        );
    }
}

/// An Alloy trace is a lasso: its last state is followed by the state the
/// loop goes back to. That step is not one of the `steps` transitions, so a
/// transition broken only there lies beyond the bound (review of #302).
#[test]
fn sat_does_not_check_the_step_that_closes_the_lasso() {
    let wrap = |steps: usize| {
        let source = format!(
            "model Wrap {{\n\
             enum K = A | B | C\n\
             var cur: one K\n\
             init {{ cur = A }}\n\
             behavior next() {{ update {{ cur = if {{ cur = A }} then B else if {{ cur = B }} then C else A }} }}\n\
             transition NoWrap {{ not (before(cur) = C and after(cur) = A) }}\n\
             scope steps = {steps}\n}}\n"
        );
        idealis_model::parse(&source).unwrap()
    };
    let back = |steps: usize| {
        let source = format!(
            "model Wrap2 {{\n\
             enum K = A | B | C | D\n\
             var cur: one K\n\
             init {{ cur = A }}\n\
             behavior step(k: K) {{ guard {{ k != cur }} update {{ cur = k }} }}\n\
             transition NeverBackToA on step {{ k != A }}\n\
             scope steps = {steps}\n}}\n"
        );
        idealis_model::parse(&source).unwrap()
    };
    // The first wrap is the third transition; the first return to A the
    // second.
    type Build<'a> = &'a dyn Fn(usize) -> idealis_model::Model;
    let models: [(Build, &str, usize); 2] = [(&wrap, "NoWrap", 3), (&back, "NeverBackToA", 2)];
    for (model, question, depth) in models {
        let within = ask(&model(depth - 1), question, "sat");
        assert_eq!(
            (within.verdict.clone(), within.coverage),
            (Verdict::Holds, Coverage::Bounded { steps: depth - 1 }),
            "{question}: {within:?}"
        );
        let at = ask(&model(depth), question, "sat");
        assert_eq!(
            (at.verdict.clone(), at.coverage, at.depth),
            (
                Verdict::Violated,
                Coverage::Bounded { steps: depth },
                Some(depth)
            ),
            "{question}: {at:?}"
        );
    }
}
