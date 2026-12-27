//! The two lowerings (plan 0091). They share only the checked syntax tree,
//! never each other's output.
//!
//! Alloy: every relation is a field of `one sig World`; `init` and facts
//! hold in the first state; each action is a pred whose unassigned vars are
//! unchanged; every step is an action or a stutter. Invariants are
//! `check { always f }`, reachability is `run { eventually f }`, and a
//! transition property is checked on each of the first `steps` steps.
//!
//! TLA+: atoms are strings, sets are sets and binary relations are sets of
//! pairs. Static relations are variables initialized from a fixed fact or
//! a subset of their domain and stay unchanged thereafter.
//! Every relation is typed and has its multiplicity in every state.
use crate::reference::{Data, Machine};
use idealis_semantics::{fixed_initial_values, initial_definitions};
use idealis_syntax::{
    Action, Arith, AtomName, Check, CheckKind, Compare, Expr, FairnessKind, Fold, Formula, INT,
    Int, IntCompare, Model, Mult, NAT, Phase, Quantifier, SetOp, Shape, TemporalCheck,
    TransitionCheck, Until,
};
use idealis_syntax::{DECLARATIONS, Error, SCOPE, atom_count, validate_integer_bounds};
use std::collections::{BTreeMap, BTreeSet};

/// The variable of an `until` or `unless` question (#323): the argument
/// tuples whose trigger has held, in this state or before it, with no state
/// since where the third condition held. Only that question's module has it.
const UNTIL_MONITOR: &str = "idealis_until";

/// The Alloy command label of a check.
pub fn alloy_label(check: &str) -> String {
    format!("c_{check}")
}

#[derive(Clone, Default)]
struct AlloyScope {
    names: BTreeMap<String, String>,
    after: bool,
}

/// Transitions; ralloy, like Alloy, takes at most 32 states.
const ALLOY_MAX_STEPS: usize = 31;
const ALLOY_DEFAULT_STEPS: usize = 4;

/// The trace bound used by the Alloy backend, in transitions as in every
/// other checker (issue #284).
pub fn alloy_steps(model: &Model) -> usize {
    model.scope.steps.unwrap_or(ALLOY_DEFAULT_STEPS)
}

/// The Alloy `N steps` scope covering `alloy_steps` transitions. Alloy
/// counts the states of a trace, the initial one included, so k
/// transitions need k + 1 of them (issue #284).
fn alloy_trace_states(model: &Model) -> usize {
    alloy_steps(model) + 1
}

fn alloy_bitwidth(model: &Model, features: CollectionFeatures) -> usize {
    if alloy_integer_bits(model).is_some_and(|bits| bits > 4)
        || features.count_bound() > 7
        || features
            .literals
            .iter()
            .any(|&value| !(-8..=7).contains(&value))
    {
        5
    } else {
        4
    }
}

/// ralloy's limit on the tuples of a field per owner atom.
const ALLOY_FIELD_TUPLES: usize = 64;

/// ralloy's limit on the scope a command gives a signature.
const ALLOY_SIGNATURE_ATOMS: usize = 8;

/// ralloy's limit on the atoms of a command, its integers among them.
const ALLOY_ATOMS: usize = 64;

/// The widest Alloy integers, of 5 bits: ralloy takes no more.
const ALLOY_INTEGERS: std::ops::RangeInclusive<i64> = -16..=15;

/// The bits of Alloy integers that hold every value of a model with
/// integer values: the scope, the literals, and the result of each
/// arithmetic expression, bounded by `alloy_arithmetic_bounds` (#322).
/// Then no Alloy integer wraps: a step from a state within the scope
/// computes exact values, and the trace stops at a state outside it.
/// Counts are bounded by their capacity, as without integer values.
/// `None` for a model without integer values or arithmetic; `Some(6)` past
/// ralloy's widest integers.
fn alloy_integer_bits(model: &Model) -> Option<usize> {
    let (states, transitions) = (
        collection_features(model, false),
        collection_features(model, true),
    );
    if model.scope.ints.is_none()
        && states.arithmetic.is_empty()
        && transitions.arithmetic.is_empty()
    {
        return None;
    }
    let mut ranges: Vec<_> = model
        .scope
        .ints
        .map(|(low, high)| Some((i128::from(low), i128::from(high))))
        .into_iter()
        .collect();
    for features in [&states, &transitions] {
        ranges.extend(
            features
                .literals
                .iter()
                .map(|&value| Some((i128::from(value), i128::from(value)))),
        );
        ranges.extend(&features.arithmetic);
    }
    let fits = |bits: u32| {
        let (low, high) = (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1);
        ranges
            .iter()
            .all(|range| range.is_some_and(|(min, max)| low <= min && max <= high))
    };
    Some(if fits(4) {
        4
    } else if fits(5) {
        5
    } else {
        6
    })
}

type IntegerRange = (i128, i128);

/// The variables bound around an expression, innermost last, with what the
/// values of each are.
type AlloyBound = Vec<(String, Elements)>;

/// What a set, or one column of a relation, holds.
#[derive(Clone, Copy)]
enum Elements {
    Atoms,
    /// Integers of a range, which an explicit domain or a computed element
    /// can take out of the scope; `None` past `i128` and for a value whose
    /// sort is not known.
    Integers(Option<IntegerRange>),
}

/// The elements of a sort: an integer sort stays within the scope.
fn alloy_sort_elements(model: &Model, sort: &str) -> Elements {
    match alloy_scope_range(model, sort) {
        Some((low, high)) => Elements::Integers(Some((i128::from(low), i128::from(high)))),
        None if matches!(sort, INT | NAT) => Elements::Integers(None),
        None => Elements::Atoms,
    }
}

/// What a variable bound over `domain`, or over its whole sort, holds.
fn alloy_bound_elements(
    model: &Model,
    bound: &AlloyBound,
    sort: &str,
    domain: Option<&Expr>,
) -> Elements {
    match (alloy_sort_elements(model, sort), domain) {
        (Elements::Integers(_), Some(domain)) => alloy_extent(model, bound, domain)
            .columns
            .first()
            .map_or(Elements::Integers(None), |column| column.elements),
        (elements, _) => elements,
    }
}

/// The range of an integer expression, by interval arithmetic over its
/// operands. A count is bounded by its capacity, as Alloy counts are
/// (`alloy_extent`); `integer_bounds` bounds a count of a relation by the
/// square of the atoms, which would decline a model for a count of a small
/// sort. A variable is bounded by its domain, and a stored value by the
/// scope (`integer_bounds`).
fn alloy_arithmetic_bounds(
    model: &Model,
    bound: &AlloyBound,
    expression: &Expr,
) -> Option<IntegerRange> {
    match expression {
        Expr::Literal(value) => Some((i128::from(*value), i128::from(*value))),
        Expr::Name(name) if let Some(elements) = alloy_bound(bound, name) => match elements {
            Elements::Integers(range) => range,
            Elements::Atoms => None,
        },
        Expr::Count(counted) => Some((
            0,
            i128::try_from(alloy_extent(model, bound, counted).size).ok()?,
        )),
        Expr::At(_, inner) => alloy_arithmetic_bounds(model, bound, inner),
        Expr::If(_, yes, no) => {
            let (a, b) = alloy_arithmetic_bounds(model, bound, yes)?;
            let (c, d) = alloy_arithmetic_bounds(model, bound, no)?;
            Some((a.min(c), b.max(d)))
        }
        Expr::Arith(operator @ (Arith::Add | Arith::Sub | Arith::Mul), left, right) => {
            let (a, b) = alloy_arithmetic_bounds(model, bound, left)?;
            let (c, d) = alloy_arithmetic_bounds(model, bound, right)?;
            Some(match operator {
                Arith::Add => (a.checked_add(c)?, b.checked_add(d)?),
                Arith::Sub => (a.checked_sub(d)?, b.checked_sub(c)?),
                Arith::Mul => {
                    let products = [
                        a.checked_mul(c)?,
                        a.checked_mul(d)?,
                        b.checked_mul(c)?,
                        b.checked_mul(d)?,
                    ];
                    (*products.iter().min()?, *products.iter().max()?)
                }
                Arith::Div | Arith::Mod => unreachable!("not matched above"),
            })
        }
        _ => idealis_syntax::integer_bounds(model, expression),
    }
}

/// What the innermost variable of a name holds, if one is bound.
fn alloy_bound(bound: &AlloyBound, name: &str) -> Option<Elements> {
    bound
        .iter()
        .rev()
        .find(|(variable, _)| variable == name)
        .map(|(_, elements)| *elements)
}

/// The integers a sort holds within the scope: `Int` is the scope and
/// `Nat` its part from 0. `None` for another sort.
fn alloy_scope_range(model: &Model, sort: &str) -> Option<(i64, i64)> {
    let (low, high) = model.scope.ints?;
    match sort {
        INT => Some((low, high)),
        NAT => Some((low.max(0), high)),
        _ => None,
    }
}

/// The Alloy set of a sort's integers within the scope.
fn alloy_scope_set(model: &Model, sort: &str) -> Option<String> {
    alloy_scope_range(model, sort)
        .map(|(low, high)| format!("{{i: Int | i >= {low} and i <= {high}}}"))
}

/// The Alloy name of a sort: `Int` for the integer sorts.
fn alloy_sort(sort: &str) -> String {
    if matches!(sort, INT | NAT) {
        INT.to_owned()
    } else {
        format!("s_{sort}")
    }
}

/// Every integer the relations hold within the scope, as one formula, or
/// `None` for a model without integer values (#322). Like the TLA+
/// lowering's `InScope`, it reads the vars only; `statics` adds the other
/// relations, fixed with the initial state.
fn alloy_in_scope(model: &Model, statics: bool) -> Option<String> {
    model.scope.ints?;
    let parts: Vec<String> = model
        .relations
        .iter()
        .filter(|relation| relation.var || statics)
        .filter_map(|relation| {
            let (values, sort) = match &relation.shape {
                Shape::Unary { sig, .. } => (format!("(World.r_{})", relation.name), sig),
                Shape::Binary { from, to, .. } => {
                    (format!("(s_{from}.(World.r_{}))", relation.name), to)
                }
            };
            Some(format!("({values} in {})", alloy_scope_set(model, sort)?))
        })
        .collect();
    Some(if parts.is_empty() {
        "(no none)".to_owned()
    } else {
        format!("({})", parts.join(" and "))
    })
}

/// Render Alloy for a model accepted by `alloy_supports`.
pub fn to_alloy(model: &Model) -> String {
    let mut out = String::new();
    let emit_transitions = alloy_transition_supports(model).is_ok();
    let mut bitwidth = alloy_bitwidth(model, collection_features(model, false));
    if emit_transitions {
        bitwidth = bitwidth.max(alloy_bitwidth(model, collection_features(model, true)));
    }
    // A sum sort is an abstract signature its children extend (plan 0100).
    let extends = |sort: &str| {
        model
            .parent(sort)
            .map_or(String::new(), |sum| format!(" extends s_{sum}"))
    };
    for (name, _) in &model.sums {
        out.push_str(&format!("abstract sig s_{name} {{}}\n"));
    }
    for sig in &model.sigs {
        out.push_str(&format!("sig s_{sig}{} {{}}\n", extends(sig)));
        // Named members are `one sig`s of their sig, as in Alloy: atoms of
        // different signatures are never swapped by symmetry breaking (#276).
        if let Some(members) = model.sig_members.get(sig) {
            let members: Vec<String> = members.iter().map(|m| format!("e_{m}")).collect();
            out.push_str(&format!(
                "one sig {} extends s_{sig} {{}}\n",
                members.join(", ")
            ));
        }
    }
    for (name, members) in &model.enums {
        let members: Vec<String> = members.iter().map(|member| format!("e_{member}")).collect();
        out.push_str(&format!(
            "abstract sig s_{name}{} {{}}\none sig {} extends s_{name} {{}}\n",
            extends(name),
            members.join(", ")
        ));
    }
    let fields: Vec<String> = model
        .relations
        .iter()
        .map(|relation| {
            // A var's multiplicity is a formula, so breaking it is a
            // reachable violation rather than a declaration (plan 0099).
            let mult = |mult: Mult| if relation.var { Mult::Set } else { mult };
            let shape = match &relation.shape {
                Shape::Unary { sig, mult: m } => {
                    format!("{} {}", alloy_mult(mult(*m)), alloy_sort(sig))
                }
                Shape::Binary { from, to, mult: m } => {
                    format!("s_{from} -> {} {}", alloy_mult(mult(*m)), alloy_sort(to))
                }
            };
            let var = if relation.var { "var " } else { "" };
            format!("  {var}r_{}: {shape}", relation.name)
        })
        .chain(
            chosen_sorts(model)
                .into_iter()
                .map(|sort| format!("  o_{sort}: s_{sort} -> s_{sort}")),
        )
        .collect();
    out.push_str(&format!("one sig World {{\n{}\n}}\n", fields.join(",\n")));
    out.push_str(&alloy_orders(model));
    let empty = AlloyScope::default();
    let declared = alloy_declarations(model);
    if let Some(declared) = &declared {
        out.push_str(&format!("fact {{ {declared} }}\n"));
    }
    // The initial state holds only integers of the scope, which every
    // checker enumerates it from; a step may leave the scope (#322).
    let in_scope = alloy_in_scope(model, false);
    if let Some(initial) = alloy_in_scope(model, true) {
        out.push_str(&format!("fact {{ {initial} }}\n"));
    }
    // A state that breaks a declaration or leaves the scope stays as it
    // is, and no property judges it, as in the TLA+ lowering.
    let valid = match (&declared, &in_scope) {
        (Some(declared), Some(in_scope)) => Some(format!("({declared} and {in_scope})")),
        (one, None) | (None, one) => one.clone(),
    };
    for formula in model.facts.iter().chain(&model.init) {
        out.push_str(&format!(
            "fact {{ {} }}\n",
            alloy_formula(model, formula, &empty)
        ));
    }
    let frame = |assigned: &[&str]| -> Vec<String> {
        model
            .vars()
            .filter(|var| !assigned.contains(&var.name.as_str()))
            .map(|var| format!("(World.r_{0})' = (World.r_{0})", var.name))
            .collect()
    };
    let mut steps = Vec::new();
    for action in &model.actions {
        let scope = alloy_action_scope(action);
        // An integer parameter ranges over the scope.
        let mut body: Vec<String> = action
            .params
            .iter()
            .filter_map(|(param, sort)| {
                Some(format!("(p_{param} in {})", alloy_scope_set(model, sort)?))
            })
            .collect();
        body.extend(
            action
                .guards
                .iter()
                .map(|guard| alloy_formula(model, guard, &scope)),
        );
        for (var, value) in &action.assignments {
            let pair = matches!(
                model.relation(var).map(|relation| &relation.shape),
                Some(Shape::Binary { .. })
            );
            body.push(alloy_assignment(model, var, value, &scope, pair));
        }
        let assigned: Vec<&str> = action
            .assignments
            .iter()
            .map(|(var, _)| var.as_str())
            .collect();
        body.extend(frame(&assigned));
        let declarations = alloy_parameters(action);
        if declarations.is_empty() {
            out.push_str(&format!(
                "pred a_{} {{\n  {}\n}}\n",
                action.name,
                body.join("\n  ")
            ));
            steps.push(format!("a_{}", action.name));
        } else {
            out.push_str(&format!(
                "pred a_{}[{}] {{\n  {}\n}}\n",
                action.name,
                declarations.join(", "),
                body.join("\n  ")
            ));
            steps.push(format!(
                "(some {} | {})",
                declarations.join(", "),
                alloy_call(action),
            ));
        }
    }
    let stutter = frame(&[]);
    steps.push(if stutter.is_empty() {
        "(no none)".to_owned()
    } else {
        format!("({})", stutter.join(" and "))
    });
    match &valid {
        None => out.push_str(&format!("fact {{ always {{ {} }} }}\n", steps.join(" or "))),
        // A state that breaks a multiplicity stays as it is.
        Some(valid) => out.push_str(&format!(
            "fact {{ always {{ ({valid} implies ({})) and ((not {valid}) implies {}) }} }}\n",
            steps.join(" or "),
            steps.last().expect("stutter")
        )),
    }
    // The signature of an enum or a sum is abstract, and the sizes of its
    // children give its own: past the scope ralloy takes, it is left to them.
    // An entity has at most 7 atoms.
    let scope: Vec<String> = model
        .scope
        .sizes
        .keys()
        .chain(model.enums.iter().map(|(name, _)| name))
        .chain(model.sums.iter().map(|(name, _)| name))
        .map(|sort| (sort, alloy_sort_size(model, sort)))
        .filter(|(_, size)| *size <= ALLOY_SIGNATURE_ATOMS)
        .map(|(sort, size)| format!("exactly {size} s_{sort}"))
        .chain([
            format!("{bitwidth} Int"),
            format!("{} steps", alloy_trace_states(model)),
        ])
        .collect();
    // A deadlock property has no Alloy command: a trace of at most `steps`
    // transitions does not say whether its last state enables a behavior.
    // Nor has an `always reachable` one, which asks about every trace from
    // a state (#441). A property the config skips (#283) gets no command
    // either.
    for check in model
        .checks
        .iter()
        .filter(|check| alloy_compiles(check.kind) && model.skipped(&check.name).is_none())
    {
        let formula = alloy_formula(model, &check.formula, &empty);
        let (kind, temporal) = match check.kind {
            CheckKind::Reachable => ("run", "eventually"),
            _ => ("check", "always"),
        };
        let formula = match &valid {
            None => formula,
            Some(valid) if kind == "run" => format!("({valid} and {formula})"),
            Some(valid) => format!("({valid} implies {formula})"),
        };
        out.push_str(&format!(
            "{}: {kind} {{ {temporal} {{ {formula} }} }} for {}\n",
            alloy_label(&check.name),
            scope.join(", ")
        ));
    }
    let action_steps = &steps[..model.actions.len()];
    for check in model
        .transitions
        .iter()
        .filter(|check| emit_transitions && model.skipped(&check.name).is_none())
    {
        let formula = alloy_transition(model, check, valid.as_deref(), action_steps);
        // Not `always`: an Alloy trace is a lasso, and `always` also judges
        // the step from its last state back into the loop, which is not one
        // of the `steps` transitions (review of #302). Each of the first
        // `steps` positions judges its own step, one pred per position:
        // nesting `step and after { … }` once per step goes past ralloy's
        // expression nesting limit at 17 steps, and a single conjunction of
        // `after^k step` past its 512-token limit for an expression. The
        // command's block is a flat conjunction of the preds.
        let step = alloy_transition_pred(&check.name);
        out.push_str(&format!("pred {step} {{ {formula} }}\n"));
        let mut within = vec![step.clone()];
        for position in 1..alloy_steps(model) {
            let later = alloy_transition_position_pred(&check.name, position);
            out.push_str(&format!(
                "pred {later} {{ {}{step} }}\n",
                "after ".repeat(position)
            ));
            within.push(later);
        }
        out.push_str(&format!(
            "{}: check {{ {} }} for {}\n",
            alloy_label(&check.name),
            within.join(" "),
            scope.join(", ")
        ));
    }
    // `until` and `unless` (#323), each tuple of arguments on its own. A
    // state that breaks a declaration stutters for ever after, and no
    // property judges it, as `UntilSafe` in the TLA+ lowering.
    for check in model.temporal.iter().filter(|check| {
        model.skipped(&check.name).is_none() && alloy_temporal_supports(model, check).is_ok()
    }) {
        let until = check.until.as_ref().expect("supported until");
        let mut inner = empty.clone();
        for (param, _) in &check.params {
            inner.names.insert(param.clone(), format!("v_{param}"));
        }
        let trigger = check.trigger.as_ref().expect("until has a trigger");
        let trigger = alloy_formula(model, trigger, &inner);
        let hold = alloy_formula(model, &until.hold, &inner);
        let hold = match &valid {
            None => hold,
            Some(valid) => format!("({valid} implies {hold})"),
        };
        let end = alloy_formula(model, &check.formula, &inner);
        let lasts = if until.strong {
            format!("({hold} until {end})")
        } else {
            format!("(({hold} until {end}) or (always {hold}))")
        };
        let mut formula = format!("always {{ ({trigger} implies {lasts}) }}");
        for (param, sort) in check.params.iter().rev() {
            let domain = alloy_scope_set(model, sort).unwrap_or_else(|| format!("s_{sort}"));
            formula = format!("(all v_{param}: {domain} | {formula})");
        }
        out.push_str(&format!(
            "{}: check {{ {formula} }} for {}\n",
            alloy_label(&check.name),
            scope.join(", ")
        ));
    }
    // Within the scope, as the TLA+ lowering's `InScope => TypeOK`.
    let declarations = match (&declared, &in_scope) {
        (Some(declared), Some(in_scope)) => format!("({in_scope} implies {declared})"),
        (Some(declared), None) => declared.clone(),
        (None, _) => "(no none)".to_owned(),
    };
    out.push_str(&format!(
        "{}: check {{ always {{ {declarations} }} }} for {}\n",
        alloy_label(DECLARATIONS),
        scope.join(", ")
    ));
    if let Some(in_scope) = &in_scope {
        out.push_str(&format!(
            "{}: check {{ always {{ {in_scope} }} }} for {}\n",
            alloy_label(SCOPE),
            scope.join(", ")
        ));
    }
    out
}

