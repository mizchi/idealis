//! Explicit exploration of finite Idealis sets and binary relations.
//! Lowering is independent of the reference evaluator and can be reused
//! across runs. The reference report types retain the same coverage semantics.

mod bits;
use bits::{Candidates, Cursor};
mod compile;
mod frontier;
mod gathered;
mod graph;
mod indexed;
mod indexed_rows;
mod indexed_sets;
mod loops;
mod paths;
mod sequences;
mod set_rows;
mod sparse;
mod temporal;
mod value_sets;
mod values;
mod witness;
pub use paths::{always_reachable, always_reachable_support, witness_for_arguments};
pub use temporal::{TemporalOutcome, TemporalWitness, temporal_support, temporal_witness};
pub use witness::{witness, witness_support, witness_with_budget};

use compile::{Environment, Escape, Predicate, Term};
use frontier::{BitmapLayout, Frontier};
use idealis_semantics::reference::{Outcome, Report, SearchBudget, StopReason, Verdict};
use std::{borrow::Cow, cell::OnceCell, fmt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported {
    reason: String,
    /// Whether the model needs more atoms or pairs than a word has bits.
    lacks_bits: bool,
    /// The variable of a binder that may be outside the sort of a field, which
    /// can be read where the binder visits the values of its domain.
    leaves_field: Option<String>,
    /// Whether a sequence may be longer than its sort allows, which can be read
    /// as a value without a code.
    too_long: bool,
    /// Whether a larger limit may allow the model.
    over_limit: bool,
}

impl Unsupported {
    fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            lacks_bits: false,
            leaves_field: None,
            too_long: false,
            over_limit: false,
        }
    }

    fn over_limit(reason: impl Into<String>) -> Self {
        Self {
            over_limit: true,
            ..Self::new(reason)
        }
    }

    fn too_long() -> Self {
        let reason = "a sequence expression may exceed its finite length outside an assignment";
        Self {
            too_long: true,
            ..Self::new(reason)
        }
    }

    fn lacking_bits(reason: impl Into<String>) -> Self {
        Self {
            lacks_bits: true,
            ..Self::new(reason)
        }
    }

    /// The refusal with the name of what it is about.
    fn of(self, name: &str) -> Self {
        Self {
            reason: format!("{name}: {}", self.reason),
            ..self
        }
    }

    /// The refusal with the name of the behavior or the property that has the
    /// expression. A lack of bits is one of the whole model.
    fn in_part(self, name: &str) -> Self {
        if self.lacks_bits { self } else { self.of(name) }
    }

    /// The more telling one of the refusals of two ways to read an expression.
    /// Where a larger limit may allow the second, there is nothing to rewrite.
    fn or_other_way(self, later: Self) -> Self {
        if later.over_limit {
            later
        } else {
            self.or(later)
        }
    }

    /// The more telling one of the refusals of two ways to store a model.
    /// What a way cannot express says more than that it lacks bits, and the
    /// relation that needs them says more than their number.
    fn or(self, later: Self) -> Self {
        let general = [compile::CROWDED_ATOMS, compile::CROWDED_PAIRS];
        let lacks_only_bits = |error: &Self| general.contains(&error.reason.as_str());
        match (self.lacks_bits, later.lacks_bits) {
            (false, _) => self,
            (true, false) => later,
            (true, true) if lacks_only_bits(&later) => self,
            (true, true) => later,
        }
    }
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for Unsupported {}

/// The model as the lowering reads it. A short `fold` is written out as the
/// value of its last step (#386), and a long one stays, to be computed one
/// step after another (#460). An expression that cannot read a value which
/// has no code yet may still read it written out, so a model that is refused
/// is read once more without any `fold`.
struct Written<'m> {
    model: Cow<'m, idealis_syntax::Model>,
    loops: Cow<'m, idealis_syntax::Model>,
    has_loops: bool,
    without: OnceCell<Cow<'m, idealis_syntax::Model>>,
}

impl<'m> Written<'m> {
    /// Every question of the model.
    fn whole(model: Cow<'m, idealis_syntax::Model>) -> Result<Self, Unsupported> {
        let (loops, has_loops) = match &model {
            Cow::Borrowed(model) => idealis_semantics::written_out_but_loops(model),
            Cow::Owned(model) => idealis_semantics::written_out_but_loops(model)
                .map(|(loops, has_loops)| (Cow::Owned(loops.into_owned()), has_loops)),
        }
        .map_err(Unsupported::new)?;
        Ok(Self {
            model,
            loops,
            has_loops,
            without: OnceCell::new(),
        })
    }

