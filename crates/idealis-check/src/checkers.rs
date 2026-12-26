//! The registered checkers: reference, TLA+ explicit, Alloy SAT, and rprob.
use crate::{
    Answer, Budget, Checker, Coverage, Diagnostic, Kind, Question, Support, Trace, Verdict,
};
use idealis_model::reference::Trapped;

pub(crate) fn answer(
    checker: &'static str,
    question: &Question,
    coverage: Coverage,
    verdict: Verdict,
) -> Answer {
    Answer {
        question: question.name.clone(),
        checker,
        verdict,
        coverage,
        depth: None,
        args: serde_json::Map::new(),
        lacking: Vec::new(),
        detail: None,
        diagnostics: Vec::new(),
        lasso: None,
        trace: None,
    }
}

/// The source of truth: exhaustive over configurations and states, when
/// every relation's values can be enumerated.
pub struct Reference;

impl Checker for Reference {
    fn name(&self) -> &'static str {
        "reference"
    }
    fn supports(&self, model: &idealis_model::Model, question: &Question) -> Support {
        if let Some(reason) = unscoped(model) {
            return Support::No(reason);
        }
        if question.kind == Kind::Temporal {
            return Support::No("the reference checker only checks state properties".into());
        }
        match idealis_model::reference::enumerable(model) {
            Ok(()) => Support::Yes(Coverage::Complete),
            Err(reason) => Support::No(reason),
        }
    }
    fn answer(&self, model: &idealis_model::Model, question: &Question, budget: Budget) -> Answer {
        use idealis_model::reference::{SearchBudget, analyze_actions_with_budget};
        let budget = SearchBudget::for_states(budget.states);
        let report = analyze_actions_with_budget(model, budget);
        within_steps(
            model,
            question,
            finite_answer(self.name(), model, question, report),
            |steps| {
                let report = idealis_model::reference::analyze_actions_within(model, budget, steps);
                finite_answer(self.name(), model, question, report)
            },
        )
    }
}

/// The model's depth bound for a state or transition question (issue #246).
/// Temporal properties need whole runs, so a prefix answers nothing for them.
/// Nor does it for a deadlock property: the states of the last level are not
/// searched for enabled steps. A path beyond the prefix may lead to the
/// condition of an `always reachable` property.
fn depth_bound(model: &idealis_model::Model, question: &Question) -> Option<usize> {
    model.scope.steps.filter(|_| question.kind.is_bounded())
}

/// An unknown answer from a complete search, answered again within the
/// model's `steps` when it has them (issue #246). `bounded` searches the
/// traces of at most `steps` transitions (issue #284); only its definite
/// verdicts are used, with bounded coverage, so a scope exit, a broken declaration or a budget
/// stop within the bound keeps the original answer and its diagnostics.
fn within_steps(
    model: &idealis_model::Model,
    question: &Question,
    answer: Answer,
    bounded: impl FnOnce(usize) -> Answer,
) -> Answer {
    let Some(steps) = depth_bound(model, question) else {
        return answer;
    };
    if answer.verdict != Verdict::Unknown {
        return answer;
    }
    let within = bounded(steps);
    match within.verdict {
        Verdict::Holds | Verdict::Unreachable | Verdict::Violated | Verdict::Reachable => Answer {
            coverage: Coverage::Bounded { steps },
            ..within
        },
        _ => answer,
    }
}

/// How far a violated `always reachable` property (#441) reaches beyond the
/// first state its trace ends in, and which values of its parameters (#443)
/// it is about. There may be more of them when only a `part` was judged.
fn trapped_states(
    model: &idealis_model::Model,
    question: &Question,
    found: &Trapped,
    part: bool,
) -> String {
    let nearest = found.nearest();
    let states = nearest.states;
    let have = |count: usize| if count == 1 { "has" } else { "have" };
    let check = (model.checks.iter()).find(|check| check.name == question.name);
    let but = if check.is_some_and(|check| check.unless.is_some()) {
        ", not counting those `unless` leaves out"
    } else {
        ""
    };
    let lacks = format!(
        "{states} of the states found {} no path to the condition{but}",
        have(states)
    );
    if nearest.args.is_empty() {
        return lacks;
    }
    let shown = |(name, value): &(String, idealis_model::reference::Data)| {
        let name = model.written_parameter(&question.name, name);
        (name.to_owned(), crate::explain::render(value))
    };
    let shown: Vec<_> = nearest.args.iter().map(shown).collect();
    let values: Vec<_> = (shown.iter())
        .map(|(name, value)| format!("{name} = {value}"))
        .collect();
    let names: Vec<_> = shown.iter().map(|(name, _)| name.as_str()).collect();
    let names = match names.as_slice() {
        [name] => (*name).to_owned(),
        names => format!("({})", names.join(", ")),
    };
    format!(
        "with {}, {lacks}; {}{} of the {} values of {names} {} such a state",
        values.join(", "),
        if part { "at least " } else { "" },
        found.values,
        found.asked,
        have(found.values)
    )
}