/// A strict total order `World.o_T` on the atoms of each sort a `choose`
/// reads, with the named atoms first in declaration order (#320). The
/// other atoms of a sig are interchangeable, as they are to every other
/// checker, so any order of them gives the same verdicts.
fn alloy_orders(model: &Model) -> String {
    let mut out = String::new();
    for sort in chosen_sorts(model) {
        let order = format!("(World.o_{sort})");
        out.push_str(&format!(
            "fact {{ all a, b: s_{sort} | a != b implies (a -> b in {order} or b -> a in {order}) }}\n\
             fact {{ no ({order} & iden) }}\n\
             fact {{ {order}.{order} in {order} }}\n"
        ));
        let named = model
            .sig_members
            .get(sort)
            .or_else(|| {
                model
                    .enums
                    .iter()
                    .find(|(name, _)| name == sort)
                    .map(|(_, members)| members)
            })
            .map_or(&[][..], Vec::as_slice);
        for (index, member) in named.iter().enumerate() {
            let through: Vec<String> = named[..=index].iter().map(|m| format!("e_{m}")).collect();
            out.push_str(&format!(
                "fact {{ e_{member} -> (s_{sort} - ({})) in {order} }}\n",
                through.join(" + ")
            ));
        }
    }
    out
}

/// The Alloy pred of a transition property's step.
fn alloy_transition_pred(check: &str) -> String {
    format!("t_{check}")
}

/// The Alloy pred of a transition property's step at `position`, which
/// starts with `after_` so that it differs from every `t_` pred.
fn alloy_transition_position_pred(check: &str, position: usize) -> String {
    format!("after_{position}_t_{check}")
}

fn alloy_action_scope(action: &Action) -> AlloyScope {
    AlloyScope {
        names: action
            .params
            .iter()
            .map(|(param, _)| (param.clone(), format!("p_{param}")))
            .collect(),
        after: false,
    }
}

fn alloy_parameters(action: &Action) -> Vec<String> {
    action
        .params
        .iter()
        .map(|(param, sig)| format!("p_{param}: {}", alloy_sort(sig)))
        .collect()
}

fn alloy_call(action: &Action) -> String {
    if action.params.is_empty() {
        format!("a_{}", action.name)
    } else {
        let arguments: Vec<String> = action
            .params
            .iter()
            .map(|(param, _)| format!("p_{param}"))
            .collect();
        format!("a_{}[{}]", action.name, arguments.join(", "))
    }
}

fn alloy_transition(
    model: &Model,
    check: &TransitionCheck,
    declared: Option<&str>,
    action_steps: &[String],
) -> String {
    let implication = |step: String, formula: &Formula, scope: &AlloyScope| {
        let valid_step = match declared {
            Some(valid) => format!("({valid} and (after {{ {valid} }}) and {step})"),
            None => step,
        };
        let property = alloy_formula(model, formula, scope);
        format!("({valid_step} implies {property})")
    };
    let actions: Vec<&Action> = check
        .actions
        .iter()
        .map(|name| {
            model
                .actions
                .iter()
                .find(|action| &action.name == name)
                .expect("checked action")
        })
        .collect();
    if let Some(action) = actions.first() {
        // A pair may be produced by several calls. Each matching call must
        // satisfy the property. The alternatives of one behavior (#275)
        // share its parameters, but each may have a formula (#409).
        let calls: Vec<String> = actions.iter().map(|action| alloy_call(action)).collect();
        let scope = alloy_action_scope(action);
        let body = match (check.formulas.as_slice(), calls.as_slice()) {
            ([formula], [call]) => implication(call.clone(), formula, &scope),
            ([formula], calls) => implication(format!("({})", calls.join(" or ")), formula, &scope),
            (formulas, calls) => {
                let each: Vec<String> = (formulas.iter().zip(calls))
                    .map(|(formula, call)| implication(call.clone(), formula, &scope))
                    .collect();
                format!("({})", each.join(" and "))
            }
        };
        let parameters = alloy_parameters(action);
        if parameters.is_empty() {
            body
        } else {
            format!("(all {} | {body})", parameters.join(", "))
        }
    } else if action_steps.is_empty() {
        "(no none)".to_owned()
    } else {
        // Exclude synthetic waiting while keeping explicit no-op actions.
        implication(
            format!("({})", action_steps.join(" or ")),
            &check.formulas[0],
            &AlloyScope::default(),
        )
    }
}

/// Every var's multiplicity as one Alloy formula, or `None` when no var has
/// one.
fn alloy_declarations(model: &Model) -> Option<String> {
    let parts: Vec<String> = model
        .vars()
        .filter_map(|relation| match &relation.shape {
            Shape::Unary {
                mult: Mult::Set, ..
            }
            | Shape::Binary {
                mult: Mult::Set, ..
            } => None,
            Shape::Unary { mult, .. } => Some(format!(
                "({} (World.r_{}))",
                alloy_mult(*mult),
                relation.name
            )),
            Shape::Binary { from, mult, .. } => Some(format!(
                "(all m_{0}: s_{from} | {1} (m_{0}.(World.r_{0})))",
                relation.name,
                alloy_mult(*mult)
            )),
        })
        .collect();
    (!parts.is_empty()).then(|| format!("({})", parts.join(" and ")))
}

fn alloy_mult(mult: Mult) -> &'static str {
    match mult {
        Mult::Set => "set",
        Mult::Lone => "lone",
        Mult::One => "one",
        Mult::Some => "some",
    }
}

fn alloy_sort_size(model: &Model, name: &str) -> usize {
    if let Some(size) = model.scope.sizes.get(name) {
        return *size;
    }
    if let Some((low, high)) = alloy_scope_range(model, name) {
        return usize::try_from(high - low + 1).unwrap_or(0);
    }
    if let Some((_, members)) = model.enums.iter().find(|(sort, _)| sort == name) {
        return members.len();
    }
    if let Some((_, children)) = model.sums.iter().find(|(sort, _)| sort == name) {
        return children
            .iter()
            .map(|child| alloy_sort_size(model, child))
            .sum();
    }
    atom_count(model)
}

/// At most how many distinct values one column of a set or relation holds.
#[derive(Clone, Copy)]
struct Column {
    size: usize,
    elements: Elements,
}

impl Column {
    fn new(model: &Model, size: usize, elements: Elements) -> Self {
        let distinct = match elements {
            Elements::Atoms => atom_count(model),
            Elements::Integers(Some((low, high))) => {
                usize::try_from(high.saturating_sub(low).saturating_add(1).max(0))
                    .unwrap_or(usize::MAX)
            }
            Elements::Integers(None) => usize::MAX,
        };
        Self {
            size: size.min(distinct),
            elements,
        }
    }

    fn of_sort(model: &Model, sort: &str) -> Self {
        let elements = alloy_sort_elements(model, sort);
        let size = match elements {
            Elements::Atoms => alloy_sort_size(model, sort),
            Elements::Integers(_) => usize::MAX,
        };
        Self::new(model, size, elements)
    }

    /// The column of a set that holds the elements of both.
    fn union(model: &Model, left: Self, right: Self) -> Self {
        let elements = match (left.elements, right.elements) {
            (Elements::Atoms, _) | (_, Elements::Atoms) => Elements::Atoms,
            (Elements::Integers(Some((a, b))), Elements::Integers(Some((c, d)))) => {
                Elements::Integers(Some((a.min(c), b.max(d))))
            }
            _ => Elements::Integers(None),
        };
        Self::new(model, left.size.saturating_add(right.size), elements)
    }
}

/// At most how many tuples a set or relation has, and its columns: none for
/// `none`, whose arity is not known.
struct Extent {
    size: usize,
    columns: Vec<Column>,
}

impl Extent {
    fn new(size: usize, columns: Vec<Column>) -> Self {
        let product = columns
            .iter()
            .fold(1usize, |all, column| all.saturating_mul(column.size));
        Self {
            size: size.min(product),
            columns,
        }
    }

    fn one(elements: Elements) -> Self {
        Self {
            size: 1,
            columns: vec![Column { size: 1, elements }],
        }
    }

    fn set(column: Column) -> Self {
        Self::new(column.size, vec![column])
    }

    /// Either of two values of one arity (`size`: the larger), or the union
    /// of both (`size`: the sum).
    fn both(model: &Model, size: usize, left: Self, right: Self) -> Self {
        if left.columns.is_empty() || right.columns.is_empty() {
            let columns = [left.columns, right.columns].concat();
            return Self { size, columns };
        }
        let columns = left.columns.iter().zip(&right.columns);
        Self::new(
            size,
            columns
                .map(|(&left, &right)| Column::union(model, left, right))
                .collect(),
        )
    }
}

/// How large the value of a set expression can be. A stored set holds
/// values of the scope: a trace stops at a state outside it (#322).
fn alloy_extent(model: &Model, bound: &AlloyBound, value: &Expr) -> Extent {
    let of = |inner| alloy_extent(model, bound, inner);
    let sort = |sort: &str| Column::of_sort(model, sort);
    match value {
        Expr::None => Extent {
            size: 0,
            columns: Vec::new(),
        },
        Expr::Name(name) => {
            if let Some(elements) = alloy_bound(bound, name) {
                Extent::one(elements)
            } else if let Some(relation) = model.relation(name) {
                match &relation.shape {
                    Shape::Binary { from, to, .. } => {
                        Extent::new(usize::MAX, vec![sort(from), sort(to)])
                    }
                    Shape::Unary { sig, .. } => Extent::set(sort(sig)),
                }
            } else if model.member(name).is_some() {
                Extent::one(Elements::Atoms)
            } else {
                Extent::set(sort(name))
            }
        }
        Expr::At(_, inner) => of(inner),
        Expr::If(_, yes, no) => {
            let (yes, no) = (of(yes), of(no));
            Extent::both(model, yes.size.max(no.size), yes, no)
        }
        Expr::Select(_, name, None, _) => Extent::set(sort(name)),
        Expr::Select(_, _, Some(domain), _) => of(domain),
        Expr::Choose(name, _, set) => Extent::one(match alloy_sort_elements(model, name) {
            Elements::Atoms => Elements::Atoms,
            Elements::Integers(_) => alloy_bound_elements(model, bound, name, Some(set)),
        }),
        Expr::Literal(_) | Expr::Arith(..) | Expr::Count(_) => Extent::one(Elements::Integers(
            alloy_arithmetic_bounds(model, bound, value),
        )),
        Expr::Range(low, high) => {
            let ends = (
                alloy_arithmetic_bounds(model, bound, low),
                alloy_arithmetic_bounds(model, bound, high),
            );
            let range = match ends {
                (Some((low, _)), Some((_, high))) => Some((low, high)),
                _ => None,
            };
            let elements = Elements::Integers(range);
            Extent::set(Column::new(model, usize::MAX, elements))
        }
        Expr::Binary(SetOp::Union | SetOp::SetUnion | SetOp::Override, left, right) => {
            let (left, right) = (of(left), of(right));
            Extent::both(model, left.size.saturating_add(right.size), left, right)
        }
        Expr::Binary(SetOp::Difference | SetOp::SetDifference | SetOp::WithoutKeys, left, _) => {
            of(left)
        }
        Expr::Binary(SetOp::Intersection, left, right) => {
            let (left, right) = (of(left), of(right));
            if left.size <= right.size { left } else { right }
        }
        Expr::Binary(SetOp::Product, left, right) => {
            let (left, right) = (of(left), of(right));
            Extent::new(
                left.size.saturating_mul(right.size),
                [left.columns, right.columns].concat(),
            )
        }
        Expr::Binary(SetOp::Join, left, right) => {
            let (left, right) = (of(left), of(right));
            let kept = left.columns.len().saturating_sub(1);
            Extent::new(
                left.size.saturating_mul(right.size),
                [
                    &left.columns[..kept],
                    right.columns.get(1..).unwrap_or_default(),
                ]
                .concat(),
            )
        }
        Expr::Binary(SetOp::Multiply | SetOp::Divide | SetOp::Remainder, _, _) => {
            unreachable!("the checker rewrites * / % to arithmetic")
        }
        Expr::Keys(relation) => {
            let relation = of(relation);
            Extent::new(
                relation.size,
                relation.columns.into_iter().take(1).collect(),
            )
        }
        Expr::Closure(edges) => {
            let edges = of(edges);
            match edges.size {
                0 => edges,
                _ => Extent::new(usize::MAX, edges.columns),
            }
        }
        Expr::ReachableFrom(roots, edges) => {
            let (roots, edges) = (of(roots), of(edges));
            let reached = Extent::new(
                edges.size,
                edges.columns.into_iter().skip(1).collect::<Vec<_>>(),
            );
            let size = roots.size.saturating_add(reached.size);
            Extent::both(model, size, roots, reached)
        }
        // `alloy_supports` refuses these.
        Expr::Sum(..)
        | Expr::Map(..)
        | Expr::Extremum(..)
        | Expr::Fold(..)
        | Expr::Record(..)
        | Expr::Field(..)
        | Expr::Sequence(..)
        | Expr::Append(..)
        | Expr::Tail(_)
        | Expr::Take(..)
        | Expr::RemoveAt(..)
        | Expr::RemoveAll(..)
        | Expr::Length(_)
        | Expr::Elements(_)
        | Expr::Index(..)
        | Expr::Variant(..)
        | Expr::Payload(..) => Extent {
            size: atom_count(model),
            columns: Vec::new(),
        },
        Expr::SetLiteral(_) | Expr::Call(..) | Expr::With(..) | Expr::Match(..) | Expr::Row(..) => {
            unreachable!("removed by type checking")
        }
    }
}

/// Whether checks of this kind have a command in the Alloy lowering.
pub fn alloy_compiles(kind: CheckKind) -> bool {
    match kind {
        CheckKind::Invariant | CheckKind::Reachable => true,
        CheckKind::Deadlock | CheckKind::AlwaysReachable => false,
    }
}

/// Whether the Alloy lowering can express the model: integers only where
/// no value can wrap at ralloy's widest bit width (#322), and no records,
/// sequences or payload variants, whose value semantics has no lowering
/// yet (plan 0103).
pub fn alloy_supports(model: &Model) -> Result<(), String> {
    if !(1..=ALLOY_MAX_STEPS).contains(&alloy_steps(model)) {
        return Err(format!("Alloy steps must be in 1..={ALLOY_MAX_STEPS}"));
    }
    // Before the integer scope: `max` and `min` of counts need none.
    if let Some(reason) = alloy_unlowered_integers(model) {
        return Err(reason.into());
    }
    if alloy_integer_bits(model).is_some_and(|bits| bits > 5) {
        return Err(format!(
            "integer values: a value or an intermediate result may leave Alloy's widest integers {}..={}, where they would wrap",
            ALLOY_INTEGERS.start(),
            ALLOY_INTEGERS.end()
        ));
    }
    // A parameter ranges over the scope set, so a member of its domain
    // outside the scope would be dropped, as in the other checkers (#321).
    if let Some(reason) = idealis_semantics::parameter_domain_outside_scope(model) {
        return Err(reason);
    }
    alloy_sizes_fit(model, false)?;
    if !model.ranges.is_empty() {
        return Err("range sorts have no Alloy lowering".into());
    }
    if model.has_structures() {
        return Err("sequences and payload variants have no Alloy lowering".into());
    }
    if !model.records.is_empty() {
        return Err("records: no Alloy lowering of value semantics".into());
    }
    // The emitted orders cover sigs and enums (#320).
    if let Some(sort) = chosen_sorts(model).into_iter().find(|sort| {
        model.sort_atoms(sort).is_none() || model.sums.iter().any(|(sum, _)| sum == sort)
    }) {
        return Err(format!("choose over {sort} has no Alloy lowering"));
    }
    let features = collection_features(model, false);
    if features.sum {
        return Err(SUM_UNSUPPORTED.into());
    }
    if features.division {
        return Err(DIVISION_UNSUPPORTED.into());
    }
    if features.map {
        return Err(MAP_UNSUPPORTED.into());
    }
    if features
        .literals
        .iter()
        .any(|value| !(-16..=15).contains(value))
    {
        return Err("integer literals exceed Alloy's supported range -16..=15".into());
    }
    let count = features.count_bound();
    if count > 15 {
        return Err(format!(
            "counts exceed Alloy's maximum of 15 atoms or tuples: capacity {count}"
        ));
    }
    Ok(())
}

/// Whether the universe and every relation to integers fit ralloy's limits
/// at the bit width the lowering emits: ralloy holds at most 64 tuples of a
/// field per owner atom, every field is World's, and such a relation can
/// hold one tuple per key and Alloy integer.
fn alloy_sizes_fit(model: &Model, transitions: bool) -> Result<(), String> {
    let bits = alloy_bitwidth(model, collection_features(model, transitions));
    // World and the integers beside the atoms of the sorts.
    let atoms = model.scope.sizes.values().sum::<usize>()
        + model
            .enums
            .iter()
            .map(|(_, members)| members.len())
            .sum::<usize>()
        + 1
        + (1 << bits);
    if atoms > ALLOY_ATOMS {
        return Err(format!(
            "{atoms} atoms exceed Alloy's universe of {ALLOY_ATOMS}, World and {} integers among them",
            1 << bits
        ));
    }
    for relation in &model.relations {
        let tuples = match &relation.shape {
            Shape::Binary { from, to, .. } if matches!(to.as_str(), INT | NAT) => {
                alloy_sort_size(model, from).saturating_mul(1 << bits)
            }
            _ => continue,
        };
        if tuples > ALLOY_FIELD_TUPLES {
            return Err(format!(
                "integer values: {} may hold {tuples} tuples of {bits}-bit Alloy integers, past ralloy's {ALLOY_FIELD_TUPLES} per field",
                relation.name
            ));
        }
    }
    Ok(())
}

/// Why the Alloy lowering cannot write one of the model's integer
/// expressions (#267), if it cannot.
fn alloy_unlowered_integers(model: &Model) -> Option<&'static str> {
    fn formula(value: &Formula) -> Option<&'static str> {
        match value {
            Formula::BesideConnective(..) => {
                unreachable!("comparisons beside a connective are removed by type checking")
            }
            Formula::Compare(_, left, right) => expression(left).or_else(|| expression(right)),
            Formula::Ints(_, left, right) => {
                [left, right].into_iter().find_map(|side| match side {
                    Int::Count(value) | Int::Value(value) | Int::LocatedValue(value, _) => {
                        expression(value)
                    }
                    Int::Literal(_) => None,
                })
            }
            Formula::Mult(_, value) | Formula::Empty(value) | Formula::HasTag(value, _) => {
                expression(value)
            }
            Formula::Not(inner) => formula(inner),
            Formula::And(parts) => parts.iter().find_map(formula),
            Formula::Or(left, right) | Formula::Implies(left, right) => {
                formula(left).or_else(|| formula(right))
            }
            Formula::Quantified(_, _, _, domain, body) => domain
                .as_deref()
                .and_then(expression)
                .or_else(|| formula(body)),
        }
    }
    fn expression(value: &Expr) -> Option<&'static str> {
        match value {
            Expr::Extremum(..) => Some("max and min have no Alloy lowering"),
            // Alloy has no evaluation error to report an empty `choose`
            // (#320), so it lowers only a set a guard shows nonempty.
            Expr::Choose(_, false, _) => Some(CHOOSE_MAY_BE_EMPTY),
            Expr::Choose(_, true, inner) => expression(inner),
            Expr::Name(_) | Expr::None | Expr::Literal(_) | Expr::Variant(_, None) => None,
            Expr::SetLiteral(values)
            | Expr::Record(_, values)
            | Expr::Sequence(_, values)
            | Expr::Call(_, values) => values.iter().find_map(expression),
            Expr::With(..) => unreachable!("with is removed by type checking"),
            Expr::Match(..) => unreachable!("match is removed by type checking"),
            Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
            Expr::If(condition, yes, no) => formula(condition)
                .or_else(|| expression(yes))
                .or_else(|| expression(no)),
            Expr::Select(_, _, domain, predicate) => domain
                .as_deref()
                .and_then(expression)
                .or_else(|| formula(predicate)),
            Expr::Sum(_, _, domain, body) | Expr::Map(_, _, domain, body) => {
                expression(domain).or_else(|| expression(body))
            }
            Expr::Fold(_) => Some(FOLD_UNSUPPORTED),
            Expr::Binary(_, left, right)
            | Expr::Arith(_, left, right)
            | Expr::Range(left, right)
            | Expr::Append(left, right)
            | Expr::Take(left, right)
            | Expr::RemoveAt(left, right)
            | Expr::RemoveAll(left, right)
            | Expr::ReachableFrom(left, right)
            | Expr::Index(left, right) => expression(left).or_else(|| expression(right)),
            Expr::Count(inner)
            | Expr::Field(inner, _)
            | Expr::Tail(inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Length(inner)
            | Expr::Elements(inner)
            | Expr::Variant(_, Some(inner))
            | Expr::Payload(inner, _)
            | Expr::At(_, inner) => expression(inner),
        }
    }
    model
        .facts
        .iter()
        .chain(&model.init)
        .chain(model.checks.iter().flat_map(Check::formulas))
        .chain(model.transitions.iter().flat_map(|check| &check.formulas))
        .chain(model.temporal.iter().flat_map(temporal_conditions))
        .chain(model.actions.iter().flat_map(|action| &action.guards))
        .find_map(formula)
        .or_else(|| {
            model
                .actions
                .iter()
                .flat_map(|action| &action.assignments)
                .chain(&model.derivations)
                .find_map(|(_, value)| expression(value))
        })
}