    /// The model without the `always reachable` questions, whose conditions
    /// must not keep it from the others. Those are asked one at a time, with
    /// [`always_reachable`].
    fn new(model: &'m idealis_syntax::Model) -> Result<Self, Unsupported> {
        if !model.checks.iter().any(paths::is_always_reachable) {
            return Self::whole(Cow::Borrowed(model));
        }
        let mut asked = model.clone();
        (asked.checks).retain(|check| !paths::is_always_reachable(check));
        Self::whole(Cow::Owned(asked))
    }

    /// The model that `lower` reads, and what it gives.
    fn lower<'a, T>(
        &'a self,
        lower: impl Fn(&'a idealis_syntax::Model) -> Result<T, Unsupported>,
    ) -> Result<(&'a idealis_syntax::Model, T), Unsupported> {
        let refusal = match lower(&self.loops) {
            Ok(lowered) => return Ok((&self.loops, lowered)),
            Err(refusal) if !self.has_loops => return Err(refusal),
            Err(refusal) => refusal,
        };
        // A model that is too large without them is refused for what it
        // cannot express with them.
        let Ok(without) = idealis_semantics::written_out(&self.model) else {
            return Err(refusal);
        };
        let without = self
            .without
            .get_or_init(|| Cow::Owned(without.into_owned()));
        Ok((without, lower(without)?))
    }
}

/// Analysis of state and transition questions. The questions it leaves out,
/// for [`temporal_witness`] and [`always_reachable`], are named separately.
pub struct SafetyAnalysis {
    pub report: Report,
    pub omitted_temporal: Vec<String>,
    pub omitted_always_reachable: Vec<String>,
}

impl SafetyAnalysis {
    fn new(model: &idealis_syntax::Model, report: Report) -> Self {
        Self {
            report,
            omitted_temporal: model
                .temporal
                .iter()
                .map(|check| check.name.clone())
                .collect(),
            omitted_always_reachable: model
                .checks
                .iter()
                .filter(|check| paths::is_always_reachable(check))
                .map(|check| check.name.clone())
                .collect(),
        }
    }
}

/// Check the finite state graph without evaluating temporal properties or fairness.
pub fn analyze_safety(
    model: &idealis_syntax::Model,
    max_states: usize,
) -> Result<SafetyAnalysis, Unsupported> {
    let (_, compiled) = Written::new(model)?.lower(compile::lower_safety)?;
    Ok(SafetyAnalysis::new(model, compiled.analyze(max_states)))
}

/// `analyze_safety` over the traces of at most `steps` transitions
/// (issues #246, #284).
pub fn analyze_safety_within(
    model: &idealis_syntax::Model,
    max_states: usize,
    steps: usize,
) -> Result<SafetyAnalysis, Unsupported> {
    let (_, compiled) = Written::new(model)?.lower(compile::lower_safety)?;
    Ok(SafetyAnalysis::new(
        model,
        compiled.analyze_within(max_states, steps),
    ))
}

/// Check whether the model can be lowered for finite safety exploration.
pub fn safety_support(model: &idealis_syntax::Model) -> Result<(), Unsupported> {
    (Written::new(model)?.lower(compile::lower_safety)).map(|_| ())
}

struct Action {
    state_guard: bool,
    guard: Predicate,
    assignments: Vec<(usize, Term)>,
    word: Option<WordUpdate>,
    transitions: Vec<(usize, Predicate)>,
}

struct ActionGroup {
    name: String,
    instances: Vec<Action>,
    toggle: Option<Toggle>,
    parameterized: Option<ParameterizedAction>,
}

struct ParameterizedAction {
    before_binding: Predicate,
    action: Action,
    domains: Vec<Candidates>,
    count: usize,
}

struct Toggle {
    mask: u64,
    set: bool,
}

#[derive(Clone, Copy)]
struct WordTest {
    mask: u64,
    expected: u64,
    negated: bool,
}

#[derive(Clone, Copy)]
struct WordUpdate {
    guard: Option<WordTest>,
    keep: u64,
    add: u64,
}

impl Action {
    /// An instance whose guard no state meets.
    fn never() -> Self {
        Self {
            state_guard: false,
            guard: Predicate::Constant(false),
            assignments: Vec::new(),
            word: None,
            transitions: Vec::new(),
        }
    }
}