/// The answer with what a violated `always reachable` property was found to
/// lack.
fn with_trapped(
    mut answer: Answer,
    model: &idealis_model::Model,
    question: &Question,
    found: Option<&Trapped>,
    part: bool,
) -> Answer {
    let Some(found) = found else {
        return answer;
    };
    answer.detail = Some(trapped_states(model, question, found, part));
    if found.nearest().args.is_empty() {
        return answer;
    }
    answer.lacking = (found.lacking.iter())
        .map(|value| crate::Lacking {
            args: crate::conform::arguments(model, &question.name, &value.args).collect(),
            depth: value.depth,
            states: value.states,
        })
        .collect();
    answer.args = answer.lacking[0].args.clone();
    answer
}

fn finite_answer(
    checker: &'static str,
    model: &idealis_model::Model,
    question: &Question,
    report: idealis_model::reference::Report,
) -> Answer {
    use idealis_model::reference::Outcome;
    let outcome = if question.name == idealis_model::DECLARATIONS {
        report.declarations
    } else {
        report
            .verdicts
            .iter()
            .find(|verdict| verdict.check == question.name)
            .expect("a question of the model")
            .outcome
    };
    // An evaluation error of the question's formula, or of a step the
    // search took, leaves no verdict but a witness found before it (#320).
    let failure = report.errors.get(&question.name).or(match &report.stop {
        Some(idealis_model::reference::StopReason::Evaluation { message }) => Some(message),
        _ => None,
    });
    if let Some(message) = failure
        && !matches!(
            outcome,
            Outcome::Violated { .. } | Outcome::Reachable { .. }
        )
    {
        return Answer {
            detail: Some(message.clone()),
            diagnostics: vec![Diagnostic::EvaluationError {
                message: message.clone(),
            }],
            ..answer(checker, question, Coverage::None, Verdict::Error)
        };
    }
    let (mut verdict, depth) = match outcome {
        Outcome::Empty => (Verdict::Empty, None),
        Outcome::Holds => (Verdict::Holds, None),
        Outcome::Violated { depth } => (Verdict::Violated, Some(depth)),
        Outcome::Reachable { depth } => (Verdict::Reachable, Some(depth)),
        Outcome::Unreachable => (Verdict::Unreachable, None),
        Outcome::Unknown => (Verdict::Unknown, None),
    };
    // Too many values to judge stop the answers of their own question alone.
    let part = report.unjudged.contains(&question.name);
    let too_many = part.then_some(idealis_model::reference::StopReason::ArgumentBudget);
    let mut diagnostics = if verdict == Verdict::Unknown {
        let stop = report.stop.as_ref().or(too_many.as_ref());
        crate::reference_diagnostics(report.scope, stop)
    } else if part && verdict == Verdict::Violated {
        vec![Diagnostic::budget("arguments")]
    } else {
        Vec::new()
    };
    // A step that breaks a declared multiplicity is neither explored nor
    // checked by transition properties, so every other answer says so, and
    // a negative answer does not cover the states after it (plan 0150).
    if let Outcome::Violated { depth } = report.declarations
        && !is_declared_check(&question.name)
    {
        if matches!(verdict, Verdict::Holds | Verdict::Unreachable) {
            verdict = Verdict::Unknown;
        }
        diagnostics.push(crate::Diagnostic::DeclarationViolation { depth: Some(depth) });
    }
    let answer = Answer {
        depth,
        diagnostics,
        ..answer(checker, question, Coverage::Complete, verdict)
    };
    let trapped = report.trapped.get(&question.name);
    with_trapped(answer, model, question, trapped, part)
}

/// The built-in questions about declarations and the scope, which a broken
/// declaration does not make unknown.
fn is_declared_check(name: &str) -> bool {
    name == idealis_model::DECLARATIONS || name == idealis_model::SCOPE
}

/// The rprob finite state explorer and its temporal graph search.
pub struct Rprob;

