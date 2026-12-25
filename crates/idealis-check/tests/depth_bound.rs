// `scope steps = N` as a depth bound for the reference, explicit and rprob
// checkers (issue #246). A bounded negative answer needs every state within
// the bound to stay in the integer scope; a search that finishes stays
// complete, and a witness beyond the bound is still reported. The bound
// counts transitions (issue #284).
use idealis_check::{Answer, Budget, Coverage, Diagnostic, Selection, Verdict};

const FINITE: [&str; 3] = ["reference", "explicit", "rprob"];

fn counter(int: &str, steps: Option<usize>, extra: &str) -> idealis_model::Model {
    let scope = match steps {
        Some(steps) => format!("scope Int = {int}, steps = {steps}"),
        None => format!("scope Int = {int}"),
    };
    let source = format!(
        "model counter {{\n\
         var n: one Nat\n\
         init {{ n = 0 }}\n\
         behavior inc() {{ update {{ n = n + 1 }} }}\n\
         invariant NonNeg {{ n >= 0 }}\n\
         invariant BelowThree {{ n < 3 }}\n\
         reachable Negative {{ n < 0 }}\n\
         reachable Two {{ n = 2 }}\n\
         transition Grows {{ after(n) = before(n) + 1 }}\n\
         {extra}\n\
         {scope}\n}}\n"
    );
    idealis_model::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn ask(model: &idealis_model::Model, question: &str, checker: &str, budget: Budget) -> Answer {
    let report = idealis_check::check(model, question, &Selection::Named(checker.into()), budget)
        .unwrap_or_else(|error| panic!("{checker} {question}: {error}"));
    assert!(!report.disagreement, "{report:?}");
    report.answers.into_iter().next().unwrap()
}

fn verdict(answer: &Answer) -> (Verdict, Coverage) {
    (answer.verdict.clone(), answer.coverage)
}

#[test]
fn an_invariant_holds_within_the_bound_when_the_scope_covers_it() {
    // The issue's model: n reaches 3 only at depth 3, beyond `steps = 2`.
    let model = counter("0..2", Some(2), "");
    let bounded = Coverage::Bounded { steps: 2 };
    for checker in FINITE {
        for (question, expected) in [
            ("NonNeg", Verdict::Holds),
            ("BelowThree", Verdict::Holds),
            ("Grows", Verdict::Holds),
            ("Negative", Verdict::Unreachable),
            ("Declarations", Verdict::Holds),
        ] {
            let answer = ask(&model, question, checker, Budget::default());
            assert_eq!(
                verdict(&answer),
                (expected, bounded),
                "{checker} {question}: {answer:?}"
            );
            assert!(!answer.definite(), "{checker} {question}: {answer:?}");
            assert!(answer.diagnostics.is_empty(), "{answer:?}");
        }
        let two = ask(&model, "Two", checker, Budget::default());
        assert_eq!(two.verdict, Verdict::Reachable, "{checker}: {two:?}");
        assert_eq!(two.depth, Some(2), "{checker}: {two:?}");
    }
}

#[test]
fn leaving_the_scope_within_the_bound_stays_unknown() {
    let model = counter("0..2", Some(3), "");
    for checker in FINITE {
        for question in ["NonNeg", "Grows", "Negative"] {
            let answer = ask(&model, question, checker, Budget::default());
            assert_eq!(
                answer.verdict,
                Verdict::Unknown,
                "{checker} {question}: {answer:?}"
            );
            assert_eq!(answer.coverage, Coverage::Complete, "{answer:?}");
            assert!(
                answer
                    .diagnostics
                    .iter()
                    .any(|d| matches!(d, Diagnostic::ScopeExit { .. })),
                "{checker} {question}: {answer:?}"
            );
        }
    }
}

#[test]
fn without_steps_the_answer_stays_unknown() {
    let model = counter("0..2", None, "");
    for checker in FINITE {
        let answer = ask(&model, "NonNeg", checker, Budget::default());
        assert_eq!(
            verdict(&answer),
            (Verdict::Unknown, Coverage::Complete),
            "{checker}: {answer:?}"
        );
    }
}

#[test]
fn a_witness_beyond_the_bound_is_still_reported() {
    // BelowThree breaks at depth 3, outside `steps = 2`, but inside the
    // scope: the unbounded search finds it first.
    let model = counter("0..5", Some(2), "");
    for checker in FINITE {
        let answer = ask(&model, "BelowThree", checker, Budget::default());
        assert_eq!(
            verdict(&answer),
            (Verdict::Violated, Coverage::Complete),
            "{checker}: {answer:?}"
        );
        assert_eq!(answer.depth, Some(3), "{checker}: {answer:?}");
        assert!(answer.definite());
    }
}

#[test]
fn a_search_that_finishes_before_the_bound_stays_complete() {
    let source = "model counter {\n\
                  var n: one Nat\n\
                  init { n = 0 }\n\
                  behavior inc() { guard { n < 2 } update { n = n + 1 } }\n\
                  invariant Small { n <= 2 }\n\
                  reachable Five { n = 5 }\n\
                  scope Int = 0..5, steps = 2\n}\n";
    let model = idealis_model::parse(source).unwrap();
    for checker in FINITE {
        for (question, expected) in [("Small", Verdict::Holds), ("Five", Verdict::Unreachable)] {
            let answer = ask(&model, question, checker, Budget::default());
            assert_eq!(
                verdict(&answer),
                (expected, Coverage::Complete),
                "{checker} {question}: {answer:?}"
            );
        }
    }
}

#[test]
fn a_search_cut_by_the_budget_is_bounded_when_the_bound_fits_the_budget() {
    let model = counter("0..60", Some(3), "");
    let budget = Budget {
        states: 20,
        ..Budget::default()
    };
    for checker in FINITE {
        let answer = ask(&model, "NonNeg", checker, budget);
        assert_eq!(
            verdict(&answer),
            (Verdict::Holds, Coverage::Bounded { steps: 3 }),
            "{checker}: {answer:?}"
        );
    }
    let tight = Budget {
        states: 2,
        ..Budget::default()
    };
    for checker in FINITE {
        let answer = ask(&model, "NonNeg", checker, tight);
        assert_eq!(answer.verdict, Verdict::Unknown, "{checker}: {answer:?}");
    }
}

#[test]
fn a_temporal_property_gets_no_bounded_answer() {
    let model = counter(
        "0..2",
        Some(3),
        "fairness weak inc\neventually Large { n >= 2 }",
    );
    for checker in ["explicit", "rprob"] {
        let report = idealis_check::check(
            &model,
            "Large",
            &Selection::Named(checker.into()),
            Budget::default(),
        );
        let report = report.unwrap_or_else(|error| panic!("{checker}: {error}"));
        let answer = &report.answers[0];
        assert_eq!(
            verdict(answer),
            (Verdict::Unknown, Coverage::Complete),
            "{checker}: {answer:?}"
        );
        assert!(
            answer
                .diagnostics
                .iter()
                .any(|d| matches!(d, Diagnostic::ScopeExit { depth: Some(3) })),
            "{checker}: {answer:?}"
        );
    }
}

fn marking(steps: usize) -> idealis_model::Model {
    // `mark` breaks `lone` at depth 3, once n reaches 2.
    let source = format!(
        "model marking {{\n\
         enum Item = I1\n\
         enum Label = Red | Blue\n\
         var n: one Nat\n\
         var tag: Item -> lone Label\n\
         init {{ n = 0 and tag = I1 -> Blue }}\n\
         behavior inc() {{ guard {{ n < 5 }} update {{ n = n + 1 }} }}\n\
         behavior mark() {{ guard {{ n >= 2 }} update {{ tag = tag + I1 -> Red }} }}\n\
         invariant NonNeg {{ n >= 0 }}\n\
         scope Int = 0..5, steps = {steps}\n}}\n"
    );
    idealis_model::parse(&source).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

#[test]
fn a_broken_declaration_counts_only_within_the_bound() {
    for checker in FINITE {
        let beyond = ask(&marking(2), "NonNeg", checker, Budget::default());
        assert_eq!(
            verdict(&beyond),
            (Verdict::Holds, Coverage::Bounded { steps: 2 }),
            "{checker}: {beyond:?}"
        );
        let within = ask(&marking(3), "NonNeg", checker, Budget::default());
        assert_eq!(
            verdict(&within),
            (Verdict::Unknown, Coverage::Complete),
            "{checker}: {within:?}"
        );
        assert!(
            within
                .diagnostics
                .iter()
                .any(|d| matches!(d, Diagnostic::DeclarationViolation { .. })),
            "{checker}: {within:?}"
        );
    }
}

struct Fallback(Coverage);

impl idealis_check::Checker for Fallback {
    fn name(&self) -> &'static str {
        "fallback"
    }
    fn supports(
        &self,
        _: &idealis_model::Model,
        _: &idealis_check::Question,
    ) -> idealis_check::Support {
        idealis_check::Support::Yes(Coverage::Complete)
    }
    fn answer(
        &self,
        _: &idealis_model::Model,
        question: &idealis_check::Question,
        _: Budget,
    ) -> Answer {
        Answer {
            question: question.name.clone(),
            checker: "fallback",
            verdict: Verdict::Holds,
            coverage: self.0,
            depth: None,
            args: serde_json::Map::new(),
            lacking: Vec::new(),
            detail: None,
            diagnostics: Vec::new(),
            lasso: None,
            trace: None,
        }
    }
}

#[test]
fn a_complete_checker_may_fall_back_only_to_the_models_own_bound() {
    let ask = |model: &idealis_model::Model, coverage| {
        let checker = Fallback(coverage);
        let report = idealis_check::check_with(
            model,
            "NonNeg",
            &Selection::All,
            Budget::default(),
            &[&checker],
        )
        .unwrap();
        report.answers[0].verdict.clone()
    };
    let model = counter("0..2", Some(3), "");
    assert_eq!(ask(&model, Coverage::Bounded { steps: 3 }), Verdict::Holds);
    assert_eq!(ask(&model, Coverage::Bounded { steps: 2 }), Verdict::Error);
    assert_eq!(ask(&model, Coverage::Bounded { steps: 4 }), Verdict::Error);
    let unbounded = counter("0..2", None, "");
    assert_eq!(
        ask(&unbounded, Coverage::Bounded { steps: 3 }),
        Verdict::Error
    );
}