enum ActiveAction<'a> {
    Word(WordUpdate),
    General {
        guard: Option<&'a Predicate>,
        assignments: &'a [(usize, Term)],
    },
}

enum Step {
    Disabled,
    /// A declaration is broken, by what the state stores or, for `false`,
    /// by a value that no code holds.
    Invalid(bool),
    ScopeExit,
    Admitted,
}

impl ActiveAction<'_> {
    fn step<const TRACE: bool>(
        &self,
        env: Environment<'_>,
        domain: &[bits::Domain],
        checked_storage: bool,
        next: &mut [u64],
    ) -> Step {
        match self {
            Self::Word(update) => {
                let state = env.before[0];
                if update
                    .guard
                    .is_some_and(|test| ((state & test.mask) == test.expected) == test.negated)
                {
                    return Step::Disabled;
                }
                next[0] = (state & update.keep) | update.add;
            }
            Self::General { guard, assignments } => {
                if guard.is_some_and(|guard| !guard.evaluate(env)) {
                    return Step::Disabled;
                }
                // Assignments are unique and read the same before-state.
                if assignments.len() != env.before.len() {
                    next.copy_from_slice(env.before);
                }
                let mut invalid = None;
                for (index, expr) in *assignments {
                    let domain = &domain[*index];
                    let value = if checked_storage {
                        match expr.evaluate_write(env) {
                            Ok(value) => value,
                            Err(Escape::Key) => return Step::ScopeExit,
                            Err(Escape::Scope) if !domain.range => return Step::ScopeExit,
                            // Nothing holds the value. A later assignment may
                            // still leave the scope.
                            Err(_) => {
                                invalid = Some(false);
                                continue;
                            }
                        }
                    } else {
                        expr.evaluate(env)
                    };
                    if domain.integer_mask.is_some_and(|mask| value & !mask != 0) {
                        return Step::ScopeExit;
                    }
                    if !domain.admits(value) {
                        if !TRACE && !checked_storage {
                            return Step::Invalid(true);
                        }
                        invalid.get_or_insert(true);
                    }
                    next[*index] = value;
                }
                if let Some(stored) = invalid {
                    return Step::Invalid(stored);
                }
            }
        }
        Step::Admitted
    }
}

struct Check {
    name: String,
    expects_true: bool,
    /// `deadlock Name unless { predicate }` (issue #272): violated by a
    /// state in which no action's guard holds and the predicate is false.
    deadlock: bool,
    predicate: Predicate,
}

struct Initial {
    count: Option<usize>,
    search: InitialSearch,
}

/// The slots of a configuration or an initial state whose first values are
/// computed from the slots before them (#389). Each has one candidate, which
/// `compute` replaces.
#[derive(Default)]
struct Definitions(Vec<Definition>);

struct Definition {
    slot: usize,
    /// The constraints the value may rely on.
    guard: Predicate,
    value: Term,
}

impl Definitions {
    fn defines(&self, slot: usize) -> bool {
        self.0.iter().any(|definition| definition.slot == slot)
    }

    /// The candidate with its computed slots in `values`, or `None` when
    /// they have no value the relations may hold. `config` is the
    /// configuration of an initial state, and none for a configuration.
    fn compute<'v>(
        &self,
        candidate: &'v [u64],
        values: &'v mut Vec<u64>,
        domains: &[bits::Domain],
        checked_storage: bool,
        config: Option<&[u64]>,
    ) -> Option<&'v [u64]> {
        if self.0.is_empty() {
            return Some(candidate);
        }
        values.clear();
        values.extend_from_slice(candidate);
        for definition in &self.0 {
            let env = Environment {
                config: config.unwrap_or(values),
                before: if config.is_some() { values } else { &[] },
                after: &[],
                arguments: &[],
                locals: None,
            };
            if !definition.guard.evaluate(env) {
                return None;
            }
            let value = if checked_storage {
                definition.value.evaluate_write(env).ok()?
            } else {
                definition.value.evaluate(env)
            };
            if !compile::legal_candidate(&domains[definition.slot], value) {
                return None;
            }
            values[definition.slot] = value;
        }
        Some(values)
    }
}

enum InitialSearch {
    Fixed(Option<Vec<u64>>),
    Enumerated(Vec<Candidates>),
}