impl Checker for Rprob {
    fn name(&self) -> &'static str {
        "rprob"
    }

    fn supports(&self, model: &idealis_model::Model, question: &Question) -> Support {
        if let Some(reason) = unscoped(model) {
            return Support::No(reason);
        }
        match match question.kind {
            Kind::Temporal => rprob::temporal_support(model, &question.name),
            Kind::AlwaysReachable => rprob::always_reachable_support(model, &question.name),
            _ => rprob::safety_support(model),
        } {
            Ok(()) => Support::Yes(Coverage::Complete),
            Err(error) => Support::No(error.to_string()),
        }
    }

    fn answer(&self, model: &idealis_model::Model, question: &Question, budget: Budget) -> Answer {
        let result =
            if question.kind == Kind::Temporal {
                crate::conform::rprob_temporal_answer(model, question, budget)
            } else if question.kind == Kind::AlwaysReachable {
                rprob::always_reachable(model, &question.name, budget.states)
                    .map(|report| finite_answer(self.name(), model, question, report))
                    .map_err(|error| error.to_string())
            } else {
                rprob::analyze_safety(model, budget.states)
                    .map(|analysis| {
                        let full = finite_answer(self.name(), model, question, analysis.report);
                        within_steps(model, question, full, |steps| {
                            match rprob::analyze_safety_within(model, budget.states, steps) {
                                Ok(analysis) => {
                                    finite_answer(self.name(), model, question, analysis.report)
                                }
                                Err(error) => Answer {
                                    detail: Some(error.to_string()),
                                    ..answer(self.name(), question, Coverage::None, Verdict::Error)
                                },
                            }
                        })
                    })
                    .map_err(|error| error.to_string())
            };
        result.unwrap_or_else(|detail| Answer {
            detail: Some(detail),
            ..answer(self.name(), question, Coverage::None, Verdict::Error)
        })
    }
}

/// rtlc's error for a `CHOOSE` whose domain has no element that satisfies
/// its predicate, the same as tla-ts `createNoChoiceError`.
const TLC_EMPTY_CHOOSE: &str = "CHOOSE: no element of the domain satisfied the predicate";

/// rtlc's explicit-state search over the TLA+ lowering.
pub struct Explicit;

impl Checker for Explicit {
    fn name(&self) -> &'static str {
        "explicit"
    }
    fn supports(&self, model: &idealis_model::Model, question: &Question) -> Support {
        if let Some(reason) = unscoped(model) {
            return Support::No(reason);
        }
        match idealis_model::tla_supports(model)
            .and_then(|()| idealis_model::tla_goal_supports(model, &question.name))
        {
            Ok(()) => Support::Yes(Coverage::Complete),
            Err(reason) => Support::No(reason),
        }
    }
    fn answer(&self, model: &idealis_model::Model, question: &Question, budget: Budget) -> Answer {
        self.answer_lowered(model, question, budget, || {
            if question.kind == Kind::AlwaysReachable {
                idealis_model::to_tla_goal(model, &question.name).map(Lowered::from)
            } else {
                idealis_model::to_tla(model, &question.name).map(Lowered::from)
            }
        })
    }
}

/// A question as a TLA+ module and its configuration.
pub(crate) struct Lowered {
    source: String,
    config: String,
    /// For an `always reachable` property: the goals among the module's
    /// invariants, and the values of the parameters each is about.
    goals: Vec<idealis_core::Goal>,
    asked: Vec<Vec<(String, idealis_model::reference::Data)>>,
}

impl From<(String, String)> for Lowered {
    fn from((source, config): (String, String)) -> Self {
        Self {
            source,
            config,
            goals: Vec::new(),
            asked: Vec::new(),
        }
    }
}

impl From<idealis_model::GoalTla> for Lowered {
    fn from(lowered: idealis_model::GoalTla) -> Self {
        let goals = (0..lowered.asked.len()).map(|number| {
            if lowered.leaves_out {
                idealis_core::Goal {
                    condition: 2 * number,
                    unless: Some(2 * number + 1),
                }
            } else {
                idealis_core::Goal {
                    condition: number,
                    unless: None,
                }
            }
        });
        Self {
            source: lowered.source,
            config: lowered.config,
            goals: goals.collect(),
            asked: lowered.asked,
        }
    }
}

impl Explicit {
    pub(crate) fn answer_lowered(
        &self,
        model: &idealis_model::Model,
        question: &Question,
        budget: Budget,
        lower: impl FnOnce() -> Result<Lowered, idealis_model::Error>,
    ) -> Answer {
        let (answer, clean) = self.search_lowered(model, question, budget, None, lower);
        // An unknown answer whose search examined every state within the
        // model's `steps` is a bounded negative answer (issue #246).
        match depth_bound(model, question) {
            Some(steps) if answer.verdict == Verdict::Unknown && clean > steps => Answer {
                verdict: if question.kind == Kind::Reachable {
                    Verdict::Unreachable
                } else {
                    Verdict::Holds
                },
                coverage: Coverage::Bounded { steps },
                detail: None,
                diagnostics: Vec::new(),
                ..answer
            },
            _ => answer,
        }
    }