/// Whether the Alloy lowering emits a command for a temporal property:
/// `unless`, or `until` under no fairness (#323). An Alloy trace may
/// stutter forever, as a behavior without fairness may; the lowering has
/// no enabledness to state weak or strong fairness with.
pub fn alloy_temporal_supports(model: &Model, check: &TemporalCheck) -> Result<(), String> {
    match &check.until {
        None => Err("the SAT lowering compiles only until and unless temporal properties".into()),
        Some(until)
            if until.strong
                && !check
                    .fairness
                    .as_ref()
                    .unwrap_or(&model.fairness)
                    .is_empty() =>
        {
            Err("the SAT lowering does not compile fairness".into())
        }
        Some(_) => alloy_supports(model),
    }
}

/// Whether the Alloy lowering can also emit the model's transition checks.
pub fn alloy_transition_supports(model: &Model) -> Result<(), String> {
    alloy_supports(model)?;
    let features = collection_features(model, true);
    if features.sum {
        return Err(SUM_UNSUPPORTED.into());
    }
    if features.division {
        return Err(DIVISION_UNSUPPORTED.into());
    }
    if features.map {
        return Err(MAP_UNSUPPORTED.into());
    }
    if features
        .literals
        .iter()
        .any(|value| !(-16..=15).contains(value))
    {
        return Err("transition integer literals exceed Alloy's supported range -16..=15".into());
    }
    let count = features.count_bound();
    if count > 15 {
        return Err(format!(
            "transition counts exceed Alloy's maximum of 15 atoms or tuples: capacity {count}"
        ));
    }
    alloy_sizes_fit(model, true)
}

fn alloy_assignment(
    model: &Model,
    var: &str,
    value: &Expr,
    scope: &AlloyScope,
    pair: bool,
) -> String {
    if let Expr::If(test, yes, no) = value {
        let test = alloy_formula(model, test, scope);
        let yes = alloy_assignment(model, var, yes, scope, pair);
        let no = alloy_assignment(model, var, no, scope, pair);
        format!("(({test} implies ({yes})) and ((not {test}) implies ({no})))")
    } else {
        format!("(World.r_{var})' = {}", alloy_as(model, value, scope, pair))
    }
}

const VALUES: &str = "alloy_supports rejects models with values";
const CHOOSE_MAY_BE_EMPTY: &str = "choose from a set not shown nonempty: an empty set is an evaluation error, which Alloy cannot report";
const SUM_UNSUPPORTED: &str = "sum(x: S | e) has no Alloy lowering";
const DIVISION_UNSUPPORTED: &str = "integer division has no Alloy lowering";
const MAP_UNSUPPORTED: &str = "map(k: K | e) has no Alloy lowering";
const FOLD_UNSUPPORTED: &str = "fold(x: S, acc = init | e) has no Alloy lowering";

/// An expression of exactly one integer as an Alloy integer expression
/// (#322). Type checking admits only such operands for arithmetic and
/// integer comparisons, so Alloy's sum of a set equals its one integer.
fn alloy_int(model: &Model, expression: &Expr, scope: &AlloyScope) -> String {
    match expression {
        Expr::Literal(value) => value.to_string(),
        Expr::Count(counted) => format!("#{}", alloy_expression(model, counted, scope)),
        Expr::Arith(operator, left, right) => {
            let function = match operator {
                Arith::Add => "plus",
                Arith::Sub => "minus",
                Arith::Mul => "mul",
                Arith::Div | Arith::Mod => {
                    unreachable!("alloy_supports rejects integer division")
                }
            };
            format!(
                "{function}[{}, {}]",
                alloy_int(model, left, scope),
                alloy_int(model, right, scope)
            )
        }
        Expr::At(phase, inner) => {
            let mut scope = scope.clone();
            scope.after = *phase == Phase::After;
            alloy_int(model, inner, &scope)
        }
        _ => alloy_expression(model, expression, scope),
    }
}

/// Whether an expression denotes a binary relation.
fn is_pair(model: &Model, expression: &Expr, scope: &AlloyScope) -> bool {
    match expression {
        Expr::None => false,
        Expr::At(_, expr) => is_pair(model, expr, scope),
        Expr::If(_, yes, no) => is_pair(model, yes, scope) || is_pair(model, no, scope),
        Expr::Name(name) => {
            !scope.names.contains_key(name)
                && matches!(
                    model.relation(name).map(|relation| &relation.shape),
                    Some(Shape::Binary { .. })
                )
        }
        Expr::Binary(SetOp::Product | SetOp::WithoutKeys, _, _)
        | Expr::Closure(_)
        | Expr::Map(..) => true,
        Expr::Binary(SetOp::Join, left, right) => {
            is_pair(model, left, scope) && is_pair(model, right, scope)
        }
        Expr::Binary(_, left, right) => is_pair(model, left, scope) || is_pair(model, right, scope),
        Expr::Literal(_)
        | Expr::Count(_)
        | Expr::Fold(..)
        | Expr::Arith(..)
        | Expr::Record(..)
        | Expr::Field(..)
        | Expr::Sequence(..)
        | Expr::Append(..)
        | Expr::Tail(_)
        | Expr::Take(..)
        | Expr::RemoveAt(..)
        | Expr::RemoveAll(..)
        | Expr::ReachableFrom(..)
        | Expr::Select(..)
        | Expr::Sum(..)
        | Expr::Keys(..)
        | Expr::Length(_)
        | Expr::Elements(_)
        | Expr::Index(..)
        | Expr::Variant(..)
        | Expr::Payload(..)
        | Expr::SetLiteral(_)
        | Expr::Call(..)
        | Expr::Row(..)
        | Expr::With(..)
        | Expr::Match(..)
        | Expr::Range(..)
        | Expr::Extremum(..)
        | Expr::Choose(..) => false,
    }
}

/// `none` as the empty relation of the arity it stands for: Alloy's `none`
/// is unary (review of #102).
fn alloy_as(model: &Model, expression: &Expr, scope: &AlloyScope, pair: bool) -> String {
    match expression {
        Expr::At(phase, inner) => {
            let mut scope = scope.clone();
            scope.after = *phase == Phase::After;
            alloy_as(model, inner, &scope, pair)
        }
        Expr::If(test, yes, no) => {
            let pair = pair || is_pair(model, expression, scope);
            let test = alloy_formula(model, test, scope);
            let yes = alloy_as(model, yes, scope, pair);
            let no = alloy_as(model, no, scope, pair);
            format!("({test} implies {yes} else {no})")
        }
        Expr::None if pair => "(none -> none)".into(),
        Expr::Binary(SetOp::Override, left, right) => {
            let left = alloy_as(model, left, scope, true);
            let right = alloy_as(model, right, scope, true);
            format!("(({left} - (({right}.univ) -> univ)) + {right})")
        }
        Expr::Binary(SetOp::WithoutKeys, relation, keys) => {
            let relation = alloy_as(model, relation, scope, true);
            let keys = alloy_as(model, keys, scope, false);
            format!("({relation} - ({keys} -> univ))")
        }
        // The binary context reaches the operands of a set operation, so
        // `none + none` is binary too (issue #106).
        Expr::Binary(
            operator @ (SetOp::Union
            | SetOp::SetUnion
            | SetOp::Difference
            | SetOp::SetDifference
            | SetOp::Intersection),
            left,
            right,
        ) if pair => {
            let symbol = match operator {
                SetOp::Union | SetOp::SetUnion => "+",
                SetOp::Difference | SetOp::SetDifference => "-",
                _ => "&",
            };
            format!(
                "({} {symbol} {})",
                alloy_as(model, left, scope, true),
                alloy_as(model, right, scope, true)
            )
        }
        _ => alloy_expression(model, expression, scope),
    }
}

/// The set a bound variable ranges over: its domain, or its whole sort. An
/// integer sort ranges over the scope, as in the TLA+ lowering.
fn alloy_domain(model: &Model, sort: &str, domain: Option<&Expr>, scope: &AlloyScope) -> String {
    match domain {
        Some(domain) => alloy_as(model, domain, scope, false),
        None => alloy_scope_set(model, sort).unwrap_or_else(|| format!("s_{sort}")),
    }
}

fn alloy_expression(model: &Model, expression: &Expr, scope: &AlloyScope) -> String {
    match expression {
        Expr::SetLiteral(_) => unreachable!("set literals are removed by type checking"),
        Expr::Call(..) => unreachable!("calls are removed by type checking"),
        Expr::With(..) => unreachable!("with is removed by type checking"),
        Expr::Match(..) => unreachable!("match is removed by type checking"),
        Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
        Expr::Select(variable, sort, domain, predicate) => {
            let domain = alloy_domain(model, sort, domain.as_deref(), scope);
            let mut inner = scope.clone();
            inner
                .names
                .insert(variable.clone(), format!("v_{variable}"));
            format!(
                "{{v_{variable}: {domain} | {}}}",
                alloy_formula(model, predicate, &inner)
            )
        }
        // The element no other element of the set precedes in the emitted
        // order of its sort (#320).
        Expr::Choose(sort, _, set) => {
            let set = alloy_as(model, set, scope, false);
            format!("({set} - ({set}).(World.o_{sort}))")
        }
        Expr::Closure(edges) => format!("^({})", alloy_as(model, edges, scope, true)),
        Expr::Keys(relation) => format!("({}.univ)", alloy_as(model, relation, scope, true)),
        Expr::ReachableFrom(roots, edges) => {
            let roots = alloy_as(model, roots, scope, false);
            let edges = alloy_as(model, edges, scope, true);
            format!("({roots} + (({roots}).^({edges})))")
        }
        Expr::At(..) => alloy_as(model, expression, scope, is_pair(model, expression, scope)),
        Expr::If(..) => alloy_as(model, expression, scope, false),
        Expr::None => "none".into(),
        Expr::Name(name) => {
            if let Some(bound) = scope.names.get(name) {
                bound.clone()
            } else if let Some(relation) = model.relation(name) {
                let prime = if scope.after && relation.var { "'" } else { "" };
                format!("(World.r_{name}){prime}")
            } else if model.member(name).is_some() {
                format!("e_{name}")
            } else if let Some(set) = alloy_scope_set(model, name) {
                set
            } else {
                format!("s_{name}")
            }
        }
        Expr::Binary(SetOp::Override | SetOp::WithoutKeys, ..) => {
            alloy_as(model, expression, scope, true)
        }
        Expr::Binary(operator, left, right) => {
            let symbol = match operator {
                SetOp::Union | SetOp::SetUnion => "+",
                SetOp::Difference | SetOp::SetDifference => "-",
                SetOp::Intersection => "&",
                SetOp::Product => "->",
                SetOp::Join => ".",
                SetOp::Override
                | SetOp::WithoutKeys
                | SetOp::Multiply
                | SetOp::Divide
                | SetOp::Remainder => {
                    unreachable!("handled separately")
                }
            };
            let pair = matches!(
                operator,
                SetOp::Union
                    | SetOp::SetUnion
                    | SetOp::Difference
                    | SetOp::SetDifference
                    | SetOp::Intersection
            ) && (is_pair(model, left, scope) || is_pair(model, right, scope));
            format!(
                "({} {symbol} {})",
                alloy_as(model, left, scope, pair),
                alloy_as(model, right, scope, pair)
            )
        }
        // An integer is the set of its one Alloy integer (#322).
        Expr::Count(..) | Expr::Literal(_) | Expr::Arith(..) => {
            format!("{{i: Int | i = {}}}", alloy_int(model, expression, scope))
        }
        // Both ends are one integer each (#267).
        Expr::Range(low, high) => format!(
            "{{i: Int | i >= {} and i <= {}}}",
            alloy_int(model, low, scope),
            alloy_int(model, high, scope)
        ),
        Expr::Sum(..)
        | Expr::Map(..)
        | Expr::Fold(..)
        | Expr::Record(..)
        | Expr::Field(..)
        | Expr::Sequence(..)
        | Expr::Append(..)
        | Expr::Tail(_)
        | Expr::Take(..)
        | Expr::RemoveAt(..)
        | Expr::RemoveAll(..)
        | Expr::Length(_)
        | Expr::Elements(_)
        | Expr::Index(..)
        | Expr::Variant(..)
        | Expr::Payload(..)
        | Expr::Extremum(..) => {
            unreachable!("{VALUES}")
        }
    }
}

fn alloy_formula(model: &Model, formula: &Formula, scope: &AlloyScope) -> String {
    let expression = |expression: &Expr| alloy_expression(model, expression, scope);
    match formula {
        Formula::BesideConnective(..) => {
            unreachable!("comparisons beside a connective are removed by type checking")
        }
        Formula::Compare(operator, left, right) => {
            let pair = is_pair(model, left, scope) || is_pair(model, right, scope);
            let (left, right) = (
                alloy_as(model, left, scope, pair),
                alloy_as(model, right, scope, pair),
            );
            match operator {
                Compare::In => format!("({left} in {right})"),
                Compare::NotIn => format!("(not ({left} in {right}))"),
                Compare::Equal => format!("({left} = {right})"),
                Compare::NotEqual => format!("(not ({left} = {right}))"),
            }
        }
        Formula::Ints(operator, left, right) => {
            let int = |int: &Int| match int {
                Int::Count(counted) => format!("#{}", expression(counted)),
                Int::Literal(value) => value.to_string(),
                Int::Value(value) => alloy_int(model, value, scope),
                Int::LocatedValue(..) => {
                    unreachable!("located values are removed by type checking")
                }
            };
            let symbol = match operator {
                IntCompare::Less => "<",
                IntCompare::LessEqual => "<=",
                IntCompare::Greater => ">",
                IntCompare::GreaterEqual => ">=",
                IntCompare::Equal => "=",
                IntCompare::NotEqual => "!=",
            };
            format!("({} {symbol} {})", int(left), int(right))
        }
        Formula::Mult(mult, counted) => format!("({} {})", alloy_mult(*mult), expression(counted)),
        Formula::Empty(counted) => format!("(no {})", expression(counted)),
        Formula::HasTag(..) => unreachable!("{VALUES}"),
        Formula::Not(inner) => format!("(not {})", alloy_formula(model, inner, scope)),
        Formula::And(parts) if parts.is_empty() => "(no none)".into(),
        Formula::And(parts) => format!(
            "({})",
            parts
                .iter()
                .map(|part| alloy_formula(model, part, scope))
                .collect::<Vec<_>>()
                .join(" and ")
        ),
        Formula::Or(left, right) => format!(
            "({} or {})",
            alloy_formula(model, left, scope),
            alloy_formula(model, right, scope)
        ),
        Formula::Implies(left, right) => format!(
            "({} implies {})",
            alloy_formula(model, left, scope),
            alloy_formula(model, right, scope)
        ),
        Formula::Quantified(quantifier, variable, sig, domain, body) => {
            let domain = alloy_domain(model, sig, domain.as_deref(), scope);
            let mut inner = scope.clone();
            inner
                .names
                .insert(variable.clone(), format!("v_{variable}"));
            let word = match quantifier {
                Quantifier::All => "all",
                Quantifier::Some => "some",
            };
            format!(
                "({word} v_{variable}: {domain} | {})",
                alloy_formula(model, body, &inner)
            )
        }
    }
}

/// How many operands or bound names are written side by side.
const TLA_GROUP: usize = 16;

/// The union of `sets`. TLA+ tools bound how deep a chain of operators is, so
/// a long one is written as groups.
fn tla_union(sets: Vec<String>) -> String {
    if sets.len() <= 2 * TLA_GROUP {
        return sets.join(" \\cup ");
    }
    let groups = sets.chunks(TLA_GROUP);
    tla_union(
        groups
            .map(|group| format!("({})", group.join(" \\cup ")))
            .collect(),
    )
}

/// TLC needs portable integers and materializable structured domains.
fn tla_refinement(clause: &crate::Refinement) -> String {
    let operand = |value: &crate::RefinementOperand| match value {
        crate::RefinementOperand::Field(path) => path
            .iter()
            .fold("v".to_owned(), |value, field| format!("{value}.f_{field}")),
        crate::RefinementOperand::Literal(n) => n.to_string(),
    };
    let op = match clause.symbol() {
        "<=" => "=<",
        "!=" => "#",
        op => op,
    };
    format!("{} {op} {}", operand(&clause.left), operand(&clause.right))
}

pub fn tla_supports(model: &Model) -> Result<(), String> {
    let limit = i64::from(i32::MAX);
    validate_integer_bounds(model, -limit..=limit).map_err(|error| error.message)?;
    for record in &model.records {
        for clause in &record.refinements {
            for operand in [&clause.left, &clause.right] {
                if let crate::RefinementOperand::Literal(n) = operand
                    && !(-limit..=limit).contains(n)
                {
                    return Err(format!(
                        "{}: where literal {n} exceeds the TLA+ integer range",
                        record.name
                    ));
                }
            }
        }
    }
    if (model.has_structures() || model.has_refinements())
        && let domains = model.value_domains().map_err(|error| error.message)?
        && let listed = tla_listed_sorts(model, &domains)
        && let Some(domain) = domains
            .into_iter()
            .find(|domain| !domain.enumerable() && listed.contains(domain.kind.name()))
    {
        return Err(format!(
            "{} exceeds the TLA+ value materialization limit{}",
            domain.kind.name(),
            domain.allowing()
        ));
    }
    // `\E p \in S` would bind a member outside the scope that the other
    // checkers drop (#321).
    match idealis_semantics::parameter_domain_outside_scope(model) {
        Some(reason) => Err(reason),
        None => Ok(()),
    }
}

/// The value types whose whole domain the TLA+ lowering lists, with every
/// value type they contain (issue #262). The checker lists `s_T` where it
/// binds a variable over it (parameters, quantifiers, `select`), where an
/// unpinned relation chooses its first value, and where it tests a `var`
/// against its domain in every state: membership in a sequence or variant
/// domain, a set built by a map, enumerates it. A `rel` pinned to one value
/// is tested once, through `m_T` when its type is large. Refined types are
/// always listed, since `T_r` tests their relations against `s_T`.
fn tla_listed_sorts<'a>(
    model: &'a Model,
    domains: &[idealis_syntax::ValueDomain<'a>],
) -> std::collections::BTreeSet<&'a str> {
    fn formula<'a>(model: &'a Model, value: &'a Formula, sorts: &mut Vec<&'a str>) {
        match value {
            Formula::BesideConnective(..) => {
                unreachable!("comparisons beside a connective are removed by type checking")
            }
            Formula::Compare(_, left, right) => {
                expression(model, left, sorts);
                expression(model, right, sorts);
            }
            Formula::Ints(_, left, right) => {
                for side in [left, right] {
                    match side {
                        Int::Count(value) | Int::Value(value) | Int::LocatedValue(value, _) => {
                            expression(model, value, sorts)
                        }
                        Int::Literal(_) => {}
                    }
                }
            }
            Formula::Mult(_, value) | Formula::Empty(value) | Formula::HasTag(value, _) => {
                expression(model, value, sorts)
            }
            Formula::Not(inner) => formula(model, inner, sorts),
            Formula::And(parts) => parts.iter().for_each(|part| formula(model, part, sorts)),
            Formula::Or(left, right) | Formula::Implies(left, right) => {
                formula(model, left, sorts);
                formula(model, right, sorts);
            }
            Formula::Quantified(_, _, sort, domain, body) => {
                match domain {
                    Some(domain) => expression(model, domain, sorts),
                    None => sorts.push(sort),
                }
                formula(model, body, sorts);
            }
        }
    }
    fn expression<'a>(model: &'a Model, value: &'a Expr, sorts: &mut Vec<&'a str>) {
        match value {
            // A value type named as a set is its whole domain.
            Expr::Name(name) => {
                if model.relation(name).is_none() && model.is_value(name) {
                    sorts.push(name);
                }
            }
            Expr::None | Expr::Literal(_) => {}
            Expr::If(condition, yes, no) => {
                formula(model, condition, sorts);
                expression(model, yes, sorts);
                expression(model, no, sorts);
            }
            Expr::Select(_, sort, domain, predicate) => {
                match domain {
                    Some(domain) => expression(model, domain, sorts),
                    None => sorts.push(sort),
                }
                formula(model, predicate, sorts);
            }
            Expr::Record(_, values)
            | Expr::Sequence(_, values)
            | Expr::SetLiteral(values)
            | Expr::Call(_, values) => values
                .iter()
                .for_each(|value| expression(model, value, sorts)),
            Expr::With(..) => unreachable!("with is removed by type checking"),
            Expr::Match(..) => unreachable!("match is removed by type checking"),
            Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
            Expr::Fold(fold) => {
                for part in [&fold.domain, &fold.init, &fold.body] {
                    expression(model, part, sorts);
                }
            }
            Expr::Binary(_, left, right)
            | Expr::Sum(_, _, left, right)
            | Expr::Map(_, _, left, right)
            | Expr::Arith(_, left, right)
            | Expr::Range(left, right)
            | Expr::Append(left, right)
            | Expr::Take(left, right)
            | Expr::RemoveAt(left, right)
            | Expr::RemoveAll(left, right)
            | Expr::ReachableFrom(left, right)
            | Expr::Index(left, right) => {
                expression(model, left, sorts);
                expression(model, right, sorts);
            }
            Expr::Count(inner)
            | Expr::Field(inner, _)
            | Expr::Tail(inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Length(inner)
            | Expr::Elements(inner)
            | Expr::Variant(_, Some(inner))
            | Expr::Payload(inner, _)
            | Expr::Extremum(_, inner)
            | Expr::Choose(_, _, inner)
            | Expr::At(_, inner) => expression(model, inner, sorts),
            Expr::Variant(_, None) => {}
        }
    }
    let mut sorts: Vec<&str> = Vec::new();
    for action in &model.actions {
        sorts.extend(action.params.iter().map(|(_, sort)| sort.as_str()));
        action
            .guards
            .iter()
            .for_each(|guard| formula(model, guard, &mut sorts));
        for (_, value) in &action.assignments {
            expression(model, value, &mut sorts);
        }
    }
    for check in &model.temporal {
        sorts.extend(check.params.iter().map(|(_, sort)| sort.as_str()));
        formula(model, &check.formula, &mut sorts);
        if let Some(trigger) = &check.trigger {
            formula(model, trigger, &mut sorts);
        }
    }
    for value in model
        .facts
        .iter()
        .chain(&model.init)
        .chain(model.checks.iter().flat_map(Check::formulas))
        .chain(model.transitions.iter().flat_map(|check| &check.formulas))
    {
        formula(model, value, &mut sorts);
    }
    for (_, value) in &model.derivations {
        expression(model, value, &mut sorts);
    }
    let fixed = fixed_initial_values(model);
    for relation in &model.relations {
        let pinned = !relation.var && fixed.contains_key(relation.name.as_str());
        match &relation.shape {
            Shape::Unary { sig, .. } if !pinned => sorts.push(sig),
            Shape::Unary { .. } => {}
            // `T_r` bounds the multiplicity over every key.
            Shape::Binary { from, to, .. } => {
                sorts.push(from);
                if !pinned {
                    sorts.push(to);
                }
            }
        }
    }
    let mut refined: std::collections::BTreeSet<&str> = model
        .ranges
        .iter()
        .map(|range| range.name.as_str())
        .collect();
    for domain in domains {
        let ty = domain.kind;
        let own = matches!(ty, idealis_syntax::ValueType::Record(record) if !record.refinements.is_empty());
        if own || ty.children().iter().any(|sort| refined.contains(sort)) {
            refined.insert(ty.name());
        }
    }
    let children: BTreeMap<&str, Vec<&str>> = domains
        .iter()
        .map(|domain| (domain.kind.name(), domain.kind.children()))
        .collect();
    sorts.extend(refined);
    let mut listed = std::collections::BTreeSet::new();
    while let Some(sort) = sorts.pop() {
        if listed.insert(sort) {
            sorts.extend(children.get(sort).into_iter().flatten());
        }
    }
    listed
}