/// A prepared model. Sets use one bit per atom. Binary relations use
/// one bit per ordered pair in an eight by eight matrix.
pub struct Compiled {
    config: Vec<Candidates>,
    config_domains: Vec<bits::Domain>,
    state: Vec<bits::Domain>,
    initial: Initial,
    config_definitions: Definitions,
    state_definitions: Definitions,
    bitmap: Option<BitmapLayout>,
    facts: Predicate,
    init: Predicate,
    actions: Vec<ActionGroup>,
    checks: Vec<Check>,
    transitions: Vec<String>,
    global_transitions: Vec<(usize, Predicate)>,
    temporal: Option<temporal::Question>,
    goal: Option<paths::Goal>,
    checked_storage: bool,
}

/// What a search keeps of the states it finds and the steps between them, for
/// a question answered once every state of a configuration is known.
trait Kept {
    /// Follow every operation on its own, name it in `step`, and count it
    /// against the budget of arguments.
    const CALLS: bool;
    /// A configuration's search starts.
    fn start(&mut self, _config: &[u64]) {}
    fn initial(&mut self, _state: &[u64]) {}
    /// The next state, in the order they were found, is searched. False when
    /// no more steps can be kept.
    fn visit(&mut self) -> bool {
        true
    }
    fn step(&mut self, _from: &[u64], _to: &[u64], _call: witness::Call) {}
    /// A step of the current state is not followed.
    fn exit(&mut self) {}
    /// Every state of the configuration is known. The depth of a state to
    /// report instead of the one before, and the state.
    fn finish(&mut self, _config: &[u64]) -> Option<(usize, &[u64])> {
        None
    }
}

/// Nothing is kept.
impl Kept for () {
    const CALLS: bool = false;
}

impl Compiled {
    /// Lower a model produced by rmodel's checked parser.
    pub fn new(model: &idealis_syntax::Model) -> Result<Self, Unsupported> {
        if !model.temporal.is_empty() {
            return Err(Unsupported::new(
                "temporal obligations are outside the finite atom fragment",
            ));
        }
        if model.checks.iter().any(paths::is_always_reachable) {
            return Err(Unsupported::new(
                "an always reachable question is asked on its own, with rprob::always_reachable",
            ));
        }
        (Written::new(model)?.lower(compile::lower)).map(|(_, compiled)| compiled)
    }

    /// Same work budget as the reference evaluator: count configurations,
    /// initial candidates and reached states. Breadth-first order retains
    /// the shortest witness depth within the exploration.
    pub fn analyze(&self, max_states: usize) -> Report {
        self.analyze_with::<false, _>(
            SearchBudget::for_states(max_states),
            &mut witness::Search::default(),
            &mut (),
        )
    }

    /// `analyze` over the traces of at most `steps` transitions from the
    /// initial state (issues #246, #284). Its verdicts claim nothing beyond the
    /// bound: a `Holds` or `Unreachable` here is a bounded answer.
    pub fn analyze_within(&self, max_states: usize, steps: usize) -> Report {
        self.analyze_bounded::<false, _>(
            SearchBudget::for_states(max_states),
            &mut witness::Search::default(),
            &mut (),
            Some(steps),
        )
    }

    fn analyze_with<const TRACE: bool, K: Kept>(
        &self,
        budget: SearchBudget,
        search: &mut witness::Search,
        kept: &mut K,
    ) -> Report {
        self.analyze_bounded::<TRACE, K>(budget, search, kept, None)
    }