    /// One of the built-in checks, `Scope` or `Declarations`, over every
    /// reachable state or within `steps`. Its answer depends on the model,
    /// not on the question that needs it, so it is kept for the next
    /// question of the same model: a run asks every property of every
    /// config, and each negative answer needs both checks.
    fn search_check(
        &self,
        model: &idealis_model::Model,
        name: &str,
        budget: Budget,
        steps: Option<usize>,
    ) -> (Answer, usize) {
        let question = Question {
            name: name.to_owned(),
            kind: Kind::Invariant,
        };
        let lowered = match idealis_model::to_tla(model, name) {
            Ok(lowered) => lowered,
            Err(error) => {
                return self.search_lowered(model, &question, budget, steps, || Err(error));
            }
        };
        let key = (lowered.clone(), steps, budget.states, budget.work);
        if let Some(found) = BUILT_IN_CHECKS.with(|cache| cache.borrow().get(&key).cloned()) {
            return found;
        }
        let found = self.search_lowered(model, &question, budget, steps, || Ok(lowered.into()));
        BUILT_IN_CHECKS.with(|cache| {
            let mut cache = cache.borrow_mut();
            // The key holds the whole lowered module: keep a few models only.
            if cache.len() >= BUILT_IN_CHECKS_KEPT {
                cache.clear();
            }
            cache.insert(key, found.clone());
        });
        found
    }