/// A TLA+ module and TLC configuration checking one check of the model. No
/// TLA+ formula asks an `always reachable` check: see [`to_tla_goal`].
pub fn to_tla(model: &Model, check: &str) -> Result<(String, String), Error> {
    if goal(model, check).is_some() {
        return Err(Error::kind(format!(
            "{check}: no TLA+ formula asks an always reachable property"
        )));
    }
    not_skipped(model, check)?;
    lower_tla(model, check, None, &[])
}

/// A TLA+ module of an `always reachable` check (#441) and what it asks.
pub struct GoalTla {
    pub source: String,
    /// Names, for each of `asked` in order, the invariant `Goal_N`, the
    /// condition to reach, and `LeftOut_N` after it where the check has an
    /// `unless` (#442). They are the goals of a search that keeps the state
    /// graph (`SafetyProgram::check_always_reachable`), not conditions of
    /// every state, so TLC cannot answer the check from them.
    pub config: String,
    /// The values of the parameters each question is about (#443), in the
    /// order of their types: one question without values for a check without
    /// parameters.
    pub asked: Vec<Vec<(String, Data)>>,
    pub leaves_out: bool,
}

/// The most values of its parameters an `always reachable` check lowers to
/// TLA+ for: each is a formula of its own.
const MAX_ASKED: usize = 4096;

pub fn to_tla_goal(model: &Model, check: &str) -> Result<GoalTla, Error> {
    let Some(goal) = goal(model, check) else {
        return Err(Error::kind(format!(
            "{check} is not an always reachable property"
        )));
    };
    not_skipped(model, check)?;
    asks_few(model, goal).map_err(Error::kind)?;
    let asked = crate::reference::arguments(model, &goal.params, MAX_ASKED).expect("counted above");
    let (source, config) = lower_tla(model, check, None, &asked)?;
    Ok(GoalTla {
        source,
        config,
        asked,
        leaves_out: goal.unless.is_some(),
    })
}

/// Whether [`to_tla_goal`] lowers the check of a model that `tla_supports`,
/// or why not.
pub fn tla_goal_supports(model: &Model, check: &str) -> Result<(), String> {
    goal(model, check).map_or(Ok(()), |goal| asks_few(model, goal))
}

fn asks_few(model: &Model, goal: &Check) -> Result<(), String> {
    let count = crate::reference::argument_count(model, &goal.params);
    if count.is_some_and(|count| count <= MAX_ASKED) {
        return Ok(());
    }
    Err(format!(
        "{} asks about {} values of its parameters; the TLA+ lowering takes at most {MAX_ASKED}",
        goal.name,
        count.map_or("too many".into(), |count| count.to_string())
    ))
}

fn goal<'a>(model: &'a Model, name: &str) -> Option<&'a Check> {
    (model.checks.iter())
        .find(|check| check.name == name && check.kind == CheckKind::AlwaysReachable)
}

/// A property the config the model was lowered from does not select (#283)
/// is not lowered: there is no question to check.
fn not_skipped(model: &Model, check: &str) -> Result<(), Error> {
    match model.skipped(check) {
        Some(reason) if model.is_property(check) => {
            Err(Error::kind(format!("{check} is not checked: {reason}")))
        }
        _ => Ok(()),
    }
}

/// One transition label and the exact source command it represents.
pub struct GroundAction {
    pub label: String,
    pub action: String,
    pub args: Vec<(String, Data)>,
}

/// A temporal lowering that retains the identities of concrete action instances.
pub struct TemporalWitnessTla {
    pub source: String,
    pub config: String,
    pub actions: Vec<GroundAction>,
}

pub fn to_tla_temporal_witness(model: &Model, check: &str) -> Result<TemporalWitnessTla, Error> {
    not_skipped(model, check)?;
    tla_supports(model).map_err(Error::kind)?;
    if !model.temporal.iter().any(|property| property.name == check) {
        return Err(Error::kind(format!("no temporal property {check}")));
    }
    let machine = Machine::new(model).map_err(Error::kind)?;
    let mut actions = Vec::new();
    // The explicit compiler accepts 4096 branches. The generated Next has
    // three additional branches for unchanged and invalid states.
    const MAX_ACTIONS: usize = 4093;
    for (index, action) in model.actions.iter().enumerate() {
        let arguments = machine
            .action_arguments(action, MAX_ACTIONS - actions.len())
            .ok_or_else(|| {
                Error::kind("temporal witness exceeds the explicit action branch limit")
            })?;
        for (instance, args) in arguments.into_iter().enumerate() {
            let label = if args.is_empty() {
                format!("a_{}", action.name)
            } else {
                format!("Witness_{index}_{instance}")
            };
            actions.push(GroundAction {
                label,
                action: action.name.clone(),
                args,
            });
        }
    }
    let (source, config) = lower_tla(model, check, Some(&actions), &[])?;
    Ok(TemporalWitnessTla {
        source,
        config,
        actions,
    })
}

fn lower_tla(
    model: &Model,
    check: &str,
    grounded: Option<&[GroundAction]>,
    asked: &[Vec<(String, Data)>],
) -> Result<(String, String), Error> {
    tla_supports(model).map_err(Error::kind)?;
    let target = if check == DECLARATIONS {
        Target::Declarations
    } else if check == SCOPE {
        Target::Scope
    } else if let Some(property) = model.transitions.iter().find(|p| p.name == check) {
        Target::Transition(property)
    } else if let Some(obligation) = model.temporal.iter().find(|p| p.name == check) {
        Target::Temporal(obligation)
    } else if let Some(goal) = goal(model, check) {
        Target::Goal(goal, asked)
    } else {
        Target::Check(
            model
                .checks
                .iter()
                .find(|candidate| candidate.name == check)
                .ok_or_else(|| Error::kind(format!("no check {check}")))?,
        )
    };
    // `unless` is a safety property: an invariant over the states with its
    // monitor (#323).
    let weak_until = matches!(
        target,
        Target::Temporal(TemporalCheck {
            until: Some(Until { strong: false, .. }),
            ..
        })
    );
    let config = match target {
        Target::Temporal(_) | Target::Transition(_) if !weak_until => {
            format!("SPECIFICATION Spec\nPROPERTY {}\n", alloy_label(check))
        }
        Target::Goal(goal, asked) => {
            let mut config = "INIT Init\nNEXT Next\n".to_owned();
            for number in 0..asked.len() {
                config.push_str(&format!("INVARIANT Goal_{number}\n"));
                if goal.unless.is_some() {
                    config.push_str(&format!("INVARIANT LeftOut_{number}\n"));
                }
            }
            config
        }
        _ => format!("INIT Init\nNEXT Next\nINVARIANT {}\n", alloy_label(check)),
    };
    let mut emitter = Tla {
        model,
        fresh: 0,
        after: false,
        folds: false,
        carried: BTreeSet::new(),
        shared: std::collections::HashMap::new(),
        until: false,
    };
    Ok((emitter.module(target, grounded), config))
}