    fn analyze_bounded<const TRACE: bool, K: Kept>(
        &self,
        budget: SearchBudget,
        search: &mut witness::Search,
        kept: &mut K,
        steps: Option<usize>,
    ) -> Report {
        let mut remaining = budget.states;
        let mut complete = true;
        let mut stop = StopReason::Budget;
        let mut arguments_left = budget.arguments;
        let mut initial = false;
        let mut broken = None;
        let mut escaped = None;
        let mut witnesses = vec![None; self.checks.len()];
        let mut transition_witnesses = vec![None; self.transitions.len()];
        let mut enabled = vec![false; self.actions.len()];
        let mut next = vec![0; self.state.len()];
        let mut active: Vec<Vec<_>> = self.actions.iter().map(|_| Vec::new()).collect();
        let track_calls = TRACE || K::CALLS;
        let mut active_indices: Vec<Vec<usize>> = if track_calls {
            self.actions.iter().map(|_| Vec::new()).collect()
        } else {
            Vec::new()
        };
        let mut configs = Combinations::new(&self.config);
        let mut config_values = Vec::new();
        let mut initial_values = Vec::new();
        'configurations: while let Some(config) = configs.next() {
            if !consume(&mut remaining) {
                complete = false;
                break;
            }
            let Some(config) = self.config_definitions.compute(
                config,
                &mut config_values,
                &self.config_domains,
                self.checked_storage,
                None,
            ) else {
                continue;
            };
            let env = Environment {
                config,
                before: &[],
                after: &[],
                arguments: &[],
                locals: None,
            };
            if !self.facts.evaluate(env) {
                continue;
            }
            if TRACE {
                search.parents.clear();
            }
            // Initial candidate enumeration always finishes before visiting
            // any initial state. An overflowing count cannot fit any budget.
            let Some(budget) = self
                .initial
                .count
                .and_then(|count| remaining.checked_sub(count))
            else {
                complete = false;
                break 'configurations;
            };
            let mut frontier = Frontier::new(self.state.len(), self.bitmap.as_ref(), remaining);
            kept.start(config);
            remaining = budget;
            match &self.initial.search {
                InitialSearch::Fixed(state) => {
                    if let Some(state) = state
                        && self.init.evaluate(Environment {
                            before: state,
                            ..env
                        })
                    {
                        initial = true;
                        frontier.push(state, 0);
                        kept.initial(state);
                    }
                }
                InitialSearch::Enumerated(choices) => {
                    let mut candidates = Combinations::new(choices);
                    while let Some(candidate) = candidates.next() {
                        let Some(candidate) = self.state_definitions.compute(
                            candidate,
                            &mut initial_values,
                            &self.state,
                            self.checked_storage,
                            Some(config),
                        ) else {
                            continue;
                        };
                        if self.init.evaluate(Environment {
                            before: candidate,
                            ..env
                        }) {
                            initial = true;
                            frontier.push(candidate, 0);
                            kept.initial(candidate);
                        }
                    }
                }
            }
            let Some(first) = frontier.pop() else {
                continue;
            };
            if remaining == 0 {
                complete = false;
                break 'configurations;
            }
            for (group_index, (group, active)) in self.actions.iter().zip(&mut active).enumerate() {
                if !track_calls && group.toggle.is_some() {
                    continue;
                }
                active.clear();
                if track_calls {
                    active_indices[group_index].clear();
                }
                for (instance, action) in group.instances.iter().enumerate() {
                    if action.state_guard || action.guard.evaluate(env) {
                        let step = match action.word {
                            Some(word) => ActiveAction::Word(word),
                            None => ActiveAction::General {
                                guard: action.state_guard.then_some(&action.guard),
                                assignments: &action.assignments,
                            },
                        };
                        active.push((step, action.transitions.as_slice()));
                        if track_calls {
                            active_indices[group_index].push(instance);
                        }
                    }
                }
            }
            let mut pending = Some(first);
            while let Some((snapshot, depth)) = pending.take().or_else(|| frontier.pop()) {
                let state = snapshot.words();
                if !consume(&mut remaining) {
                    complete = false;
                    break 'configurations;
                }
                if !kept.visit() {
                    complete = false;
                    stop = StopReason::ArgumentBudget;
                    break 'configurations;
                }
                let env = Environment {
                    before: state,
                    ..env
                };
                observe(&self.checks, &mut witnesses, depth, env, |index| {
                    if TRACE {
                        search.record(witness::Target::State(index), depth, config, state, None);
                    }
                });
                // A trace of `steps` transitions ends here: its successors
                // lie beyond the bound.
                if steps.is_some_and(|steps| depth >= steps) {
                    continue;
                }
                // Whether some action's guard holds here, for a deadlock
                // property: a step to an invalid or out-of-scope state
                // counts, as in the reference evaluator.
                let mut has_exit = false;
                // Whether a step leaves the scope or breaks a declaration.
                let mut left = false;
                let mut enqueue = |next: &[u64],
                                   scoped: &[(usize, Predicate)],
                                   call,
                                   env: Environment<'_>,
                                   search: &mut witness::Search| {
                    let step = Environment { after: next, ..env };
                    for (index, predicate) in self.global_transitions.iter().chain(scoped) {
                        let witness = &mut transition_witnesses[*index];
                        if witness.is_none_or(|known| depth + 1 < known)
                            && !predicate.evaluate(step)
                        {
                            *witness = Some(depth + 1);
                            if TRACE {
                                search.record(
                                    witness::Target::Transition(*index),
                                    depth + 1,
                                    config,
                                    state,
                                    Some(witness::Edge::Encoded(call, next)),
                                );
                            }
                        }
                    }
                    kept.step(state, next, call);
                    if frontier.push(next, depth + 1) && TRACE {
                        search.parents.insert(
                            next.into(),
                            witness::Link {
                                before: state.into(),
                                call,
                            },
                        );
                    }
                };
                for (group_index, ((group, instances), action_enabled)) in self
                    .actions
                    .iter()
                    .zip(&active)
                    .zip(&mut enabled)
                    .enumerate()
                {
                    if !track_calls && let Some(toggle) = &group.toggle {
                        let state = state[0];
                        let mut eligible = toggle.mask & if toggle.set { !state } else { state };
                        *action_enabled |= eligible != 0;
                        has_exit |= eligible != 0;
                        while eligible != 0 {
                            let remaining_bits = eligible & (eligible - 1);
                            enqueue(
                                &[state ^ (eligible ^ remaining_bits)],
                                &[],
                                (0, 0),
                                env,
                                search,
                            );
                            eligible = remaining_bits;
                        }
                        continue;
                    }
                    let mut try_step =
                        |action: &ActiveAction<'_>,
                         scoped: &[(usize, Predicate)],
                         call,
                         env: Environment<'_>| {
                            match action.step::<TRACE>(
                                env,
                                &self.state,
                                self.checked_storage,
                                &mut next,
                            ) {
                                Step::Disabled => return,
                                Step::ScopeExit => {
                                    *action_enabled = true;
                                    has_exit = true;
                                    left = true;
                                    remember(&mut escaped, depth + 1);
                                    if TRACE {
                                        search.record(
                                            witness::Target::Scope,
                                            depth + 1,
                                            config,
                                            state,
                                            Some(witness::Edge::Outside(call)),
                                        );
                                    }
                                    return;
                                }
                                Step::Invalid(stored) => {
                                    *action_enabled = true;
                                    has_exit = true;
                                    left = true;
                                    remember(&mut broken, depth + 1);
                                    if TRACE {
                                        let edge = if stored {
                                            witness::Edge::Encoded(call, &next)
                                        } else {
                                            witness::Edge::Outside(call)
                                        };
                                        search.record(
                                            witness::Target::Declarations,
                                            depth + 1,
                                            config,
                                            state,
                                            Some(edge),
                                        );
                                    }
                                    return;
                                }
                                Step::Admitted => {
                                    *action_enabled = true;
                                    has_exit = true;
                                }
                            }
                            enqueue(&next, scoped, call, env, search);
                        };
                    if let Some(plan) = &group.parameterized {
                        if !plan.before_binding.evaluate(env) {
                            continue;
                        }
                        let action = ActiveAction::General {
                            guard: Some(&plan.action.guard),
                            assignments: &plan.action.assignments,
                        };
                        let mut choices = Combinations::new(&plan.domains);
                        let mut instance = 0;
                        while let Some(arguments) = choices.next() {
                            let Some(left) = arguments_left.checked_sub(1) else {
                                complete = false;
                                stop = StopReason::ArgumentBudget;
                                break 'configurations;
                            };
                            arguments_left = left;
                            try_step(
                                &action,
                                &plan.action.transitions,
                                (group_index, instance),
                                Environment { arguments, ..env },
                            );
                            instance += 1;
                        }
                        continue;
                    }
                    for (active_index, (action, scoped)) in instances.iter().enumerate() {
                        if K::CALLS {
                            let Some(left) = arguments_left.checked_sub(1) else {
                                complete = false;
                                stop = StopReason::ArgumentBudget;
                                break 'configurations;
                            };
                            arguments_left = left;
                        }
                        let call = if track_calls {
                            (group_index, active_indices[group_index][active_index])
                        } else {
                            (0, 0)
                        };
                        try_step(action, scoped, call, env);
                    }
                }
                if left {
                    kept.exit();
                }
                if !has_exit {
                    stuck(&self.checks, &mut witnesses, depth, env, |index| {
                        if TRACE {
                            search.record(
                                witness::Target::State(index),
                                depth,
                                config,
                                state,
                                None,
                            );
                        }
                    });
                }
            }
            if let Some((depth, state)) = kept.finish(config)
                && TRACE
            {
                search.replace(depth, config, state);
            }
        }

        let coverage = match (complete && escaped.is_none(), initial) {
            (false, _) => Outcome::Unknown,
            (true, false) => Outcome::Empty,
            (true, true) => Outcome::Holds,
        };
        let verdicts = self
            .checks
            .iter()
            .map(|check| (&check.name, check.expects_true, check.deadlock))
            .chain(self.transitions.iter().map(|name| (name, false, false)))
            .zip(witnesses.into_iter().chain(transition_witnesses))
            .map(|((name, expects_true, deadlock), depth)| {
                let outcome = match (depth, expects_true, coverage) {
                    (Some(depth), true, _) => Outcome::Reachable { depth },
                    (Some(depth), false, _) => Outcome::Violated { depth },
                    (None, true, Outcome::Holds) => Outcome::Unreachable,
                    // The states of the last level within `steps` are not
                    // examined for enabled steps.
                    (None, _, Outcome::Holds) if deadlock && steps.is_some() => Outcome::Unknown,
                    _ => coverage,
                };
                Verdict {
                    check: name.clone(),
                    outcome,
                }
            })
            .collect();
        Report {
            verdicts,
            declarations: broken.map_or(coverage, |depth| Outcome::Violated { depth }),
            scope: escaped.map_or(coverage, |depth| Outcome::Violated { depth }),
            stop: (!complete).then_some(stop),
            errors: std::collections::BTreeMap::new(),
            trapped: std::collections::BTreeMap::new(),
            unjudged: std::collections::BTreeSet::new(),
            enabled: self
                .actions
                .iter()
                .zip(enabled)
                .map(|(group, found)| {
                    (
                        group.name.clone(),
                        (found || (complete && initial && escaped.is_none())).then_some(found),
                    )
                })
                .collect(),
        }
    }
}