    /// The answer of a search over every reachable state, and how many
    /// levels of its breadth-first order, counted in states from the initial
    /// one, it examined with no violation of the question, no scope exit and
    /// no broken declaration (issue #246). The search is sequential, so when
    /// it stops at a budget after reaching depth `d`, every state shallower
    /// than `d` was checked and every edge out of a state shallower than
    /// `d - 1` was followed. With `steps`, the search stops at the traces
    /// of that many transitions; it then only serves to bound another answer.
    fn search_lowered(
        &self,
        model: &idealis_model::Model,
        question: &Question,
        budget: Budget,
        steps: Option<usize>,
        lower: impl FnOnce() -> Result<Lowered, idealis_model::Error>,
    ) -> (Answer, usize) {
        if budget.states == 0 || budget.work == 0 {
            let diagnostics = [(budget.states == 0, "states"), (budget.work == 0, "work")]
                .into_iter()
                .filter(|(exhausted, _)| *exhausted)
                .map(|(_, resource)| Diagnostic::budget(resource))
                .collect();
            return (
                Answer {
                    diagnostics,
                    ..answer(self.name(), question, Coverage::Complete, Verdict::Unknown)
                },
                0,
            );
        }
        let failed = |detail: String| {
            // rtlc reports every failure as a message; this one is TLC's
            // for a CHOOSE with nothing to pick (#320).
            let diagnostics = if detail.contains(TLC_EMPTY_CHOOSE) {
                vec![Diagnostic::EvaluationError {
                    message: detail.clone(),
                }]
            } else {
                Vec::new()
            };
            (
                Answer {
                    detail: Some(detail),
                    diagnostics,
                    ..answer(self.name(), question, Coverage::None, Verdict::Error)
                },
                0,
            )
        };
        if question.kind == Kind::Temporal {
            for check in [idealis_model::DECLARATIONS, idealis_model::SCOPE] {
                let (verdict, _) = self.search_check(model, check, budget, None);
                if verdict.verdict != Verdict::Holds {
                    let diagnostics =
                        if check == idealis_model::SCOPE && verdict.verdict == Verdict::Violated {
                            vec![Diagnostic::ScopeExit {
                                depth: verdict.depth,
                            }]
                        } else {
                            verdict.diagnostics
                        };
                    return (
                        Answer {
                            detail: Some(format!("{check}: {:?}", verdict.verdict)),
                            diagnostics,
                            ..answer(
                                self.name(),
                                question,
                                Coverage::Complete,
                                if verdict.verdict == Verdict::Empty {
                                    Verdict::Empty
                                } else {
                                    Verdict::Unknown
                                },
                            )
                        },
                        0,
                    );
                }
            }
        }
        let lowered = match lower() {
            Ok(lowered) => lowered,
            Err(error) => return failed(error.to_string()),
        };
        let program = match idealis_core::compile_tla_with_options(
            &lowered.source,
            &lowered.config,
            idealis_core::CompileOptions {
                irVersion: idealis_core::IrVersion::V2,
            },
        ) {
            Ok(program) => program,
            Err(error) => return failed(error.message),
        };
        #[cfg(test)]
        SEARCHES.with(|searches| searches.set(searches.get() + 1));
        let bounds = idealis_core::SafetyBounds {
            max_depth: steps.map_or(1_000, |steps| u32::try_from(steps).unwrap_or(u32::MAX)),
            max_states: u32::try_from(budget.states).unwrap_or(u32::MAX),
            max_work: budget.work,
            max_temporal_nodes: (question.kind == Kind::Temporal)
                .then_some(u32::try_from(budget.states).unwrap_or(u32::MAX)),
        };
        let searched = if question.kind == Kind::AlwaysReachable {
            program
                .check_always_reachable(bounds, &lowered.goals)
                .map(|found| {
                    let by_value: Vec<_> = (found.trapped.iter())
                        .map(|found| found.map(|found| (found.depth as usize, found.states)))
                        .collect();
                    let trapped = Trapped::new(&by_value, |goal| lowered.asked[goal].clone());
                    (found.result, trapped)
                })
        } else {
            program.check(bounds).map(|result| (result, None))
        };
        let (result, trapped) = match searched {
            Ok(searched) => searched,
            Err(error) => return failed(error.message),
        };
        let found = result.violation.is_some();
        // Not `result.depth`: that is the deepest state the search has
        // created, and a step that breaks a transition property may end in
        // a state seen earlier, so it can be shallower than the trace (#292).
        let depth = result
            .violation
            .as_ref()
            .map(|violation| violation.trace.len().saturating_sub(1));
        let mut verdict = match (result.status.as_str(), found, question.kind) {
            (_, true, Kind::Reachable) => Verdict::Reachable,
            (_, true, _) => Verdict::Violated,
            ("empty", _, _) => Verdict::Empty,
            ("complete", _, Kind::Reachable) => Verdict::Unreachable,
            ("complete", _, _) => Verdict::Holds,
            _ => Verdict::Unknown,
        };
        let mut clean = match (&result.violation, result.status.as_str()) {
            (Some(_), _) => depth.unwrap_or_default(),
            (None, "complete" | "empty") => usize::MAX,
            // Every state up to the depth limit was checked.
            (None, _) if result.reason.as_deref() == Some("depth") => result.depth as usize + 1,
            (None, _) => result.depth as usize,
        };
        let mut detail = (verdict == Verdict::Unknown).then(|| result.status.clone());
        let mut diagnostics = Vec::new();
        if verdict == Verdict::Unknown
            && let Some(reason) = result.reason
        {
            diagnostics.push(Diagnostic::budget(reason));
        }
        // Whether a negative answer is still possible: over every reachable
        // state, or over the states within the model's `steps`. An answer
        // that is already unknown keeps its diagnostics. Only a complete
        // negative answer needs the built-in checks over every state; a
        // bounded one needs them within the bound, which costs less.
        let bound = depth_bound(model, question);
        let within = |verdict: &Verdict| {
            if steps.is_none() && matches!(verdict, Verdict::Holds | Verdict::Unreachable) {
                None
            } else {
                bound
            }
        };
        let negative = |verdict: &Verdict, clean: usize| match verdict {
            Verdict::Holds | Verdict::Unreachable => true,
            // `clean` counts levels: depths 0..=steps are steps + 1 of them.
            Verdict::Unknown => !found && bound.is_some_and(|steps| clean > steps),
            _ => false,
        };
        // A negative answer covers only the states within the integer scope:
        // when a state leaves it, the search is not complete (plan 0103).
        if model.has_values() && question.name != idealis_model::SCOPE && negative(&verdict, clean)
        {
            let (left, reached) =
                self.search_check(model, idealis_model::SCOPE, budget, within(&verdict));
            if left.verdict != Verdict::Holds {
                clean = clean.min(match left.verdict {
                    Verdict::Violated | Verdict::Unknown => reached,
                    _ => 0,
                });
                if verdict != Verdict::Unknown {
                    verdict = Verdict::Unknown;
                    diagnostics = if left.verdict == Verdict::Violated {
                        vec![Diagnostic::ScopeExit { depth: left.depth }]
                    } else {
                        left.diagnostics
                    };
                    detail = Some(match left.verdict {
                        Verdict::Violated => "a state leaves the Int scope".to_owned(),
                        other => format!("the Int scope check is {other:?}"),
                    });
                }
            }
        }
        // Nor does it cover the states after an update that breaks a
        // declaration: the lowering does not explore them (plan 0150).
        if model.has_declarations()
            && !is_declared_check(&question.name)
            && negative(&verdict, clean)
        {
            let (broken, reached) =
                self.search_check(model, idealis_model::DECLARATIONS, budget, within(&verdict));
            if broken.verdict != Verdict::Holds {
                clean = clean.min(match broken.verdict {
                    Verdict::Violated | Verdict::Unknown => reached,
                    _ => 0,
                });
                if verdict != Verdict::Unknown {
                    verdict = Verdict::Unknown;
                    diagnostics = if broken.verdict == Verdict::Violated {
                        vec![Diagnostic::DeclarationViolation {
                            depth: broken.depth,
                        }]
                    } else {
                        broken.diagnostics
                    };
                    detail = Some(match broken.verdict {
                        Verdict::Violated => "an update breaks a declaration".to_owned(),
                        other => format!("the Declarations check is {other:?}"),
                    });
                }
            }
        }
        // `unless` is a safety property (#323): its counterexample is a
        // finite path, kept where a lasso goes, with its depth.
        let weak_until = model.temporal.iter().any(|check| {
            check.name == question.name
                && matches!(
                    check.until,
                    Some(idealis_model::Until { strong: false, .. })
                )
        });
        let lasso = result
            .violation
            .filter(|trace| {
                question.kind == Kind::Temporal && (trace.loop_start.is_some() || weak_until)
            })
            .map(|trace| serde_json::to_value(trace).expect("serializable trace"));
        let answer = Answer {
            lasso,
            depth: depth.filter(|_| question.kind != Kind::Temporal || weak_until),
            detail,
            diagnostics,
            ..answer(self.name(), question, Coverage::Complete, verdict)
        };
        (
            with_trapped(answer, model, question, trapped.as_ref(), false),
            clean,
        )
    }
}