enum Target<'a> {
    Declarations,
    Scope,
    Check(&'a Check),
    /// An `always reachable` check and the values it asks about.
    Goal(&'a Check, &'a [Vec<(String, Data)>]),
    Temporal(&'a TemporalCheck),
    Transition(&'a TransitionCheck),
}

/// The non-leaf subexpressions that occur more than once in an action's
/// guards and updates and read no variable bound inside the action, smallest
/// first, so a definition can name the ones it contains.
fn repeated_expressions(action: &Action) -> Vec<&Expr> {
    #[derive(Default)]
    struct Walk<'a> {
        binders: std::collections::BTreeSet<&'a str>,
        seen: std::collections::HashMap<String, (&'a Expr, usize)>,
    }
    impl<'a> Walk<'a> {
        fn formula(&mut self, value: &'a Formula) {
            match value {
                Formula::BesideConnective(..) => {
                    unreachable!("comparisons beside a connective are removed by type checking")
                }
                Formula::Compare(_, left, right) => {
                    self.expression(left);
                    self.expression(right);
                }
                Formula::Ints(_, left, right) => {
                    for side in [left, right] {
                        match side {
                            Int::Count(value) | Int::Value(value) | Int::LocatedValue(value, _) => {
                                self.expression(value)
                            }
                            Int::Literal(_) => {}
                        }
                    }
                }
                Formula::Mult(_, value) | Formula::Empty(value) | Formula::HasTag(value, _) => {
                    self.expression(value)
                }
                Formula::Not(inner) => self.formula(inner),
                Formula::And(parts) => parts.iter().for_each(|part| self.formula(part)),
                Formula::Or(left, right) | Formula::Implies(left, right) => {
                    self.formula(left);
                    self.formula(right);
                }
                Formula::Quantified(_, variable, _, domain, body) => {
                    self.binders.insert(variable);
                    if let Some(domain) = domain {
                        self.expression(domain);
                    }
                    self.formula(body);
                }
            }
        }
        fn expression(&mut self, value: &'a Expr) {
            if !matches!(
                value,
                Expr::Name(_) | Expr::None | Expr::Literal(_) | Expr::Variant(_, None)
            ) {
                self.seen
                    .entry(format!("{value:?}"))
                    .or_insert((value, 0))
                    .1 += 1;
            }
            match value {
                Expr::Name(_) | Expr::None | Expr::Literal(_) | Expr::Variant(_, None) => {}
                Expr::Call(..) => unreachable!("calls are removed by type checking"),
                Expr::With(..) => unreachable!("with is removed by type checking"),
                Expr::Match(..) => unreachable!("match is removed by type checking"),
                Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
                Expr::SetLiteral(values) | Expr::Record(_, values) | Expr::Sequence(_, values) => {
                    values.iter().for_each(|value| self.expression(value))
                }
                Expr::If(condition, yes, no) => {
                    self.formula(condition);
                    self.expression(yes);
                    self.expression(no);
                }
                Expr::Select(variable, _, domain, predicate) => {
                    self.binders.insert(variable);
                    if let Some(domain) = domain {
                        self.expression(domain);
                    }
                    self.formula(predicate);
                }
                Expr::Sum(variable, _, domain, body) | Expr::Map(variable, _, domain, body) => {
                    self.binders.insert(variable);
                    self.expression(domain);
                    self.expression(body);
                }
                Expr::Fold(fold) => {
                    self.binders.insert(&fold.element);
                    self.binders.insert(&fold.accumulator);
                    self.expression(&fold.domain);
                    self.expression(&fold.init);
                    self.expression(&fold.body);
                }
                Expr::Binary(_, left, right)
                | Expr::Arith(_, left, right)
                | Expr::Append(left, right)
                | Expr::Take(left, right)
                | Expr::RemoveAt(left, right)
                | Expr::RemoveAll(left, right)
                | Expr::ReachableFrom(left, right)
                | Expr::Index(left, right)
                | Expr::Range(left, right) => {
                    self.expression(left);
                    self.expression(right);
                }
                Expr::Count(inner)
                | Expr::Field(inner, _)
                | Expr::Tail(inner)
                | Expr::Keys(inner)
                | Expr::Closure(inner)
                | Expr::Length(inner)
                | Expr::Elements(inner)
                | Expr::Variant(_, Some(inner))
                | Expr::Payload(inner, _)
                | Expr::Extremum(_, inner)
                | Expr::Choose(_, _, inner)
                | Expr::At(_, inner) => self.expression(inner),
            }
        }
    }
    /// The names an expression reads that it does not bind, and whether it
    /// reads the state before or after the step.
    fn free(
        value: &Expr,
        bound: &mut Vec<String>,
        out: &mut std::collections::BTreeSet<String>,
    ) -> bool {
        fn formula(
            value: &Formula,
            bound: &mut Vec<String>,
            out: &mut std::collections::BTreeSet<String>,
        ) -> bool {
            match value {
                Formula::BesideConnective(..) => {
                    unreachable!("comparisons beside a connective are removed by type checking")
                }
                Formula::Compare(_, left, right) => {
                    free(left, bound, out) | free(right, bound, out)
                }
                Formula::Ints(_, left, right) => {
                    [left, right].into_iter().fold(false, |at, side| {
                        at | match side {
                            Int::Count(value) | Int::Value(value) | Int::LocatedValue(value, _) => {
                                free(value, bound, out)
                            }
                            Int::Literal(_) => false,
                        }
                    })
                }
                Formula::Mult(_, value) | Formula::Empty(value) | Formula::HasTag(value, _) => {
                    free(value, bound, out)
                }
                Formula::Not(inner) => formula(inner, bound, out),
                Formula::And(parts) => parts
                    .iter()
                    .fold(false, |at, part| at | formula(part, bound, out)),
                Formula::Or(left, right) | Formula::Implies(left, right) => {
                    formula(left, bound, out) | formula(right, bound, out)
                }
                Formula::Quantified(_, variable, _, domain, body) => {
                    let at = domain
                        .as_ref()
                        .is_some_and(|domain| free(domain, bound, out));
                    bound.push(variable.clone());
                    let inside = formula(body, bound, out);
                    bound.pop();
                    at | inside
                }
            }
        }
        match value {
            Expr::Call(..) => unreachable!("calls are removed by type checking"),
            Expr::With(..) => unreachable!("with is removed by type checking"),
            Expr::Match(..) => unreachable!("match is removed by type checking"),
            Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
            Expr::Name(name) => {
                if !bound.contains(name) {
                    out.insert(name.clone());
                }
                false
            }
            Expr::None | Expr::Literal(_) | Expr::Variant(_, None) => false,
            Expr::At(..) => true,
            Expr::SetLiteral(values) | Expr::Record(_, values) | Expr::Sequence(_, values) => {
                values
                    .iter()
                    .fold(false, |at, value| at | free(value, bound, out))
            }
            Expr::If(condition, yes, no) => {
                formula(condition, bound, out) | free(yes, bound, out) | free(no, bound, out)
            }
            Expr::Select(variable, _, domain, predicate) => {
                let at = domain
                    .as_ref()
                    .is_some_and(|domain| free(domain, bound, out));
                bound.push(variable.clone());
                let inside = formula(predicate, bound, out);
                bound.pop();
                at | inside
            }
            Expr::Sum(variable, _, domain, body) | Expr::Map(variable, _, domain, body) => {
                let at = free(domain, bound, out);
                bound.push(variable.clone());
                let inside = free(body, bound, out);
                bound.pop();
                at | inside
            }
            Expr::Fold(fold) => {
                let at = free(&fold.domain, bound, out) | free(&fold.init, bound, out);
                bound.extend([fold.element.clone(), fold.accumulator.clone()]);
                let inside = free(&fold.body, bound, out);
                bound.truncate(bound.len() - 2);
                at | inside
            }
            Expr::Binary(_, left, right)
            | Expr::Arith(_, left, right)
            | Expr::Append(left, right)
            | Expr::Take(left, right)
            | Expr::RemoveAt(left, right)
            | Expr::RemoveAll(left, right)
            | Expr::ReachableFrom(left, right)
            | Expr::Index(left, right)
            | Expr::Range(left, right) => free(left, bound, out) | free(right, bound, out),
            Expr::Count(inner)
            | Expr::Field(inner, _)
            | Expr::Tail(inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Length(inner)
            | Expr::Elements(inner)
            | Expr::Variant(_, Some(inner))
            | Expr::Payload(inner, _)
            | Expr::Extremum(_, inner)
            | Expr::Choose(_, _, inner) => free(inner, bound, out),
        }
    }
    let mut walk = Walk::default();
    action.guards.iter().for_each(|guard| walk.formula(guard));
    action
        .assignments
        .iter()
        .for_each(|(_, value)| walk.expression(value));
    let mut repeated: Vec<(usize, String, &Expr)> = walk
        .seen
        .into_iter()
        .filter(|(_, (_, count))| *count > 1)
        .filter_map(|(text, (value, _))| {
            let mut names = std::collections::BTreeSet::new();
            let after = free(value, &mut Vec::new(), &mut names);
            (!after
                && names
                    .iter()
                    .all(|name| !walk.binders.contains(name.as_str())))
            .then_some((text.len(), text, value))
        })
        .collect();
    // A subexpression's text is shorter than the text that contains it, so
    // each definition only reads those before it. Equal sizes are ordered by
    // their text, not by the map's order, so that the names and the order
    // of the definitions are the same on every run (#331).
    repeated.sort_by(|(size, text, _), (other_size, other_text, _)| {
        (size, text).cmp(&(other_size, other_text))
    });
    repeated.into_iter().map(|(_, _, value)| value).collect()
}

struct Tla<'a> {
    model: &'a Model,
    fresh: usize,
    after: bool,
    /// Whether a sum over values uses the recursive fold (#242).
    folds: bool,
    /// The relations that the folds around the expression carry (#440). A
    /// name in scope is a set otherwise.
    carried: BTreeSet<String>,
    /// Subexpressions of the action being lowered that its `LET` defines,
    /// by their `Debug` text: the name and arity of each definition.
    shared: std::collections::HashMap<String, (String, Arity)>,
    /// Whether each step also updates the monitor of an `until` or `unless`
    /// question (#323).
    until: bool,
}

/// Adds `value * count` over a set of integer pairs `<<value, count>>`: a
/// sum over a set of values, whose elements cannot be listed like atoms
/// (#242). The count keeps equal terms of different elements apart.
const SUM_FOLD: &str = "RECURSIVE idealis_sum(_)\n\
idealis_sum(pairs) == IF pairs = {} THEN 0 ELSE LET first == CHOOSE pair \\in pairs : TRUE IN first[1] * first[2] + idealis_sum(pairs \\ {first})\n";
#[derive(Clone, Copy, PartialEq, Eq)]
enum Arity {
    Any,
    Set,
    Pair,
}

impl Tla<'_> {
    fn module(&mut self, check: Target<'_>, grounded: Option<&[GroundAction]>) -> String {
        let model = self.model;
        let mut out = format!(
            "---- MODULE {} ----\nEXTENDS Integers, FiniteSets{}\n",
            model.name,
            if model.sequences.is_empty() {
                ""
            } else {
                ", Sequences"
            }
        );
        let mut variables: Vec<String> = model
            .relations
            .iter()
            .map(|relation| format!("r_{}", relation.name))
            .collect();
        let observes_step = matches!(check, Target::Transition(_));
        if observes_step {
            variables.push("idealis_tick".into());
        }
        // Represent the sole state of a relation-free model in TLA+.
        let unit_state = variables.is_empty();
        if unit_state {
            variables.push("idealis_unit".into());
        }
        let until = match &check {
            Target::Temporal(obligation) => {
                obligation.until.as_ref().map(|until| (*obligation, until))
            }
            _ => None,
        };
        if until.is_some() {
            out.push_str(&format!(
                "VARIABLES {}, {UNTIL_MONITOR}\n",
                variables.join(", ")
            ));
        } else {
            out.push_str(&format!("VARIABLES {}\n", variables.join(", ")));
        }
        for sig in &model.sigs {
            let atoms: Vec<String> = model
                .sig_atom_names(sig)
                .iter()
                .map(|name| format!("\"{name}\""))
                .collect();
            out.push_str(&format!("s_{sig} == {{{}}}\n", atoms.join(", ")));
        }
        for (name, members) in &model.enums {
            // "Enum.Member": generated sig atoms have no dot, so an enum
            // member never equals one (review of #103).
            let atoms: Vec<String> = members
                .iter()
                .map(|member| format!("\"{name}.{member}\""))
                .collect();
            out.push_str(&format!("s_{name} == {{{}}}\n", atoms.join(", ")));
        }
        for (name, children) in &model.sums {
            let parts: Vec<String> = children.iter().map(|child| format!("s_{child}")).collect();
            out.push_str(&format!("s_{name} == {}\n", parts.join(" \\cup ")));
        }
        // Values (plan 0103): the scope's integers, and records over their
        // fields' sorts. Both bound only the enumeration; arithmetic leaves
        // them, which InScope detects.
        if let Some((low, high)) = model.scope.ints {
            out.push_str(&format!("s_{INT} == {low}..{high}\n"));
            if model.uses_nat() {
                out.push_str(&format!("s_{NAT} == {}..{high}\n", low.max(0)));
            }
        }
        // A range sort is the TLA+ interval itself (#271). It is a sort like
        // a signature's, so T_r tests a relation over it against its domain
        // and a stored integer outside it breaks the declaration.
        for range in &model.ranges {
            let (low, high) = model
                .range_bounds(&range.name)
                .expect("a checked model fixes its range ends");
            out.push_str(&format!("s_{} == {low}..{high}\n", range.name));
        }
        use idealis_syntax::ValueType;
        // s_ sorts constrain enumeration and declarations; u_ sorts retain
        // just the integer scope for diagnostics on the attempted successor.
        let mut refined_sorts = std::collections::BTreeSet::new();
        // Types beyond the materialization limit, which only pinned rels hold
        // (`tla_supports`). `m_T` tests membership without listing `s_T`.
        let mut large = std::collections::BTreeSet::new();
        let member = |large: &std::collections::BTreeSet<&str>, sort: &str, value: &str| {
            if large.contains(sort) {
                format!("m_{sort}({value})")
            } else {
                format!("{value} \\in s_{sort}")
            }
        };
        // Whether `v` is a value of a type, by a test of each part.
        let members = |ty: ValueType<'_>, member: &dyn Fn(&str, &str) -> String| match ty {
            ValueType::Record(record) if record.fields.is_empty() => "TRUE".to_owned(),
            ValueType::Record(record) => record
                .fields
                .iter()
                .map(|(field, sort)| member(sort, &format!("v.f_{field}")))
                .collect::<Vec<_>>()
                .join(" /\\ "),
            ValueType::Sequence(seq) => format!(
                "Len(v) =< {} /\\ (\\A i \\in 1..Len(v) : {})",
                seq.max,
                member(&seq.element, "v[i]")
            ),
            ValueType::Variant(variant) => variant
                .cases
                .iter()
                .map(|case| match case.payload.as_deref() {
                    Some(sort) => format!(
                        "(DOMAIN v = {{\"{0}\"}} /\\ {1})",
                        case.tag,
                        member(sort, &format!("v[\"{}\"]", case.tag))
                    ),
                    None => format!("v = {}", Self::tagged_value(&case.tag, "\"\"")),
                })
                .collect::<Vec<_>>()
                .join(" \\/ "),
        };
        for value in model.value_domains().expect("checked value types") {
            let ty = value.kind;
            if !value.enumerable() {
                let test = members(ty, &|sort, value| member(&large, sort, value));
                out.push_str(&format!("m_{}(v) == {test}\n", ty.name()));
                large.insert(ty.name());
            }
            let children = ty.children();
            let own = match ty {
                ValueType::Record(record) => record.refinements.as_slice(),
                _ => &[],
            };
            let mut domain = |raw| {
                let sort_name = |sort| {
                    let prefix = if raw && refined_sorts.contains(sort) {
                        "u"
                    } else {
                        "s"
                    };
                    format!("{prefix}_{sort}")
                };
                match ty {
                    ValueType::Record(record) => {
                        let fields = record
                            .fields
                            .iter()
                            .map(|(field, sort)| {
                                format!("f_{field} : {}", sort_name(sort.as_str()))
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!("[{fields}]")
                    }
                    ValueType::Sequence(seq) => tla_union(
                        (0..=seq.max)
                            .map(|len| self.tuples(&vec![sort_name(seq.element.as_str()); len]))
                            .collect(),
                    ),
                    ValueType::Variant(variant) => tla_union(
                        (variant.cases.iter())
                            .map(|case| {
                                self.tagged(&case.tag, case.payload.as_deref().map(sort_name))
                            })
                            .collect(),
                    ),
                }
            };
            let filtered = domain(false);
            let filtered = if own.is_empty() {
                filtered
            } else {
                let predicate = own
                    .iter()
                    .map(tla_refinement)
                    .collect::<Vec<_>>()
                    .join(" /\\ ");
                format!("{{v \\in {filtered} : {predicate}}}")
            };
            let name = ty.name();
            out.push_str(&format!("s_{name} == {filtered}\n"));
            if model.holds_range(name) {
                // An integer outside a field's range breaks the declaration,
                // inside the scope or not, and no set lists those integers:
                // `w_T` tests the scope of the other parts (#385).
                let test = members(ty, &|sort, value| {
                    if model.range(sort).is_some() {
                        "TRUE".to_owned()
                    } else if model.holds_range(sort) {
                        format!("w_{sort}({value})")
                    } else if refined_sorts.contains(sort) {
                        format!("{value} \\in u_{sort}")
                    } else {
                        format!("{value} \\in s_{sort}")
                    }
                });
                out.push_str(&format!("w_{name}(v) == {test}\n"));
                refined_sorts.insert(name);
            } else if !own.is_empty() || children.iter().any(|sort| refined_sorts.contains(sort)) {
                out.push_str(&format!("u_{name} == {}\n", domain(true)));
                refined_sorts.insert(name);
            }
        }
        for relation in &model.relations {
            let (domain, shape) = match &relation.shape {
                Shape::Unary { sig, mult } => (
                    format!("s_{sig}"),
                    match mult {
                        Mult::Set => "TRUE".to_owned(),
                        Mult::Lone => "Cardinality(V) =< 1".to_owned(),
                        Mult::One => "Cardinality(V) = 1".to_owned(),
                        Mult::Some => "Cardinality(V) >= 1".to_owned(),
                    },
                ),
                Shape::Binary { from, to, mult } => {
                    let count = "Cardinality({t \\in V : t[1] = a})";
                    let bound = match mult {
                        Mult::Set => None,
                        Mult::Lone => Some(format!("{count} =< 1")),
                        Mult::One => Some(format!("{count} = 1")),
                        Mult::Some => Some(format!("{count} >= 1")),
                    };
                    (
                        product(&format!("s_{from}"), &format!("s_{to}"), 0),
                        bound.map_or("TRUE".to_owned(), |bound| {
                            format!("\\A a \\in s_{from} : {bound}")
                        }),
                    )
                }
            };
            out.push_str(&format!("D_{} == {domain}\n", relation.name));
            // Values are typed statically; their range is InScope's.
            let target = match &relation.shape {
                Shape::Unary { sig, .. } => sig,
                Shape::Binary { to, .. } => to,
            };
            if let Shape::Binary { from, to, .. } = &relation.shape
                && model.is_value(from)
            {
                // A record key holds integers, so each side is tested apart
                // (#385): T_r keeps the declarations, InScope the scope.
                let name = &relation.name;
                let mut tests: Vec<String> = [(from, 1), (to, 2)]
                    .into_iter()
                    .filter(|(sort, _)| {
                        !model.is_value(sort) || refined_sorts.contains(sort.as_str())
                    })
                    .map(|(sort, column)| format!("(\\A t \\in V : t[{column}] \\in s_{sort})"))
                    .collect();
                tests.push(shape);
                out.push_str(&format!("T_{name}(V) == {}\n", tests.join(" /\\ ")));
            } else if model.is_value(target) {
                let name = &relation.name;
                if refined_sorts.contains(target.as_str()) {
                    if !model.holds_range(target) {
                        let domain = match &relation.shape {
                            Shape::Unary { .. } => format!("u_{target}"),
                            Shape::Binary { from, .. } => {
                                product(&format!("s_{from}"), &format!("u_{target}"), 0)
                            }
                        };
                        out.push_str(&format!("U_{name} == {domain}\n"));
                    }
                    out.push_str(&format!(
                        "T_{name}(V) == V \\subseteq D_{name} /\\ {shape}\n"
                    ));
                } else if let Shape::Binary { from, .. } = &relation.shape
                    && model.range(from).is_some()
                {
                    // A key outside a range sort breaks the declaration;
                    // only the value's range is InScope's (#271).
                    out.push_str(&format!(
                        "T_{name}(V) == (\\A t \\in V : t[1] \\in s_{from}) /\\ {shape}\n"
                    ));
                } else {
                    out.push_str(&format!("T_{name}(V) == {shape}\n"));
                }
            } else {
                out.push_str(&format!(
                    "T_{}(V) == V \\subseteq D_{} /\\ {shape}\n",
                    relation.name, relation.name
                ));
            }
        }
        let empty = BTreeMap::new();
        let fixed = fixed_initial_values(model);
        // `r = value`, with the domain restriction even when T_r only checks
        // multiplicity.
        let assigned = |relation: &idealis_syntax::Relation, value: String| {
            let name = &relation.name;
            let typed = match &relation.shape {
                Shape::Unary { sig, .. } if large.contains(sig.as_str()) => {
                    format!("(\\A x \\in r_{name} : {})", member(&large, sig, "x"))
                }
                Shape::Binary { from, to, .. } if large.contains(to.as_str()) => format!(
                    "(\\A t \\in r_{name} : t[1] \\in s_{from} /\\ {})",
                    member(&large, to, "t[2]")
                ),
                _ => format!("r_{name} \\subseteq D_{name}"),
            };
            format!("r_{name} = {value} /\\ {typed}")
        };
        let candidates: Vec<String> = model
            .relations
            .iter()
            .map(|relation| {
                if let Some(value) = fixed.get(relation.name.as_str()) {
                    let (value, _) = self.expression(value, &empty);
                    assigned(relation, value)
                } else if let Shape::Unary {
                    sig,
                    mult: Mult::One | Mult::Lone,
                } = &relation.shape
                    && model.has_structures()
                    && model.is_value(sig)
                {
                    let empty = if matches!(
                        relation.shape,
                        Shape::Unary {
                            mult: Mult::Lone,
                            ..
                        }
                    ) {
                        " \\cup {{}}"
                    } else {
                        ""
                    };
                    format!(
                        "r_{0} \\in ({{{{v}} : v \\in D_{0}}}{empty})",
                        relation.name
                    )
                } else {
                    format!("r_{0} \\in SUBSET D_{0}", relation.name)
                }
            })
            .collect();
        let definitions = [false, true].map(|variables| initial_definitions(model, variables));
        let mut init: Vec<String> = Vec::new();
        if definitions.iter().all(Vec::is_empty) {
            init = candidates;
        } else {
            // A defined relation (#389) takes its value once the relations it
            // reads have theirs and satisfy what the type checker relied on.
            let typed = |name: &str| format!("T_{name}(r_{name})");
            for (variables, definitions) in [false, true].into_iter().zip(&definitions) {
                let (free, types): (Vec<_>, Vec<_>) = (model.relations.iter().zip(&candidates))
                    .filter(|(r, _)| r.var == variables)
                    .filter(|(r, _)| !definitions.iter().any(|d| d.name == r.name))
                    .map(|(r, candidate)| (candidate.clone(), typed(&r.name)))
                    .unzip();
                init.extend(free.into_iter().chain(types));
                for definition in definitions {
                    for guard in &definition.guards {
                        init.push(self.formula(guard, &empty));
                    }
                    let relation = model.relation(definition.name).expect("a defined relation");
                    let (value, _) = self.expression(&definition.value, &empty);
                    init.push(assigned(relation, value));
                    init.push(typed(definition.name));
                }
                if !variables {
                    for fact in &model.facts {
                        init.push(self.formula(fact, &empty));
                    }
                }
            }
        }
        if observes_step {
            init.push("idealis_tick = FALSE".into());
        }
        if unit_state {
            init.push("idealis_unit = FALSE".into());
        }
        if until.is_some() {
            init.push(format!("{UNTIL_MONITOR} = {{}}"));
        }
        init.extend(
            model
                .relations
                .iter()
                .map(|relation| format!("T_{0}(r_{0})", relation.name)),
        );
        for formula in model.facts.iter().chain(&model.init) {
            init.push(self.formula(formula, &empty));
        }
        out.push_str(&format!("Init == {}\n", init.join(" /\\ ")));
        if let Some((obligation, until)) = until {
            self.until_definitions(&mut out, obligation, until);
            self.until = true;
        }
        let mut steps = Vec::new();
        for action in &model.actions {
            let scope: BTreeMap<String, String> = action
                .params
                .iter()
                .map(|(param, _)| (param.clone(), format!("{{p_{param}}}")))
                .collect();
            let body = self.action_body(action, &scope, unit_state, observes_step);
            let params: Vec<String> = action
                .params
                .iter()
                .map(|(param, _)| format!("p_{param}"))
                .collect();
            let head = if params.is_empty() {
                format!("a_{}", action.name)
            } else {
                format!("a_{}({})", action.name, params.join(", "))
            };
            out.push_str(&format!("{head} == {}\n", body.join(" /\\ ")));
            if let Some(choices) = grounded
                && !params.is_empty()
            {
                for choice in choices.iter().filter(|choice| choice.action == action.name) {
                    let scope = choice
                        .args
                        .iter()
                        .map(|(name, value)| (name.clone(), format!("{{{}}}", self.literal(value))))
                        .collect();
                    let body = self.action_body(action, &scope, unit_state, observes_step);
                    out.push_str(&format!("{} == {}\n", choice.label, body.join(" /\\ ")));
                    steps.push(choice.label.clone());
                }
                continue;
            }
            // TLC tries the elements of a set in its own order, which for
            // strings is the order of the names. A step that fails to
            // evaluate stops the search, so for an action that chooses,
            // the arguments go in sig order, as the reference evaluator
            // tries them: both then generate the same states before the
            // failure (#320).
            let ordered = reads_choose(action);
            steps.push(self.some_arguments(action, head, ordered));
        }
        // Every step, stuttering included, keeps the monitor as it is or
        // updates it: it is a variable of the module, if not of the model.
        let all = if until.is_some() {
            format!("{}, {UNTIL_MONITOR}", variables.join(", "))
        } else {
            variables.join(", ")
        };
        steps.push(format!("UNCHANGED <<{all}>>"));
        // Only a state within the var multiplicities steps; checks look at
        // those states, and Declarations at the multiplicities themselves
        // (plan 0099).
        let declared: Vec<String> = model
            .vars()
            .map(|relation| format!("T_{0}(r_{0})", relation.name))
            .collect();
        let declared = if unit_state {
            "idealis_unit = FALSE".to_owned()
        } else if declared.is_empty() {
            "TRUE".to_owned()
        } else {
            declared.join(" /\\ ")
        };
        out.push_str(&format!("TypeOK == {declared}\n"));
        // A state with an integer outside the scope is not explored further
        // (plan 0103). Models without values keep their earlier output.
        let valid = if model.has_values() {
            let ranged: Vec<String> = model
                .vars()
                .filter(|relation| {
                    let target = match &relation.shape {
                        Shape::Unary { sig, .. } => sig,
                        Shape::Binary { from, .. } if model.is_value(from) => from,
                        Shape::Binary { to, .. } => to,
                    };
                    model.is_value(target)
                })
                .map(|relation| {
                    let sides = match &relation.shape {
                        Shape::Unary { sig, .. } => vec![(sig, "t")],
                        Shape::Binary { from, to, .. } => vec![(from, "t[1]"), (to, "t[2]")],
                    };
                    if sides
                        .iter()
                        .any(|(sort, _)| model.is_value(sort) && model.holds_range(sort))
                    {
                        return sides
                            .into_iter()
                            .filter(|(sort, _)| model.is_value(sort))
                            .map(|(sort, side)| {
                                let test = if model.holds_range(sort) {
                                    format!("w_{sort}({side})")
                                } else if refined_sorts.contains(sort.as_str()) {
                                    format!("{side} \\in u_{sort}")
                                } else {
                                    format!("{side} \\in s_{sort}")
                                };
                                format!("(\\A t \\in r_{} : {test})", relation.name)
                            })
                            .collect::<Vec<_>>()
                            .join(" /\\ ");
                    }
                    if let Shape::Binary { from, to, .. } = &relation.shape
                        && model.is_value(from)
                    {
                        return [(from, 1), (to, 2)]
                            .into_iter()
                            .filter(|(sort, _)| model.is_value(sort))
                            .map(|(sort, column)| {
                                let prefix = if refined_sorts.contains(sort.as_str()) {
                                    "u"
                                } else {
                                    "s"
                                };
                                format!(
                                    "{{t[{column}] : t \\in r_{}}} \\subseteq {prefix}_{sort}",
                                    relation.name
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(" /\\ ");
                    }
                    let sort = match &relation.shape {
                        Shape::Unary { sig, .. } => sig,
                        Shape::Binary { to, .. } => to,
                    };
                    let prefix = if refined_sorts.contains(sort.as_str()) {
                        "U"
                    } else {
                        "D"
                    };
                    // A key of a range sort is checked by TypeOK, so the
                    // scope tests only the values (#271).
                    if let Shape::Binary { from, .. } = &relation.shape
                        && model.range(from).is_some()
                    {
                        let values = if prefix == "U" { "u" } else { "s" };
                        return format!(
                            "{{t[2] : t \\in r_{}}} \\subseteq {values}_{sort}",
                            relation.name
                        );
                    }
                    format!("r_{0} \\subseteq {prefix}_{0}", relation.name)
                })
                .collect();
            let ranged = if ranged.is_empty() {
                "TRUE".to_owned()
            } else {
                ranged.join(" /\\ ")
            };
            out.push_str(&format!("InScope == {ranged}\n"));
            "(TypeOK /\\ InScope)"
        } else {
            "TypeOK"
        };
        // A state that breaks a multiplicity stays as it is, like the Alloy
        // lowering, rather than deadlocking.
        out.push_str(&format!(
            "Next == ({valid} /\\ ({})) \\/ (~{valid} /\\ UNCHANGED <<{all}>>)\n",
            steps.join(" \\/ "),
        ));
        if until.is_some() {
            out.push_str(&format!(
                "UntilSafe == {valid} => (\\A t \\in UntilTuples : UntilWaits(t) => UntilHolds(t))\n"
            ));
        }
        if let Target::Temporal(obligation) = &check {
            let state = format!("<<{}>>", variables.join(", "));
            // Keep Init opaque to the compiler's SPECIFICATION splitter. A
            // step that changes only the monitor is a step of Next, but not
            // one of the model's state: fairness reads the model's state.
            let boxed = if until.is_some() {
                format!("<<{}, {UNTIL_MONITOR}>>", variables.join(", "))
            } else {
                state.clone()
            };
            let mut spec = format!("(Init \\/ FALSE) /\\ [][Next]_{boxed}");
            for (index, fairness) in obligation
                .fairness
                .as_ref()
                .unwrap_or(&model.fairness)
                .iter()
                .enumerate()
            {
                let fair = match fairness.kind {
                    FairnessKind::Weak => "WF",
                    FairnessKind::Strong => "SF",
                };
                let actions: Vec<_> = fairness
                    .actions
                    .iter()
                    .map(|name| {
                        model
                            .actions
                            .iter()
                            .find(|a| &a.name == name)
                            .expect("checked action")
                    })
                    .collect();
                let [action] = actions.as_slice() else {
                    // A group: WF_vars(A \/ B), over every argument tuple of
                    // each member (plan 0166).
                    let choices: Vec<_> = actions
                        .iter()
                        .map(|action| {
                            let args: Vec<_> = action
                                .params
                                .iter()
                                .map(|(param, _)| format!("p_{param}"))
                                .collect();
                            let choice = if args.is_empty() {
                                format!("a_{}", action.name)
                            } else {
                                format!("a_{}({})", action.name, args.join(", "))
                            };
                            self.some_arguments(action, choice, false)
                        })
                        .collect();
                    out.push_str(&format!(
                        "FairGroup_{index} == {valid} /\\ ({})\n",
                        choices.join(" \\/ ")
                    ));
                    spec.push_str(&format!(" /\\ {fair}_{state}(FairGroup_{index})"));
                    continue;
                };
                let args = action
                    .params
                    .iter()
                    .map(|(param, _)| format!("p_{param}"))
                    .collect::<Vec<_>>();
                let mut choice = if args.is_empty() {
                    format!("a_{}", action.name)
                } else {
                    format!("a_{}({})", action.name, args.join(", "))
                };
                if fairness.each && !args.is_empty() {
                    let name = format!("Fair_{}({})", action.name, args.join(", "));
                    out.push_str(&format!("{name} == {valid} /\\ {choice}\n"));
                    let mut rule = format!("{fair}_{state}({name})");
                    for (param, sort) in action.params.iter().rev() {
                        rule = format!("(\\A p_{param} \\in s_{sort} : {rule})");
                    }
                    spec.push_str(&format!(" /\\ {rule}"));
                } else {
                    choice = self.some_arguments(action, choice, false);
                    out.push_str(&format!("Fair_{} == {valid} /\\ {choice}\n", action.name));
                    spec.push_str(&format!(" /\\ {fair}_{state}(Fair_{})", action.name));
                }
            }
            out.push_str(&format!("Spec == {spec}\n"));
        }
        if observes_step {
            out.push_str(&format!(
                "Spec == (Init \\/ FALSE) /\\ [][Next]_<<{}>>\n",
                variables.join(", ")
            ));
        }
        let (name, body) = match check {
            Target::Goal(check, asked) => {
                // A state past the scope has no steps here, so it counts as
                // one that may lead to the condition (#441), and as one left
                // out.
                for (number, values) in asked.iter().enumerate() {
                    let scope = values
                        .iter()
                        .map(|(name, value)| (name.clone(), format!("{{{}}}", self.literal(value))))
                        .collect();
                    let parts = std::iter::once(("Goal", &check.formula))
                        .chain(check.unless.iter().map(|unless| ("LeftOut", unless)));
                    for (part, condition) in parts {
                        let condition = self.formula(condition, &scope);
                        out.push_str(&format!("{part}_{number} == ({valid} => {condition})\n"));
                    }
                }
                (check.name.as_str(), "TRUE".to_owned())
            }
            Target::Declarations if model.has_values() => {
                (DECLARATIONS, "(InScope => TypeOK)".to_owned())
            }
            Target::Declarations => (DECLARATIONS, "TypeOK".to_owned()),
            Target::Scope if model.has_values() => (SCOPE, "InScope".to_owned()),
            Target::Scope => (SCOPE, "TRUE".to_owned()),
            Target::Transition(check) => {
                let state = variables.join(", ");
                let condition = format!("({valid}) /\\ ({valid})'");
                let actions: Vec<&Action> = check
                    .actions
                    .iter()
                    .map(|name| {
                        model
                            .actions
                            .iter()
                            .find(|action| &action.name == name)
                            .expect("checked action")
                    })
                    .collect();
                // The alternatives of one behavior (#275) share its parameters.
                let action = actions.first().copied();
                let mut steps: Vec<String> = Vec::new();
                let scope = if let Some(action) = action {
                    let params: Vec<_> = action
                        .params
                        .iter()
                        .map(|(param, _)| format!("p_{param}"))
                        .collect();
                    steps.extend(actions.iter().map(|action| {
                        if params.is_empty() {
                            format!("a_{}", action.name)
                        } else {
                            format!("a_{}({})", action.name, params.join(", "))
                        }
                    }));
                    if check.formulas.len() == 1 && steps.len() > 1 {
                        steps = vec![format!("({})", steps.join(" \\/ "))];
                    }
                    action
                        .params
                        .iter()
                        .zip(params)
                        .map(|((param, _), tla)| (param.clone(), format!("{{{tla}}}")))
                        .collect()
                } else {
                    BTreeMap::new()
                };
                // One formula, or one for each step (#409).
                let mut each = Vec::new();
                for (index, formula) in check.formulas.iter().enumerate() {
                    let formula = self.formula(formula, &scope);
                    each.push(match steps.get(index) {
                        Some(step) => format!("({condition} /\\ {step} => {formula})"),
                        None => format!("({condition} => {formula})"),
                    });
                }
                let mut assertion = match each.as_slice() {
                    [one] => one.clone(),
                    each => format!("({})", each.join(" /\\ ")),
                };
                if let Some(action) = action {
                    for (param, sort) in action.params.iter().rev() {
                        assertion = format!("(\\A p_{param} \\in s_{sort} : {assertion})");
                    }
                }
                (check.name.as_str(), format!("[] [{assertion}]_<<{state}>>"))
            }
            Target::Temporal(check) => {
                let scope = check
                    .params
                    .iter()
                    .map(|(param, _)| (param.clone(), format!("{{p_{param}}}")))
                    .collect();
                let formula = self.formula(&check.formula, &scope);
                let mut body = if check.always {
                    format!("<>[]({formula})")
                } else {
                    format!("<>({formula})")
                };
                if let Some(trigger) = &check.trigger {
                    let condition = self.formula(trigger, &scope);
                    body = format!("[](({condition}) => {body})");
                }
                for (param, sort) in check.params.iter().rev() {
                    body = format!("(\\A p_{param} \\in s_{sort} : {body})");
                }
                // `until` is `unless` and `leads_to` together (#323).
                match &check.until {
                    Some(Until { strong: true, .. }) => body = format!("[](UntilSafe) /\\ {body}"),
                    Some(Until { strong: false, .. }) => body = "UntilSafe".to_owned(),
                    None => {}
                }
                (check.name.as_str(), body)
            }
            Target::Check(check) => {
                let formula = self.formula(&check.formula, &empty);
                let body = match check.kind {
                    CheckKind::Invariant => format!("({valid} => {formula})"),
                    CheckKind::AlwaysReachable => unreachable!("lowered as a goal"),
                    CheckKind::Reachable => format!("~({valid} /\\ {formula})"),
                    // The reference evaluator's deadlock (issue #272): a
                    // behavior is enabled when its guards hold for some
                    // arguments, whatever its update does. `Next`'s own
                    // stuttering step keeps TLC's deadlock check from
                    // answering this, so it is an invariant.
                    // The `unless` condition comes last: TLC reads a
                    // disjunction from the left, so it evaluates the
                    // condition only in a state where no behavior is
                    // enabled, as the reference evaluator does. Read in
                    // every state, a `choose` in it could fail where the
                    // reference never looks (#320).
                    CheckKind::Deadlock => {
                        let mut enabled = Vec::new();
                        for action in &self.model.actions {
                            let scope: BTreeMap<String, String> = action
                                .params
                                .iter()
                                .map(|(param, _)| (param.clone(), format!("{{p_{param}}}")))
                                .collect();
                            let guards: Vec<String> = action
                                .guards
                                .iter()
                                .map(|guard| self.formula(guard, &scope))
                                .collect();
                            let guard = if guards.is_empty() {
                                "TRUE".to_owned()
                            } else {
                                format!("({})", guards.join(" /\\ "))
                            };
                            enabled.push(self.some_arguments(action, guard, false));
                        }
                        enabled.push(formula);
                        format!("({valid} => ({}))", enabled.join(" \\/ "))
                    }
                };
                (check.name.as_str(), body)
            }
        };
        out.push_str(&format!("{} == {body}\n====\n", alloy_label(name)));
        if self.folds {
            let header = out
                .match_indices('\n')
                .nth(1)
                .map_or(out.len(), |(at, _)| at + 1);
            out.insert_str(header, SUM_FOLD);
        }
        out
    }
    fn next(&mut self) -> usize {
        self.fresh += 1;
        self.fresh
    }
    fn tuples(&mut self, domains: &[String]) -> String {
        if domains.is_empty() {
            return "{<<>>}".into();
        }
        // Each name bound is one more level for a TLA+ tool, as in
        // `tla_union`: a long tuple is put together from shorter ones.
        if domains.len() > TLA_GROUP {
            let id = self.next();
            let parts: Vec<_> = (domains.chunks(TLA_GROUP))
                .map(|part| self.tuples(part))
                .collect();
            let names: Vec<_> = (0..parts.len()).map(|i| format!("q{id}_{i}")).collect();
            let binds: Vec<_> = (names.iter().zip(&parts))
                .map(|(name, part)| format!("{name} \\in {part}"))
                .collect();
            return format!("{{{} : {}}}", names.join(" \\o "), binds.join(", "));
        }
        let id = self.next();
        let items: Vec<_> = (0..domains.len()).map(|i| format!("q{id}_{i}")).collect();
        let binds = items
            .iter()
            .zip(domains)
            .map(|(name, domain)| format!("{name} \\in {domain}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!("{{<<{}>> : {binds}}}", items.join(", "))
    }

    fn action_body(
        &mut self,
        action: &Action,
        scope: &BTreeMap<String, String>,
        unit_state: bool,
        observes_step: bool,
    ) -> Vec<String> {
        // `let` bindings are substituted before lowering, so an update that
        // names a binding twice repeats its expression. Define each repeated
        // expression once: rtlc evaluates a LET definition when it is first
        // read and keeps its value, so the order of evaluation, and what a
        // guard protects, do not change.
        let repeated = repeated_expressions(action);
        if repeated.is_empty() {
            return self.action_conjuncts(action, scope, unit_state, observes_step);
        }
        let mut definitions = Vec::new();
        for expression in repeated {
            let (text, arity) = self.expression(expression, scope);
            let name = format!("h{}", self.next());
            definitions.push(format!("{name} == {text}"));
            self.shared.insert(format!("{expression:?}"), (name, arity));
        }
        let body = self.action_conjuncts(action, scope, unit_state, observes_step);
        self.shared.clear();
        vec![format!(
            "LET {}\n  IN {}",
            definitions.join("\n  "),
            body.join(" /\\ ")
        )]
    }

    fn action_conjuncts(
        &mut self,
        action: &Action,
        scope: &BTreeMap<String, String>,
        unit_state: bool,
        observes_step: bool,
    ) -> Vec<String> {
        let mut body = Vec::new();
        // A guard may establish that a value read by a later expression
        // exists, or protect a `choose` from an empty set (#320). Only values
        // are read as exactly one (#392): an update of atoms is a set, which
        // TLC evaluates in any order, and keeps its earlier output.
        let guards_first = action.guards.iter().any(tests_presence)
            || (self.model.has_values() && action.guards.iter().any(tests_one))
            || reads_choose(action);
        if guards_first {
            body.extend(action.guards.iter().map(|guard| self.formula(guard, scope)));
        }
        // Make an explicitly enabled no-op distinguishable from an implicit wait.
        if observes_step {
            body.push("idealis_tick' = ~idealis_tick".into());
        }
        if self.until {
            body.push(format!(
                "{UNTIL_MONITOR}' = {{t \\in UntilTuples : UntilWaits(t)}}"
            ));
        }
        if unit_state {
            body.push("UNCHANGED idealis_unit".into());
        }
        for (var, value) in &action.assignments {
            body.push(format!("r_{var}' = {}", self.expression(value, scope).0));
        }
        let unchanged: Vec<String> = self
            .model
            .relations
            .iter()
            .filter(|relation| {
                !action
                    .assignments
                    .iter()
                    .any(|(var, _)| *var == relation.name)
            })
            .map(|relation| format!("r_{}", relation.name))
            .collect();
        if !unchanged.is_empty() {
            body.push(format!("UNCHANGED <<{}>>", unchanged.join(", ")));
        }
        if !guards_first {
            body.extend(action.guards.iter().map(|guard| self.formula(guard, scope)));
        }
        body
    }

    fn literal(&self, value: &Data) -> String {
        match value {
            Data::Atom(name) => {
                let atom = self
                    .model
                    .enums
                    .iter()
                    .find(|(_, members)| members.contains(name))
                    .map_or_else(|| name.clone(), |(sort, _)| format!("{sort}.{name}"));
                format!("\"{atom}\"")
            }
            Data::Int(value) => value.to_string(),
            Data::Sequence(items) => format!(
                "<<{}>>",
                items
                    .iter()
                    .map(|item| self.literal(item))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Data::Record(_, fields) => format!(
                "[{}]",
                fields
                    .iter()
                    .map(|(name, value)| format!("f_{name} |-> {}", self.literal(value)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Data::Variant(tag, payload) => {
                let value = payload
                    .as_ref()
                    .map_or_else(|| "\"\"".into(), |value| self.literal(value));
                Self::tagged_value(tag, &value)
            }
        }
    }

    fn tagged_value(tag: &str, value: &str) -> String {
        // Different tags have different domains, so their payloads never need comparing.
        format!("[tag \\in {{\"{tag}\"}} |-> {value}]")
    }

    fn tagged(&mut self, tag: &str, payload: Option<String>) -> String {
        match payload {
            Some(set) => {
                let id = self.next();
                let value = Self::tagged_value(tag, &format!("v{id}"));
                format!("{{{value} : v{id} \\in {set}}}")
            }
            None => format!("{{{}}}", Self::tagged_value(tag, "\"\"")),
        }
    }

    /// The pairs connected by a path of positive length in `edges`, a
    /// relation on at most `atoms` atoms: a shortest such path has at most
    /// one edge per atom, including a path from an atom back to itself
    /// along a cycle, so each level doubles the length of the paths it
    /// covers.
    fn closure(&mut self, edges: &str, values: &GraphValues) -> String {
        let id = self.next();
        let mut definitions = format!("(LET rows{id}_0 == {edges}");
        let doublings = values.most.max(1).next_power_of_two().trailing_zeros();
        for step in 1..=doublings {
            let level = format!("level{id}_{step}");
            let joined = compose(&level, &level, self.next());
            let next = once(
                &format!("rows{id}_{}", step - 1),
                &level,
                &format!("{level} \\cup ({joined})"),
            );
            definitions.push_str(&format!("\n  rows{id}_{step} == {next}"));
        }
        let last = format!("rows{id}_{doublings}");
        let last = if values.sure {
            last
        } else {
            let all = format!("all{id}");
            let next = compose(&all, &all, self.next());
            fixpoint(&last, &all, &next)
        };
        format!("{definitions}\n  IN {last})")
    }

    /// `fold(x: S, acc = init | e)` (#386), one step per element. Each step
    /// binds the accumulator to the one element of the step before it, so
    /// it is evaluated once however often the body reads it. That element is
    /// a value, or the whole relation or set a fold carries (#440). TLA+ needs the
    /// number of steps in the text; a domain that turns out longer than the
    /// estimate is an evaluation error rather than a shorter fold.
    fn fold(&mut self, fold: &Fold, scope: &BTreeMap<String, String>) -> String {
        let id = self.next();
        let (init, _) = self.expression(&fold.init, scope);
        let carried = fold.carries_rows();
        let name = &fold.accumulator;
        let mut inner = scope.clone();
        inner.insert(fold.element.clone(), format!("{{v_{}}}", fold.element));
        // A set of one value, or the set of rows itself.
        let held = match carried {
            Some(_) => format!("v_{name}"),
            None => format!("{{v_{name}}}"),
        };
        inner.insert(name.clone(), held);
        let relation = matches!(carried, Some(Shape::Binary { .. }));
        if relation {
            self.carried.insert(name.clone());
        }
        let (body, _) = self.expression(&fold.body, &inner);
        if relation {
            self.carried.remove(name);
        }
        // What a step gives, as a set with one element.
        let one = |value: &str| match carried {
            Some(_) => format!("{{{value}}}"),
            None => value.to_owned(),
        };
        let init = one(&init);
        let body = one(&body);
        let steps = idealis_syntax::fold_steps(self.model, fold)
            .expect("the checked model bounds a fold's steps");
        // Each step is a definition of its own, since rtlc limits how deep
        // the text of an expression nests. Only the next step reads it.
        let unroll = |step: &dyn Fn(usize, &str) -> String| {
            let mut definitions = format!("LET acc{id}_0 == {init}");
            for index in 1..=steps {
                let accumulator = format!("a{id}_{index}");
                definitions.push_str(&format!(
                    "\n  acc{id}_{index} == UNION {{{} : {accumulator} \\in acc{id}_{}}}",
                    step(index, &accumulator),
                    index - 1
                ));
            }
            let last = match carried {
                Some(_) => format!("UNION acc{id}_{steps}"),
                None => format!("acc{id}_{steps}"),
            };
            format!("({definitions}\n  IN {last})")
        };
        let bounded = |value: &str, longer: &str| {
            format!("(IF {longer} THEN {{CHOOSE longer{id} \\in {{}} : TRUE}} ELSE {value})")
        };
        let value = match fold.ends(self.model) {
            Some((Expr::Literal(low), Expr::Literal(_))) => unroll(&|index, accumulator| {
                let element = low + index as i64 - 1;
                format!("fold{id}_step({element}, {accumulator})")
            }),
            Some((low, high)) => {
                let value = unroll(&|index, accumulator| {
                    let element = format!("low{id} + {}", index - 1);
                    format!(
                        "(IF {element} <= high{id} THEN fold{id}_step({element}, {accumulator}) ELSE {{{accumulator}}})"
                    )
                });
                let value = bounded(&value, &format!("high{id} - low{id} >= {steps}"));
                let (low, _) = self.expression(low, scope);
                let (high, _) = self.expression(high, scope);
                format!("UNION {{UNION {{{value} : high{id} \\in {high}}} : low{id} \\in {low}}}")
            }
            None => {
                let value = unroll(&|index, accumulator| {
                    format!(
                        "(IF {index} <= Len(seq{id}) THEN fold{id}_step(seq{id}[{index}], {accumulator}) ELSE {{{accumulator}}})"
                    )
                });
                let value = bounded(&value, &format!("Len(seq{id}) > {steps}"));
                let (domain, _) = self.expression(&fold.domain, scope);
                format!("UNION {{{value} : seq{id} \\in {domain}}}")
            }
        };
        format!(
            "(LET fold{id}_step(v_{}, v_{}) == {body}\n  IN {value})",
            fold.element, fold.accumulator
        )
    }

    fn expression(
        &mut self,
        expression: &Expr,
        scope: &BTreeMap<String, String>,
    ) -> (String, Arity) {
        if !self.shared.is_empty()
            && let Some((name, arity)) = self.shared.get(&format!("{expression:?}"))
        {
            return (name.clone(), *arity);
        }
        match expression {
            Expr::SetLiteral(_) => unreachable!("set literals are removed by type checking"),
            Expr::Call(..) => unreachable!("calls are removed by type checking"),
            Expr::With(..) => unreachable!("with is removed by type checking"),
            Expr::Match(..) => unreachable!("match is removed by type checking"),
            Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
            Expr::Closure(edges) => {
                let values = graph_values(self.model, edges, scope);
                let (edges, _) = self.expression(edges, scope);
                (self.closure(&edges, &values), Arity::Pair)
            }
            Expr::Keys(relation) => {
                let (relation, _) = self.expression(relation, scope);
                let id = self.next();
                (
                    format!("{{row{id}[1] : row{id} \\in {relation}}}"),
                    Arity::Set,
                )
            }
            Expr::ReachableFrom(roots, edges) => {
                let values = graph_values(self.model, edges, scope);
                let (roots, _) = self.expression(roots, scope);
                let (edges, _) = self.expression(edges, scope);
                let id = self.next();
                if values.most > LINEAR_LEVELS {
                    // Each level nests the evaluation of the one before it;
                    // rtlc refuses more than 256 nested evaluations, which
                    // about 80 levels reach. The closure needs one level
                    // per doubling of the path length instead.
                    let paths = self.closure(&edges, &values);
                    let reached = once(
                        &roots,
                        &format!("roots{id}"),
                        &format!(
                            "roots{id} \\cup {{pair{id}[2] : pair{id} \\in {{path{id} \\in {paths} : path{id}[1] \\in roots{id}}}}}"
                        ),
                    );
                    // `UNION` is a prefix operator that SANY refuses next
                    // to an infix set operator without parentheses.
                    return (format!("({reached})"), Arity::Set);
                }
                let mut definitions =
                    format!("(LET roots{id}_0 == {roots}\n  edges{id} == {edges}");
                // The values that the edges of `edges{id}` from `from` lead to.
                let led = |from: &str| {
                    format!(
                        "{{edge{id}[2] : edge{id} \\in {{pair{id} \\in edges{id} : pair{id}[1] \\in {from}}}}}"
                    )
                };
                // Each level adds at least one value of the graph, until none
                // is left to add.
                let bound = values.most;
                for step in 1..=bound {
                    let level = format!("level{id}_{step}");
                    let next = once(
                        &format!("roots{id}_{}", step - 1),
                        &level,
                        &format!("{level} \\cup {}", led(&level)),
                    );
                    definitions.push_str(&format!("\n  roots{id}_{step} == {next}"));
                }
                let last = format!("roots{id}_{bound}");
                let last = if values.sure {
                    last
                } else {
                    let all = format!("all{id}");
                    fixpoint(&last, &all, &led(&all))
                };
                (format!("{definitions}\n  IN {last})"), Arity::Set)
            }
            Expr::If(condition, yes, no) => {
                let test = self.formula(condition, scope);
                let (yes, left) = self.expression(yes, scope);
                let (no, right) = self.expression(no, scope);
                (
                    format!("(IF {test} THEN {yes} ELSE {no})"),
                    pick(left, right),
                )
            }
            Expr::Select(variable, sort, domain, predicate) => {
                let domain = match domain {
                    Some(domain) => self.expression(domain, scope).0,
                    None => self.sort_set(sort),
                };
                let mut inner = scope.clone();
                inner.insert(variable.clone(), format!("{{v_{variable}}}"));
                (
                    format!(
                        "{{v_{variable} \\in {domain} : {}}}",
                        self.formula(predicate, &inner)
                    ),
                    Arity::Set,
                )
            }
            // The rows `<<k, v>>` for every key of the domain and every
            // value of the body under it (#318).
            Expr::Map(variable, _, domain, body) => {
                let id = self.next();
                let (domain, _) = self.expression(domain, scope);
                let mut inner = scope.clone();
                inner.insert(variable.clone(), format!("{{v_{variable}}}"));
                let (body, _) = self.expression(body, &inner);
                (
                    format!(
                        "UNION {{{{<<v_{variable}, y{id}>> : y{id} \\in {body}}} : v_{variable} \\in {domain}}}"
                    ),
                    Arity::Pair,
                )
            }
            // Unrolled over the sort's atoms, since TLA+ has no built-in
            // fold: each atom in the domain adds the body's one integer.
            Expr::Sum(variable, sort, domain, body) => {
                let id = self.next();
                let (domain, _) = self.expression(domain, scope);
                let mut inner = scope.clone();
                inner.insert(variable.clone(), format!("{{v_{variable}}}"));
                let (body, _) = self.expression(body, &inner);
                let Some(atoms) = self.model.sort_atoms(sort) else {
                    // Values and integers: each term value times the number
                    // of elements with it, folded by the recursive helper.
                    // The fold chooses among integer pairs only, since the
                    // explicit checker has no CHOOSE order for records.
                    self.folds = true;
                    let term = format!("sum{id}_term(v_{variable})");
                    return (
                        format!(
                            "(LET sum{id}_domain == {domain}\n  sum{id}_term(v_{variable}) == CHOOSE n{id} \\in {body} : TRUE\n  IN {{idealis_sum({{<<n{id}, Cardinality({{v_{variable} \\in sum{id}_domain : {term} = n{id}}})>> : n{id} \\in {{{term} : v_{variable} \\in sum{id}_domain}}}})}})"
                        ),
                        Arity::Set,
                    );
                };
                let terms: Vec<String> = atoms
                    .into_iter()
                    .map(|atom| {
                        let atom = match atom {
                            idealis_syntax::AtomName::Sig(sig, index) => {
                                format!("\"{}\"", self.model.sig_atom_names(&sig)[index])
                            }
                            idealis_syntax::AtomName::Member(name, member) => {
                                format!("\"{name}.{member}\"")
                            }
                        };
                        format!("(IF {atom} \\in sum{id}_domain THEN sum{id}_term({atom}) ELSE 0)")
                    })
                    .collect();
                let total = if terms.is_empty() {
                    "0".to_owned()
                } else {
                    terms.join(" + ")
                };
                (
                    format!(
                        "(LET sum{id}_domain == {domain}\n  sum{id}_term(v_{variable}) == CHOOSE n{id} \\in {body} : TRUE\n  IN {{{total}}})"
                    ),
                    Arity::Set,
                )
            }
            Expr::Fold(fold) => {
                let arity = match fold.carries_rows() {
                    Some(Shape::Binary { .. }) => Arity::Pair,
                    _ => Arity::Set,
                };
                (self.fold(fold, scope), arity)
            }
            Expr::At(phase, expr) => {
                let after = std::mem::replace(&mut self.after, *phase == crate::Phase::After);
                let lowered = self.expression(expr, scope);
                self.after = after;
                lowered
            }
            Expr::None => ("{}".into(), Arity::Any),
            Expr::Name(name) => {
                if let Some(bound) = scope.get(name) {
                    let arity = if self.carried.contains(name) {
                        Arity::Pair
                    } else {
                        Arity::Set
                    };
                    (bound.clone(), arity)
                } else if let Some(relation) = self.model.relation(name) {
                    let arity = match relation.shape {
                        Shape::Unary { .. } => Arity::Set,
                        Shape::Binary { .. } => Arity::Pair,
                    };
                    let phase = if self.after && relation.var { "'" } else { "" };
                    (format!("r_{name}{phase}"), arity)
                } else if self.model.sig_member(name).is_some() {
                    // A named member's atom has its name (#276).
                    (format!("{{\"{name}\"}}"), Arity::Set)
                } else if let Some(enumeration) = self.model.member(name) {
                    (format!("{{\"{enumeration}.{name}\"}}"), Arity::Set)
                } else {
                    (format!("s_{name}"), Arity::Set)
                }
            }
            // Values (plan 0103): sets of one integer or record.
            Expr::Literal(value) => (format!("{{{value}}}"), Arity::Set),
            Expr::Count(counted) => (
                format!("{{Cardinality({})}}", self.expression(counted, scope).0),
                Arity::Set,
            ),
            Expr::Arith(operator, left, right) => {
                let id = self.next();
                let (left, _) = self.expression(left, scope);
                let (right, _) = self.expression(right, scope);
                let symbol = match operator {
                    Arith::Add => "+",
                    Arith::Sub => "-",
                    Arith::Mul => "*",
                    Arith::Div => "\\div",
                    Arith::Mod => "%",
                };
                (
                    pairwise(&format!("x{id} {symbol} y{id}"), &left, &right, id),
                    Arity::Set,
                )
            }
            // Both ends are sets of one integer (#267).
            Expr::Range(low, high) => {
                let id = self.next();
                let (low, _) = self.expression(low, scope);
                let (high, _) = self.expression(high, scope);
                (
                    format!(
                        "(UNION {})",
                        pairwise(&format!("x{id}..y{id}"), &low, &high, id)
                    ),
                    Arity::Set,
                )
            }
            // The element no other exceeds: one, or none of an empty set.
            Expr::Extremum(extremum, set) => {
                let id = self.next();
                let (set, _) = self.expression(set, scope);
                let order = match extremum {
                    idealis_syntax::Extremum::Max => "=<",
                    idealis_syntax::Extremum::Min => ">=",
                };
                (
                    format!(
                        "(LET set{id} == {set} IN {{m{id} \\in set{id} : \\A w{id} \\in set{id} : w{id} {order} m{id}}})"
                    ),
                    Arity::Set,
                )
            }
            // TLC's CHOOSE picks a fixed element, not the least, so the
            // predicate leaves only the least (#320): the least integer, or
            // the atom at the least position of the sort's order. An empty
            // set leaves nothing to choose, which TLC reports as an error.
            Expr::Choose(sort, _, set) => {
                let id = self.next();
                let (set, _) = self.expression(set, scope);
                let (definitions, chosen) = if self.model.is_integer_sort(sort) {
                    (
                        String::new(),
                        format!(
                            "CHOOSE c{id} \\in set{id} : \\A w{id} \\in set{id} : c{id} <= w{id}"
                        ),
                    )
                } else {
                    let order = self.atom_order(sort);
                    let last = order.len();
                    (
                        format!("\n  order{id} == <<{}>>", order.join(", ")),
                        format!(
                            "order{id}[CHOOSE i{id} \\in 1..{last} : order{id}[i{id}] \\in set{id} /\\ \\A j{id} \\in 1..{last} : j{id} < i{id} => order{id}[j{id}] \\notin set{id}]"
                        ),
                    )
                };
                (
                    format!("(LET set{id} == {set}{definitions}\n  IN {{{chosen}}})"),
                    Arity::Set,
                )
            }
            Expr::Sequence(_, items) => {
                let domains = items
                    .iter()
                    .map(|v| self.expression(v, scope).0)
                    .collect::<Vec<_>>();
                (self.tuples(&domains), Arity::Set)
            }
            Expr::Append(seq, item) => {
                let id = self.next();
                let seq = self.expression(seq, scope).0;
                let item = self.expression(item, scope).0;
                (
                    pairwise(&format!("Append(x{id}, y{id})"), &seq, &item, id),
                    Arity::Set,
                )
            }
            Expr::Tail(seq) => {
                let id = self.next();
                let set = self.expression(seq, scope).0;
                (
                    format!("{{IF Len(v{id}) = 0 THEN <<>> ELSE Tail(v{id}) : v{id} \\in {set}}}"),
                    Arity::Set,
                )
            }
            Expr::Take(seq, count) => {
                let id = self.next();
                let seq = self.expression(seq, scope).0;
                let count = self.expression(count, scope).0;
                (
                    pairwise(
                        &format!(
                            "IF y{id} <= 0 THEN <<>> ELSE IF y{id} >= Len(x{id}) THEN x{id} ELSE SubSeq(x{id}, 1, y{id})"
                        ),
                        &seq,
                        &count,
                        id,
                    ),
                    Arity::Set,
                )
            }
            Expr::RemoveAt(seq, index) => {
                let id = self.next();
                let seq = self.expression(seq, scope).0;
                let index = self.expression(index, scope).0;
                (
                    pairwise(
                        &format!(
                            "IF y{id} < 0 \\/ Len(x{id}) <= y{id} THEN x{id} ELSE (SubSeq(x{id}, 1, y{id}) \\o SubSeq(x{id}, y{id} + 2, Len(x{id})))"
                        ),
                        &seq,
                        &index,
                        id,
                    ),
                    Arity::Set,
                )
            }
            Expr::RemoveAll(seq, excluded) => {
                let id = self.next();
                let seq = self.expression(seq, scope).0;
                let excluded = self.expression(excluded, scope).0;
                (
                    format!(
                        "(LET Keep{id}(v{id}) == v{id} \\notin {excluded}
                          IN {{SelectSeq(s{id}, Keep{id}) : s{id} \\in {seq}}})"
                    ),
                    Arity::Set,
                )
            }
            Expr::Elements(seq) => {
                let id = self.next();
                let set = self.expression(seq, scope).0;
                (
                    format!(
                        "UNION {{{{v{id}[i{id}] : i{id} \\in 1..Len(v{id})}} : v{id} \\in {set}}}"
                    ),
                    Arity::Set,
                )
            }
            Expr::Length(seq) => {
                let id = self.next();
                let set = self.expression(seq, scope).0;
                (format!("{{Len(v{id}) : v{id} \\in {set}}}"), Arity::Set)
            }
            Expr::Index(seq, index) => {
                let id = self.next();
                let seq = self.expression(seq, scope).0;
                let index = self.expression(index, scope).0;
                (
                    format!(
                        "UNION {{UNION {{IF 0 <= i{id} /\\ i{id} < Len(v{id}) THEN {{v{id}[i{id} + 1]}} ELSE {{}} : i{id} \\in {index}}} : v{id} \\in {seq}}}"
                    ),
                    Arity::Set,
                )
            }
            Expr::Variant(tag, payload) => {
                let set = payload.as_ref().map(|expr| self.expression(expr, scope).0);
                (self.tagged(tag, set), Arity::Set)
            }
            Expr::Payload(expr, tag) => {
                let id = self.next();
                let set = self.expression(expr, scope).0;
                (
                    format!(
                        "{{v{id}[\"{tag}\"] : v{id} \\in {{w{id} \\in {set} : \"{tag}\" \\in DOMAIN w{id}}}}}"
                    ),
                    Arity::Set,
                )
            }
            Expr::Record(name, values) => {
                let id = self.next();
                let record = self.model.record(name).expect("a declared record");
                let mut fields = Vec::new();
                let mut ranges = Vec::new();
                for (index, ((field, _), value)) in record.fields.iter().zip(values).enumerate() {
                    let (value, _) = self.expression(value, scope);
                    fields.push(format!("f_{field} |-> x{id}_{index}"));
                    ranges.push((format!("x{id}_{index}"), value));
                }
                // Nested maps of one binder each, innermost the last field.
                let mut set = format!("{{[{}]}}", fields.join(", "));
                for (index, (binder, range)) in ranges.iter().enumerate().rev() {
                    set = if index == 0 && ranges.len() == 1 {
                        format!("{{[{}] : {binder} \\in {range}}}", fields.join(", "))
                    } else {
                        format!("UNION {{{set} : {binder} \\in {range}}}")
                    };
                }
                (set, Arity::Set)
            }
            Expr::Field(receiver, field) => {
                let id = self.next();
                let (receiver, arity) = self.expression(receiver, scope);
                let value = match arity {
                    Arity::Pair => format!("<<t{id}[1], t{id}[2].f_{field}>>"),
                    _ => format!("t{id}.f_{field}"),
                };
                (format!("{{{value} : t{id} \\in {receiver}}}"), arity)
            }
            Expr::Binary(operator, left, right) => {
                let (left, left_arity) = self.expression(left, scope);
                let (right, right_arity) = self.expression(right, scope);
                match operator {
                    SetOp::WithoutKeys => {
                        let id = self.next();
                        (
                            format!("{{row{id} \\in {left} : row{id}[1] \\notin ({right})}}"),
                            Arity::Pair,
                        )
                    }
                    SetOp::Override => {
                        let id = self.next();
                        (
                            format!(
                                "({{t{id} \\in {left} : \\A p{id} \\in {right} : p{id}[1] # t{id}[1]}} \\cup ({right}))"
                            ),
                            Arity::Pair,
                        )
                    }
                    SetOp::Union | SetOp::SetUnion => {
                        // SANY rejects an unparenthesized prefix UNION before \\cup.
                        let left = if left.starts_with("UNION ") {
                            format!("({left})")
                        } else {
                            left
                        };
                        (
                            format!("({left} \\cup {right})"),
                            pick(left_arity, right_arity),
                        )
                    }
                    SetOp::Difference | SetOp::SetDifference => (
                        format!("({left} \\ {right})"),
                        pick(left_arity, right_arity),
                    ),
                    SetOp::Intersection => (
                        format!("({left} \\cap {right})"),
                        pick(left_arity, right_arity),
                    ),
                    SetOp::Product => (product(&left, &right, self.next()), Arity::Pair),
                    SetOp::Multiply | SetOp::Divide | SetOp::Remainder => {
                        unreachable!("the checker rewrites * / % to arithmetic")
                    }
                    SetOp::Join => {
                        let id = self.next();
                        let (t, u) = (format!("t{id}"), format!("u{id}"));
                        match (left_arity, right_arity) {
                            (Arity::Pair, Arity::Pair) => (compose(&left, &right, id), Arity::Pair),
                            (Arity::Pair, _) => (
                                format!(
                                    "{{{t}[1] : {t} \\in {{{u} \\in {left} : {u}[2] \\in {right}}}}}"
                                ),
                                Arity::Set,
                            ),
                            _ => (
                                format!(
                                    "{{{t}[2] : {t} \\in {{{u} \\in {right} : {u}[1] \\in {left}}}}}"
                                ),
                                Arity::Set,
                            ),
                        }
                    }
                }
            }
        }
    }
    /// The TLA+ values of a sort's atoms in `sort_atoms` order, which
    /// `choose` follows (#320).
    fn atom_order(&self, sort: &str) -> Vec<String> {
        self.model
            .sort_atoms(sort)
            .expect("the checker admits choose over atoms or integers")
            .into_iter()
            .map(|atom| match atom {
                idealis_syntax::AtomName::Sig(sig, index) => {
                    format!("\"{}\"", self.model.sig_atom_names(&sig)[index])
                }
                idealis_syntax::AtomName::Member(name, member) => format!("\"{name}.{member}\""),
            })
            .collect()
    }

    /// The definitions of an `until` or `unless` question (#323). The
    /// monitor reads the state before the step, like an update: in each
    /// state it holds the argument tuples whose trigger held in an earlier
    /// state with no state since, that one included, where the third
    /// condition held. A tuple waits in a state when it is in the monitor
    /// or its trigger holds there, and the third condition does not; while
    /// it waits, the second condition must hold (`UntilSafe`).
    fn until_definitions(&mut self, out: &mut String, obligation: &TemporalCheck, until: &Until) {
        let params = &obligation.params;
        let scope: BTreeMap<String, String> = params
            .iter()
            .map(|(param, _)| (param.clone(), format!("{{p_{param}}}")))
            .collect();
        let names: Vec<String> = params
            .iter()
            .map(|(param, _)| format!("p_{param}"))
            .collect();
        let head = |name: &str| {
            if names.is_empty() {
                name.to_owned()
            } else {
                format!("{name}({})", names.join(", "))
            }
        };
        let trigger = obligation
            .trigger
            .as_ref()
            .expect("until and unless have a trigger");
        for (name, formula) in [
            ("UntilTrigger", trigger),
            ("UntilHold", &until.hold),
            ("UntilEnd", &obligation.formula),
        ] {
            let condition = self.formula(formula, &scope);
            out.push_str(&format!("{} == {condition}\n", head(name)));
        }
        // The argument tuples, and a call with a tuple's elements.
        let tuples = match params.as_slice() {
            [] => "{<<>>}".to_owned(),
            [(_, sort)] => format!("{{<<x>> : x \\in s_{sort}}}"),
            many => many
                .iter()
                .map(|(_, sort)| format!("s_{sort}"))
                .collect::<Vec<_>>()
                .join(" \\X "),
        };
        let call = |name: &str| {
            if params.is_empty() {
                name.to_owned()
            } else {
                let elements: Vec<String> = (1..=params.len())
                    .map(|index| format!("t[{index}]"))
                    .collect();
                format!("{name}({})", elements.join(", "))
            }
        };
        out.push_str(&format!("UntilTuples == {tuples}\n"));
        out.push_str(&format!(
            "UntilWaits(t) == (t \\in {UNTIL_MONITOR} \\/ {}) /\\ ~{}\n",
            call("UntilTrigger"),
            call("UntilEnd")
        ));
        out.push_str(&format!("UntilHolds(t) == {}\n", call("UntilHold")));
    }

    /// The set a binder ranges over without a bounding expression: a sort,
    /// or the scope's integers for `Int` and `Nat`.
    /// `\\E p_x \\in S : body` over each parameter, the first outermost. `S`
    /// is the parameter's domain read in the current state with the
    /// parameters before it (#321), or else its sort. A parameter that
    /// `(*)` fairness ranges over keeps its sort: that formula is temporal,
    /// and the guard already disables the other values.
    /// `\\E` over each parameter's domain (#321). With `ordered`, a
    /// parameter of an atom sort goes through the atoms in sig order (#320);
    /// a domain then filters them.
    fn some_arguments(&mut self, action: &Action, body: String, ordered: bool) -> String {
        let mut scope = BTreeMap::new();
        let mut sets = Vec::new();
        for (param, sort) in &action.params {
            // A member outside the sort, such as `Amount(2)` past its
            // refinement, is no argument, as the reference checker drops
            // it. An `Int` keeps a member outside the scope, which the
            // estimate refuses and the reference checker stops on;
            // intersecting with the scope would drop it silently.
            let domain = action.domains.get(param).map(|domain| {
                let set = self.expression(domain, &scope).0;
                match sort.as_str() {
                    INT => format!("({set})"),
                    NAT => format!("{{n_{param} \\in {set} : n_{param} >= 0}}"),
                    _ => format!("(({set}) \\cap s_{sort})"),
                }
            });
            let order =
                (ordered && self.model.sort_atoms(sort).is_some()).then(|| self.atom_order(sort));
            sets.push((domain, order, sort.clone()));
            scope.insert(param.clone(), format!("{{p_{param}}}"));
        }
        let some = action.params.iter().zip(sets).rev().fold(
            body,
            |body, ((param, _), (domain, order, sort))| match order {
                Some(order) => {
                    let body = match domain {
                        Some(domain) => format!("(p_{param} \\in {domain} /\\ {body})"),
                        None => body,
                    };
                    format!(
                        "(\\E i_{param} \\in 1..{} : LET p_{param} == <<{}>>[i_{param}] IN {body})",
                        order.len(),
                        order.join(", ")
                    )
                }
                None => {
                    let set = domain.unwrap_or_else(|| format!("s_{sort}"));
                    format!("(\\E p_{param} \\in {set} : {body})")
                }
            },
        );
        // The reference checker reads a domain only where the guard clauses
        // before the arguments hold, and TLC evaluates a conjunction from
        // the left: a `choose` in a domain then fails in no state the
        // reference checker skips. The clauses stay in the body as well.
        let (before, _) = action.guard_parts();
        if action.domains.is_empty() || before.is_empty() {
            return some;
        }
        let mut clauses: Vec<String> = before
            .into_iter()
            .map(|guard| self.formula(guard, &BTreeMap::new()))
            .collect();
        clauses.push(some);
        format!("({})", clauses.join(" /\\ "))
    }
    fn sort_set(&self, sort: &str) -> String {
        if sort == NAT {
            let (low, high) = self.model.scope.ints.expect("validated Nat binder");
            format!("({}..{high})", low.max(0))
        } else {
            format!("s_{sort}")
        }
    }
    fn formula(&mut self, formula: &Formula, scope: &BTreeMap<String, String>) -> String {
        match formula {
            Formula::BesideConnective(..) => {
                unreachable!("comparisons beside a connective are removed by type checking")
            }
            // Every element between the ends (#267): building the range on
            // each evaluation costs as many integers as it holds.
            Formula::Compare(operator @ (Compare::In | Compare::NotIn), left, right)
                if let Some((phase, low, high)) = range_operand(right) =>
            {
                let id = self.next();
                let end = |end: &Expr| match phase {
                    Some(phase) => Expr::At(phase, Box::new(end.clone())),
                    None => end.clone(),
                };
                let (set, _) = self.expression(left, scope);
                let (low, _) = self.expression(&end(low), scope);
                let (high, _) = self.expression(&end(high), scope);
                let member = format!(
                    "(LET lo{id} == (CHOOSE x \\in {low} : TRUE) hi{id} == (CHOOSE x \\in {high} : TRUE) IN \\A v{id} \\in {set} : lo{id} =< v{id} /\\ v{id} =< hi{id})"
                );
                if *operator == Compare::NotIn {
                    format!("(~{member})")
                } else {
                    member
                }
            }
            Formula::Compare(operator, left, right) => {
                let (left, _) = self.expression(left, scope);
                let (right, _) = self.expression(right, scope);
                match operator {
                    Compare::In => format!("({left} \\subseteq {right})"),
                    Compare::NotIn => format!("(~({left} \\subseteq {right}))"),
                    Compare::Equal => format!("({left} = {right})"),
                    Compare::NotEqual => format!("({left} # {right})"),
                }
            }
            Formula::Ints(operator, left, right) => {
                let mut int = |int: &Int| match int {
                    Int::Count(counted) => {
                        format!("Cardinality({})", self.expression(counted, scope).0)
                    }
                    Int::Literal(value) => value.to_string(),
                    // One integer, by the checker (plan 0103).
                    Int::Value(value) | Int::LocatedValue(value, _) => {
                        format!("(CHOOSE x \\in {} : TRUE)", self.expression(value, scope).0)
                    }
                };
                let (left, right) = (int(left), int(right));
                let symbol = match operator {
                    IntCompare::Less => "<",
                    IntCompare::LessEqual => "=<",
                    IntCompare::Greater => ">",
                    IntCompare::GreaterEqual => ">=",
                    IntCompare::Equal => "=",
                    IntCompare::NotEqual => "#",
                };
                format!("({left} {symbol} {right})")
            }
            Formula::Mult(mult, counted) => {
                let (set, _) = self.expression(counted, scope);
                match mult {
                    Mult::Some => format!("({set} # {{}})"),
                    Mult::One => format!("(Cardinality({set}) = 1)"),
                    Mult::Lone => format!("(Cardinality({set}) =< 1)"),
                    Mult::Set => "TRUE".into(),
                }
            }
            Formula::HasTag(expr, tag) => {
                let id = self.next();
                let set = self.expression(expr, scope).0;
                format!("(\\E v{id} \\in {set} : \"{tag}\" \\in DOMAIN v{id})")
            }
            Formula::Empty(counted) => format!("({} = {{}})", self.expression(counted, scope).0),
            Formula::Not(inner) => format!("(~{})", self.formula(inner, scope)),
            Formula::And(parts) if parts.is_empty() => "TRUE".into(),
            Formula::And(parts) => {
                let parts: Vec<String> =
                    parts.iter().map(|part| self.formula(part, scope)).collect();
                format!("({})", parts.join(" /\\ "))
            }
            Formula::Or(left, right) => {
                format!(
                    "({} \\/ {})",
                    self.formula(left, scope),
                    self.formula(right, scope)
                )
            }
            Formula::Implies(left, right) => {
                format!(
                    "({} => {})",
                    self.formula(left, scope),
                    self.formula(right, scope)
                )
            }
            Formula::Quantified(quantifier, variable, sig, domain, body) => {
                let domain = domain
                    .as_deref()
                    .map(|domain| self.expression(domain, scope).0);
                let mut inner = scope.clone();
                inner.insert(variable.clone(), format!("{{v_{variable}}}"));
                let symbol = match quantifier {
                    Quantifier::All => "\\A",
                    Quantifier::Some => "\\E",
                };
                let domain = domain.unwrap_or_else(|| self.sort_set(sig));
                format!(
                    "({symbol} v_{variable} \\in {domain} : {})",
                    self.formula(body, &inner)
                )
            }
        }
    }
}

fn pick(left: Arity, right: Arity) -> Arity {
    if left == Arity::Any { right } else { left }
}

/// The most levels `reachableFrom` builds one after another. Beyond it, the
/// lowering goes through the closure, whose levels double the path length.
const LINEAR_LEVELS: usize = 32;

/// The most values `graph_values` counts for a graph. The lowering writes one
/// level per value or per doubling of them, and rtlc limits how deep they nest.
const COUNTED_VALUES: usize = 1 << 20;

/// How many values the paths of a graph can pass: at most as many levels
/// reach the fixpoint over it.
struct GraphValues {
    most: usize,
    /// Whether `most` surely bounds them. Otherwise the lowering checks that
    /// its last level is the fixpoint (#470).
    sure: bool,
}

/// At most how many values the pairs of `edges` hold: the atoms, integers and
/// records of the sorts of the relations, sorts and members it is built from.
/// That can be far fewer than the model has. An expression this does not
/// follow, such as a bound variable, may hold every atom of the model where
/// the graph is one of atoms, and otherwise values that no sort holds, such as
/// an integer outside the scope.
fn graph_values(model: &Model, edges: &Expr, scope: &BTreeMap<String, String>) -> GraphValues {
    struct Found<'a> {
        model: &'a Model,
        scope: &'a BTreeMap<String, String>,
        atoms: Vec<AtomName>,
        values: BTreeMap<String, usize>,
        /// How many parts were not followed.
        others: usize,
        /// Whether a part may hold values that the pairs do not.
        joined: bool,
    }
    impl Found<'_> {
        fn sort(&mut self, sort: &str) {
            if let Some(members) = self.model.sort_atoms(sort) {
                for atom in members {
                    if !self.atoms.contains(&atom) {
                        self.atoms.push(atom);
                    }
                }
            } else if let Some(size) = value_count(self.model, sort) {
                self.values.insert(sort.to_owned(), size);
            } else {
                self.values.insert(sort.to_owned(), 0);
                self.others += 1;
            }
        }
        fn collect(&mut self, expression: &Expr) {
            match expression {
                Expr::None => {}
                Expr::Name(name) if self.scope.contains_key(name) => self.others += 1,
                Expr::Name(name) => {
                    if let Some(relation) = self.model.relation(name) {
                        match &relation.shape {
                            Shape::Unary { sig, .. } => self.sort(sig),
                            Shape::Binary { from, to, .. } => {
                                self.sort(from);
                                self.sort(to);
                            }
                        }
                    } else if let Some(enumeration) = self.model.member(name) {
                        self.sort(enumeration);
                    } else {
                        self.sort(name);
                    }
                }
                Expr::Binary(op, left, right) => {
                    self.joined |= matches!(op, SetOp::Join);
                    self.collect(left);
                    self.collect(right);
                }
                Expr::If(_, left, right) | Expr::ReachableFrom(left, right) => {
                    self.collect(left);
                    self.collect(right);
                }
                // A computed domain can hold integers that its sort does not.
                Expr::Select(_, of, domain, _) => match domain {
                    Some(domain) if self.model.sort_atoms(of).is_none() => self.collect(domain),
                    _ => self.sort(of),
                },
                Expr::Closure(inner) | Expr::Keys(inner) | Expr::At(_, inner) => {
                    self.collect(inner);
                }
                _ => self.others += 1,
            }
        }
    }
    let mut found = Found {
        model,
        scope,
        atoms: Vec::new(),
        values: BTreeMap::new(),
        others: 0,
        joined: false,
    };
    found.collect(edges);
    let counted = |values: usize, sure: bool| GraphValues {
        most: values.min(COUNTED_VALUES),
        sure: sure && values <= COUNTED_VALUES,
    };
    if found.others == 0 {
        let values = found.values.values().copied();
        return counted(values.fold(found.atoms.len(), usize::saturating_add), true);
    }
    // Both ends of every pair are atoms, or neither is.
    let of_atoms = !found.joined && !found.atoms.is_empty() && found.values.is_empty();
    if of_atoms || node_sorts(model).next().is_none() {
        return counted(atom_count(model), true);
    }
    // A part that is one value, such as a record, adds at most that value to
    // those of its sort.
    let sizes = node_sorts(model).filter_map(|sort| value_count(model, sort));
    let sort = sizes.fold(atom_count(model), usize::max);
    counted(sort.saturating_add(found.others), false)
}

/// The sorts without atoms that a graph can be over.
fn node_sorts(model: &Model) -> impl Iterator<Item = &str> {
    (model.ranges.iter().map(|sort| sort.name.as_str()))
        .chain(model.records.iter().map(|sort| sort.name.as_str()))
        .chain(model.sequences.iter().map(|sort| sort.name.as_str()))
        .chain(model.variants.iter().map(|sort| sort.name.as_str()))
        .chain(model.scope.ints.map(|_| INT))
}

/// How many values a sort without atoms has in the scope.
fn value_count(model: &Model, sort: &str) -> Option<usize> {
    if let Some((low, high)) = model.range_bounds(sort) {
        return usize::try_from(i128::from(high) - i128::from(low) + 1).ok();
    }
    if model.is_integer_sort(sort) {
        let (low, high) = model.scope.ints.filter(|_| model.range(sort).is_none())?;
        let low = if sort == NAT { low.max(0) } else { low };
        return usize::try_from((i128::from(high) - i128::from(low) + 1).max(0)).ok();
    }
    (model.value_domains().ok()?.iter())
        .find(|domain| domain.kind.name() == sort)
        .map(|domain| domain.size)
}

fn compose(left: &str, right: &str, id: usize) -> String {
    format!(
        "UNION {{{{<<t{id}[1], u{id}[2]>> : u{id} \\in {{w{id} \\in {right} : w{id}[1] = t{id}[2]}}}} : t{id} \\in {left}}}"
    )
}

/// `body` with `name` bound to the value of the set `previous`, which is
/// evaluated once. A LET definition that reads the previous level by name
/// would be evaluated at every reference: rtlc keeps no value of a LET
/// without arguments or captures that reads the state (plan 0136, candidate
/// 9), so a fixpoint level reading it once per element costs work
/// exponential in the number of levels (issue #287).
fn once(previous: &str, name: &str, body: &str) -> String {
    format!("UNION {{{body} : {name} \\in {{{previous}}}}}")
}

/// The value of `last`, bound to `name`, where `next` adds nothing to it. If
/// it does, `last` is no fixpoint, and the answer is an evaluation error
/// rather than a set that lacks values (#470).
fn fixpoint(last: &str, name: &str, next: &str) -> String {
    once(
        last,
        name,
        &format!(
            "(IF ({next}) \\subseteq {name} THEN {name} ELSE {{CHOOSE longer \\in {{}} : TRUE}})"
        ),
    )
}

/// Cartesian product expressed as nested one-binder maps and flattened with UNION.
fn product(left: &str, right: &str, id: usize) -> String {
    pairwise(&format!("<<x{id}, y{id}>>"), left, right, id)
}

/// `{f(x, y) : x \in left, y \in right}` with one binder per map.
fn pairwise(element: &str, left: &str, right: &str, id: usize) -> String {
    format!("UNION {{{{{element} : y{id} \\in {right}}} : x{id} \\in {left}}}")
}

/// Whether an action's updates or guards contain a `choose` (#320).
fn reads_choose(action: &Action) -> bool {
    let mut sorts = Vec::new();
    for guard in &action.guards {
        formula_choices(guard, &mut sorts);
    }
    for (_, value) in &action.assignments {
        expression_choices(value, &mut sorts);
    }
    !sorts.is_empty()
}

/// The sort of every `choose` in a formula (#320).
fn formula_choices<'a>(value: &'a Formula, out: &mut Vec<&'a str>) {
    match value {
        Formula::BesideConnective(..) => {
            unreachable!("comparisons beside a connective are removed by type checking")
        }
        Formula::Compare(_, left, right) => {
            expression_choices(left, out);
            expression_choices(right, out);
        }
        Formula::Ints(_, left, right) => {
            for side in [left, right] {
                match side {
                    Int::Count(value) | Int::Value(value) | Int::LocatedValue(value, _) => {
                        expression_choices(value, out)
                    }
                    Int::Literal(_) => {}
                }
            }
        }
        Formula::Mult(_, value) | Formula::Empty(value) | Formula::HasTag(value, _) => {
            expression_choices(value, out)
        }
        Formula::Not(inner) => formula_choices(inner, out),
        Formula::And(parts) => parts.iter().for_each(|part| formula_choices(part, out)),
        Formula::Or(left, right) | Formula::Implies(left, right) => {
            formula_choices(left, out);
            formula_choices(right, out);
        }
        Formula::Quantified(_, _, _, domain, body) => {
            if let Some(domain) = domain {
                expression_choices(domain, out);
            }
            formula_choices(body, out);
        }
    }
}

/// The sort of every `choose` in an expression (#320).
fn expression_choices<'a>(value: &'a Expr, out: &mut Vec<&'a str>) {
    match value {
        Expr::Choose(sort, _, inner) => {
            out.push(sort);
            expression_choices(inner, out);
        }
        Expr::Name(_) | Expr::None | Expr::Literal(_) | Expr::Variant(_, None) => {}
        Expr::SetLiteral(values)
        | Expr::Record(_, values)
        | Expr::Sequence(_, values)
        | Expr::Call(_, values) => values
            .iter()
            .for_each(|value| expression_choices(value, out)),
        Expr::With(..) => unreachable!("with is removed by type checking"),
        Expr::Match(..) => unreachable!("match is removed by type checking"),
        Expr::Row(..) => unreachable!("row assignments are removed by type checking"),
        Expr::If(condition, yes, no) => {
            formula_choices(condition, out);
            expression_choices(yes, out);
            expression_choices(no, out);
        }
        Expr::Select(_, _, domain, predicate) => {
            if let Some(domain) = domain {
                expression_choices(domain, out);
            }
            formula_choices(predicate, out);
        }
        Expr::Fold(fold) => {
            for part in [&fold.domain, &fold.init, &fold.body] {
                expression_choices(part, out);
            }
        }
        Expr::Sum(_, _, left, right)
        | Expr::Map(_, _, left, right)
        | Expr::Binary(_, left, right)
        | Expr::Arith(_, left, right)
        | Expr::Range(left, right)
        | Expr::Append(left, right)
        | Expr::Take(left, right)
        | Expr::RemoveAt(left, right)
        | Expr::RemoveAll(left, right)
        | Expr::ReachableFrom(left, right)
        | Expr::Index(left, right) => {
            expression_choices(left, out);
            expression_choices(right, out);
        }
        Expr::Count(inner)
        | Expr::Extremum(_, inner)
        | Expr::Field(inner, _)
        | Expr::Tail(inner)
        | Expr::Keys(inner)
        | Expr::Closure(inner)
        | Expr::Length(inner)
        | Expr::Elements(inner)
        | Expr::Variant(_, Some(inner))
        | Expr::Payload(inner, _)
        | Expr::At(_, inner) => expression_choices(inner, out),
    }
}

/// The sorts the model's `choose` expressions order, each once (#320).
fn chosen_sorts(model: &Model) -> std::collections::BTreeSet<&str> {
    let mut sorts = Vec::new();
    for value in model
        .facts
        .iter()
        .chain(&model.init)
        .chain(model.checks.iter().flat_map(Check::formulas))
        .chain(model.transitions.iter().flat_map(|check| &check.formulas))
        .chain(model.temporal.iter().flat_map(temporal_conditions))
        .chain(model.actions.iter().flat_map(|action| &action.guards))
    {
        formula_choices(value, &mut sorts);
    }
    for (_, value) in model
        .actions
        .iter()
        .flat_map(|action| &action.assignments)
        .chain(&model.derivations)
    {
        expression_choices(value, &mut sorts);
    }
    sorts.into_iter().collect()
}

fn tests_presence(formula: &Formula) -> bool {
    match formula {
        Formula::Mult(Mult::Some, _) => true,
        Formula::And(parts) => parts.iter().any(tests_presence),
        _ => false,
    }
}

/// The other guards that show a value is there, as the type checker reads them
/// (`Checker::assume`): `one e`, `key in domain`, which the domain of a
/// parameter is too, and `is(e, C)` for the payload of `e` (#396).
fn tests_one(formula: &Formula) -> bool {
    match formula {
        Formula::Mult(Mult::One, _)
        | Formula::Compare(Compare::In, _, _)
        | Formula::HasTag(_, _) => true,
        Formula::And(parts) => parts.iter().any(tests_one),
        _ => false,
    }
}

/// What the Alloy lowering must know of the expressions of a model.
#[derive(Default)]
struct CollectionFeatures {
    /// The capacity of each counted set or relation.
    pub counts: Vec<usize>,
    pub literals: Vec<i64>,
    pub sum: bool,
    pub map: bool,
    pub division: bool,
    /// The range of each arithmetic result, which the bit width holds.
    pub arithmetic: Vec<Option<IntegerRange>>,
}

impl CollectionFeatures {
    fn count_bound(&self) -> usize {
        self.counts.iter().copied().max().unwrap_or(0)
    }
}

fn collection_features(model: &Model, transitions_only: bool) -> CollectionFeatures {
    /// The model, the variables bound around the expression read, and what
    /// was found.
    struct Walk<'a> {
        model: &'a Model,
        bound: AlloyBound,
        features: CollectionFeatures,
    }
    impl Walk<'_> {
        /// Reads the body of a binder.
        fn bind(
            &mut self,
            variable: &str,
            sort: &str,
            domain: Option<&Expr>,
            body: impl FnOnce(&mut Self),
        ) {
            if let Some(domain) = domain {
                expression(domain, self);
            }
            let elements = alloy_bound_elements(self.model, &self.bound, sort, domain);
            self.bound.push((variable.to_owned(), elements));
            body(self);
            self.bound.pop();
        }
        fn count(&mut self, counted: &Expr) {
            let extent = alloy_extent(self.model, &self.bound, counted);
            self.features.counts.push(extent.size);
            expression(counted, self);
        }
        fn arithmetic(&mut self, value: &Expr) {
            let range = alloy_arithmetic_bounds(self.model, &self.bound, value);
            self.features.arithmetic.push(range);
        }
    }
    fn formula(value: &Formula, walk: &mut Walk<'_>) {
        match value {
            Formula::BesideConnective(..) => {
                unreachable!("comparisons beside a connective are removed by type checking")
            }
            Formula::Ints(_, left, right) => {
                for side in [left, right] {
                    match side {
                        Int::Count(counted) => walk.count(counted),
                        Int::Value(value) | Int::LocatedValue(value, _) => expression(value, walk),
                        Int::Literal(value) => walk.features.literals.push(*value),
                    }
                }
            }
            Formula::Compare(_, left, right) => {
                expression(left, walk);
                expression(right, walk);
            }
            Formula::Or(left, right) | Formula::Implies(left, right) => {
                formula(left, walk);
                formula(right, walk);
            }
            Formula::Mult(_, value) | Formula::Empty(value) => expression(value, walk),
            Formula::Not(inner) => formula(inner, walk),
            Formula::Quantified(_, variable, sort, domain, inner) => {
                walk.bind(variable, sort, domain.as_deref(), |walk| {
                    formula(inner, walk);
                });
            }
            Formula::And(parts) => parts.iter().for_each(|part| formula(part, walk)),
            Formula::HasTag(..) => {}
        }
    }
    fn expression(value: &Expr, walk: &mut Walk<'_>) {
        match value {
            Expr::Count(inner) => walk.count(inner),
            Expr::If(condition, yes, no) => {
                formula(condition, walk);
                expression(yes, walk);
                expression(no, walk);
            }
            Expr::Select(variable, sort, domain, predicate) => {
                walk.bind(variable, sort, domain.as_deref(), |walk| {
                    formula(predicate, walk);
                });
            }
            Expr::Sum(..) => walk.features.sum = true,
            Expr::Map(..) => walk.features.map = true,
            Expr::Literal(literal) => walk.features.literals.push(*literal),
            Expr::Arith(operator, left, right) => {
                walk.features.division |= matches!(operator, Arith::Div | Arith::Mod);
                walk.arithmetic(value);
                expression(left, walk);
                expression(right, walk);
            }
            // The integers between the ends hold no value past them.
            Expr::Range(low, high) => {
                walk.arithmetic(low);
                walk.arithmetic(high);
                expression(low, walk);
                expression(high, walk);
            }
            Expr::At(_, inner)
            | Expr::Keys(inner)
            | Expr::Closure(inner)
            | Expr::Choose(_, _, inner) => expression(inner, walk),
            Expr::Binary(_, left, right) | Expr::ReachableFrom(left, right) => {
                expression(left, walk);
                expression(right, walk);
            }
            Expr::Name(_) | Expr::None => {}
            // Every other expression is listed, so that one the lowering
            // writes is not passed over: a number it holds would wrap.
            // `alloy_supports` refuses these.
            Expr::Extremum(..)
            | Expr::Fold(..)
            | Expr::Record(..)
            | Expr::Field(..)
            | Expr::Sequence(..)
            | Expr::Append(..)
            | Expr::Tail(_)
            | Expr::Take(..)
            | Expr::RemoveAt(..)
            | Expr::RemoveAll(..)
            | Expr::Length(_)
            | Expr::Elements(_)
            | Expr::Index(..)
            | Expr::Variant(..)
            | Expr::Payload(..) => {}
            Expr::SetLiteral(_)
            | Expr::Call(..)
            | Expr::With(..)
            | Expr::Match(..)
            | Expr::Row(..) => unreachable!("removed by type checking"),
        }
    }
    let mut walk = Walk {
        model,
        bound: Vec::new(),
        features: CollectionFeatures::default(),
    };
    if transitions_only {
        for judged in model.transitions.iter().flat_map(|check| &check.formulas) {
            formula(judged, &mut walk);
        }
    } else {
        for condition in model
            .facts
            .iter()
            .chain(&model.init)
            .chain(model.checks.iter().flat_map(Check::formulas))
            // Only `until` and `unless` have an Alloy command (#323).
            .chain(
                model
                    .temporal
                    .iter()
                    .filter(|check| check.until.is_some())
                    .flat_map(temporal_conditions),
            )
            .chain(model.actions.iter().flat_map(|action| &action.guards))
        {
            formula(condition, &mut walk);
        }
        for (_, value) in model.actions.iter().flat_map(|action| &action.assignments) {
            expression(value, &mut walk);
        }
    }
    walk.features
}

/// The phase and ends of `low..high`, possibly read in one phase.
fn range_operand(expression: &Expr) -> Option<(Option<Phase>, &Expr, &Expr)> {
    match expression {
        Expr::Range(low, high) => Some((None, low, high)),
        Expr::At(phase, inner) => match inner.as_ref() {
            Expr::Range(low, high) => Some((Some(*phase), low, high)),
            _ => None,
        },
        _ => None,
    }
}

/// The conditions of a temporal property: the response, the trigger, and
/// the condition that lasts of `until` and `unless` (#323).
fn temporal_conditions(check: &TemporalCheck) -> impl Iterator<Item = &Formula> {
    std::iter::once(&check.formula)
        .chain(&check.trigger)
        .chain(check.until.as_ref().map(|until| &until.hold))
}