fn consume(remaining: &mut usize) -> bool {
    if let Some(next) = remaining.checked_sub(1) {
        *remaining = next;
        true
    } else {
        false
    }
}

fn remember(witness: &mut Option<usize>, depth: usize) {
    if witness.is_none_or(|known| depth < known) {
        *witness = Some(depth);
    }
}

fn observe(
    checks: &[Check],
    witnesses: &mut [Option<usize>],
    depth: usize,
    env: Environment<'_>,
    mut on_hit: impl FnMut(usize),
) {
    for (index, (check, witness)) in checks.iter().zip(witnesses).enumerate() {
        if !check.deadlock
            && witness.is_none_or(|known| depth < known)
            && check.predicate.evaluate(env) == check.expects_true
        {
            *witness = Some(depth);
            on_hit(index);
        }
    }
}

/// The deadlock properties a state without an enabled action violates: those
/// whose `unless` predicate is false there.
fn stuck(
    checks: &[Check],
    witnesses: &mut [Option<usize>],
    depth: usize,
    env: Environment<'_>,
    mut on_hit: impl FnMut(usize),
) {
    for (index, (check, witness)) in checks.iter().zip(witnesses).enumerate() {
        if check.deadlock
            && witness.is_none_or(|known| depth < known)
            && !check.predicate.evaluate(env)
        {
            *witness = Some(depth);
            on_hit(index);
        }
    }
}

/// Odometer in declaration order. Reuses the same slice each time.
struct Combinations<'a> {
    choices: &'a [Candidates],
    cursors: Vec<Cursor>,
    values: Vec<u64>,
    first: bool,
    done: bool,
}

impl<'a> Combinations<'a> {
    fn new(choices: &'a [Candidates]) -> Self {
        Self {
            choices,
            cursors: vec![Cursor::default(); choices.len()],
            values: choices
                .iter()
                .filter_map(|options| options.get(0))
                .collect(),
            first: true,
            done: choices.iter().any(|options| options.len() == 0),
        }
    }

    fn next(&mut self) -> Option<&[u64]> {
        if self.done {
            return None;
        }
        if self.first {
            self.first = false;
            return Some(&self.values);
        }
        for index in (0..self.cursors.len()).rev() {
            if self.choices[index].advance(&mut self.cursors[index], &mut self.values[index]) {
                return Some(&self.values);
            }
        }
        self.done = true;
        None
    }
}