/// A lowered built-in check, its depth bound and its budget.
type BuiltInKey = ((String, String), Option<usize>, usize, u64);

const BUILT_IN_CHECKS_KEPT: usize = 16;

thread_local! {
    /// Answers of the built-in checks by their lowering (see `search_check`).
    /// Per thread: a run answers its questions in turn on one thread.
    static BUILT_IN_CHECKS: std::cell::RefCell<std::collections::HashMap<BuiltInKey, (Answer, usize)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    /// How many state-space searches this thread has run, for tests.
    #[cfg(test)]
    static SEARCHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// ralloy's SAT over the Alloy lowering: traces up to the model's steps.
pub struct Sat;

impl Checker for Sat {
    fn name(&self) -> &'static str {
        "sat"
    }
    fn supports(&self, model: &idealis_model::Model, question: &Question) -> Support {
        if let Some(reason) = unscoped(model) {
            return Support::No(reason);
        }
        if question.kind == Kind::Temporal {
            let Some(check) = model
                .temporal
                .iter()
                .find(|check| check.name == question.name)
            else {
                return Support::No(format!("no temporal property named {}", question.name));
            };
            if let Err(reason) = idealis_model::alloy_temporal_supports(model, check) {
                return Support::No(reason);
            }
        }
        if question.kind == Kind::Deadlock {
            return Support::No("the SAT lowering does not compile deadlock properties".into());
        }
        if question.kind == Kind::AlwaysReachable {
            return Support::No(
                "the SAT lowering does not compile always reachable properties".into(),
            );
        }
        let transitions = idealis_model::alloy_transition_supports(model);
        let emit_transitions = transitions.is_ok();
        let support = if question.kind == Kind::Transition {
            transitions
        } else {
            idealis_model::alloy_supports(model)
        };
        if let Err(reason) = support {
            return Support::No(reason);
        }

        // The lowering emits World, all named sorts, and a signature for
        // each enum member. Only emitted questions count as commands.
        let counts = ralloy::DeclarationCounts {
            signatures: 1
                + model.sigs.len()
                + model.sig_members.values().map(Vec::len).sum::<usize>()
                + model.sums.len()
                + model
                    .enums
                    .iter()
                    .map(|(_, members)| 1 + members.len())
                    .sum::<usize>(),
            fields: model.relations.len(),
            // A pred per behavior, and one per transition property's step.
            predicates_and_assertions: model.actions.len()
                + if emit_transitions {
                    model.transitions.len()
                } else {
                    0
                },
            // Declarations, and Scope for a model with integer values.
            commands: 1
                + usize::from(model.scope.ints.is_some())
                + model
                    .checks
                    .iter()
                    .filter(|check| idealis_model::alloy_compiles(check.kind))
                    .count()
                + if emit_transitions {
                    model.transitions.len()
                } else {
                    0
                }
                + model
                    .temporal
                    .iter()
                    .filter(|check| idealis_model::alloy_temporal_supports(model, check).is_ok())
                    .count(),
        };
        if let Err(error) = counts.check_limits() {
            return Support::No(error.message);
        }
        Support::Yes(Coverage::Bounded {
            steps: idealis_model::alloy_steps(model),
        })
    }
    fn answer(&self, model: &idealis_model::Model, question: &Question, budget: Budget) -> Answer {
        let coverage = Coverage::Bounded {
            steps: idealis_model::alloy_steps(model),
        };
        let failed = |detail: String| Answer {
            detail: Some(detail),
            ..answer(self.name(), question, Coverage::None, Verdict::Error)
        };
        let alloy = match ralloy::Model::parse(&idealis_model::to_alloy(model)) {
            Ok(alloy) => alloy,
            Err(error) => return failed(error.to_string()),
        };
        let analyze = |name, work| {
            let label = idealis_model::alloy_label(name);
            let index = alloy
                .commands()
                .iter()
                .position(|command| command.label == label)
                .ok_or_else(|| format!("no Alloy command {label}"))?;
            alloy
                .analyze(index, work)
                .map_err(|error| error.to_string())
        };
        let analysis = match analyze(&question.name, budget.sat) {
            Ok(analysis) => analysis,
            Err(error) => return failed(error),
        };
        // A check of Declarations in the same scope, charged to the
        // original allowance.
        let remaining = budget.sat.saturating_sub(analysis.stats.work);
        let mut declared = None;
        let mut verdict = match analysis.status {
            ralloy::Status::Counterexample => Verdict::Violated,
            ralloy::Status::NoCounterexample => Verdict::Holds,
            ralloy::Status::Instance => Verdict::Reachable,
            ralloy::Status::NoInstance if question.kind == Kind::Reachable => {
                // An Alloy run can be unsatisfiable because its goal or the
                // base model is empty. A check of Declarations distinguishes
                // these cases, for both legal and broken traces.
                match analyze(idealis_model::DECLARATIONS, remaining).map(|base| base.status) {
                    Ok(ralloy::Status::NoInstance) => Verdict::Empty,
                    Ok(
                        status
                        @ (ralloy::Status::Counterexample | ralloy::Status::NoCounterexample),
                    ) => {
                        declared = Some(status);
                        Verdict::Unreachable
                    }
                    Ok(ralloy::Status::Unknown) => Verdict::Unknown,
                    Ok(other) => {
                        return failed(format!("unexpected Alloy Declarations result {other:?}"));
                    }
                    Err(error) => return failed(error),
                }
            }
            ralloy::Status::NoInstance => Verdict::Empty,
            ralloy::Status::Unknown => Verdict::Unknown,
        };
        let mut diagnostics = if verdict == Verdict::Unknown {
            vec![Diagnostic::budget("work")]
        } else {
            Vec::new()
        };
        // Traces stop at a state outside the integer scope, so a negative
        // answer does not cover the states after it (#322), as for the
        // explicit checker.
        if model.scope.ints.is_some() && matches!(verdict, Verdict::Holds | Verdict::Unreachable) {
            match analyze(idealis_model::SCOPE, remaining).map(|scope| scope.status) {
                Ok(ralloy::Status::NoCounterexample) => {}
                Ok(ralloy::Status::Counterexample) => {
                    verdict = Verdict::Unknown;
                    diagnostics = vec![Diagnostic::ScopeExit { depth: None }];
                }
                Ok(ralloy::Status::Unknown) => {
                    verdict = Verdict::Unknown;
                    diagnostics = vec![Diagnostic::budget("work")];
                }
                Ok(other) => {
                    return failed(format!("unexpected Alloy Scope result {other:?}"));
                }
                Err(error) => return failed(error),
            }
        }
        // Traces stop at an update that breaks a declaration, so a negative
        // answer does not cover the states after it (plan 0150).
        if model.has_declarations()
            && !is_declared_check(&question.name)
            && matches!(verdict, Verdict::Holds | Verdict::Unreachable)
        {
            let status = match declared {
                Some(status) => status,
                None => match analyze(idealis_model::DECLARATIONS, remaining) {
                    Ok(base) => base.status,
                    Err(error) => return failed(error),
                },
            };
            match status {
                ralloy::Status::NoCounterexample => {}
                ralloy::Status::Counterexample => {
                    verdict = Verdict::Unknown;
                    diagnostics = vec![Diagnostic::DeclarationViolation { depth: None }];
                }
                ralloy::Status::Unknown => {
                    verdict = Verdict::Unknown;
                    diagnostics = vec![Diagnostic::budget("work")];
                }
                other => {
                    return failed(format!("unexpected Alloy Declarations result {other:?}"));
                }
            }
        }
        // The witness's depth and path, read back from the instance
        // (issue #300); a path that cannot be read is reported, not left out.
        // An `until` or `unless` counterexample is a lasso or a finite path
        // to the state that breaks it (#323).
        if question.kind == Kind::Temporal && verdict == Verdict::Violated {
            let Some(instance) = &analysis.instance else {
                return failed("the SAT result has no instance".into());
            };
            return match crate::conform::sat_lasso(model, question, instance, budget.work) {
                Ok((depth, lasso)) => Answer {
                    depth,
                    lasso: Some(lasso),
                    diagnostics,
                    ..answer(self.name(), question, coverage, verdict)
                },
                Err(undecoded) => failed(undecoded),
            };
        }
        let (depth, trace) = match (&verdict, &analysis.instance) {
            (Verdict::Violated | Verdict::Reachable, Some(instance)) => {
                match crate::conform::sat_trace(model, question, instance) {
                    Ok((depth, path)) => (Some(depth), Some(Trace::Path(path))),
                    Err(undecoded) => (None, Some(Trace::Undecoded { undecoded })),
                }
            }
            (Verdict::Violated | Verdict::Reachable, None) => (
                None,
                Some(Trace::Undecoded {
                    undecoded: "the SAT result has no instance".into(),
                }),
            ),
            _ => (None, None),
        };
        Answer {
            depth,
            trace,
            diagnostics,
            ..answer(self.name(), question, coverage, verdict)
        }
    }
}

/// A sig without a size: a model whose configs give its scope, asked
/// before a config is chosen. Every checker enumerates the sigs, so none
/// can answer it.
fn unscoped(model: &idealis_model::Model) -> Option<String> {
    let sig = model
        .sigs
        .iter()
        .find(|sig| !model.scope.sizes.contains_key(*sig))?;
    Some(if model.config_names().next().is_some() {
        format!("no scope for {sig}: choose a config")
    } else {
        format!("no scope for {sig}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const MODEL: &str = "model Toggle {
  enum Tab = Left | Right
  var current: one Tab
  init { current = Left }
  behavior flip() { update { current = Right } }
  invariant Known { current = Left or current = Right }
  scope steps = 2
}";
    const SOURCE: &str = include_str!("../../../fixtures/work-width/WorkBudget.tla");
    const SMALL: &str = include_str!("../../../fixtures/work-width/WorkBudget_10_50.cfg");
    const LARGE: &str = include_str!("../../../fixtures/work-width/WorkBudget_150_1300.cfg");

    fn lowered(config: &'static str, budget: Budget) -> Answer {
        let model = idealis_model::parse(MODEL).unwrap();
        let question = Question {
            name: "Known".into(),
            kind: Kind::Invariant,
        };
        Explicit.answer_lowered(&model, &question, budget, || {
            Ok((SOURCE.to_owned(), config.to_owned()).into())
        })
    }

    /// The Scope and Declarations searches depend on the model, not on the
    /// question, so a second question of the same model reuses them.
    #[test]
    fn questions_of_one_model_share_the_built_in_searches() {
        let model = idealis_model::parse(
            "model Counter {
  var n: one Nat
  init { n = 0 }
  behavior inc() { guard { n < 2 } update { n = n + 1 } }
  invariant Below { n <= 2 }
  invariant Natural { n >= 0 }
  scope Int = 0..3
}",
        )
        .unwrap();
        let before = SEARCHES.with(Cell::get);
        for name in ["Below", "Natural"] {
            let question = Question {
                name: name.into(),
                kind: Kind::Invariant,
            };
            let answer = Explicit.answer(&model, &question, Budget::default());
            assert_eq!(answer.verdict, Verdict::Holds, "{answer:?}");
        }
        // One search per question, and Scope and Declarations once each.
        assert_eq!(SEARCHES.with(Cell::get) - before, 4);
    }

    #[test]
    #[ignore = "uses more than 2^32 work"]
    fn work_width_budget_beyond_u32_completes_the_search() {
        let answer = lowered(
            LARGE,
            Budget {
                work: 1 << 33,
                states: 4_000_000,
                sat: 0,
            },
        );
        assert_eq!(answer.verdict, Verdict::Holds, "{answer:?}");
        assert!(answer.diagnostics.is_empty(), "{answer:?}");
    }

    #[test]
    fn work_width_budget_beyond_the_wire_range_is_an_error_not_a_truncation() {
        let answer = lowered(
            SMALL,
            Budget {
                work: 1 << 53,
                states: 4_000_000,
                sat: 0,
            },
        );
        assert_eq!(answer.verdict, Verdict::Error, "{answer:?}");
        assert_eq!(
            answer.detail.as_deref(),
            Some("Invalid safety bounds: maxWork exceeds 9007199254740991")
        );
    }
}
