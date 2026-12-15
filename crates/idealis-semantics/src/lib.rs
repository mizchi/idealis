//! Reference evaluation and replay for checked Idealis models.

mod initial;
pub mod reference;

pub use initial::{fixed_initial_values, with_fixed_values};

use idealis_syntax::Model;

/// Why a behavior parameter's domain (#321) may hold an integer outside
/// `scope Int`, if it may. The checkers range an integer parameter over
/// the scope's integers; a domain member outside it would be dropped and
/// the answer would claim less than the model says, so every checker
/// refuses such a model. The ends are estimated with the values the facts
/// and the config pin, as for a range bound by a quantifier (#267).
pub fn parameter_domain_outside_scope(model: &Model) -> Option<String> {
    let (low, high) = model.scope.ints?;
    let pinned: std::collections::BTreeMap<_, _> = fixed_initial_values(model)
        .into_iter()
        .filter(|(name, _)| model.relation(name).is_some_and(|r| !r.var))
        .collect();
    model.actions.iter().find_map(|action| {
        action.params.iter().find_map(|(param, sort)| {
            let domain = action.domains.get(param)?;
            if !matches!(sort.as_str(), idealis_syntax::INT | idealis_syntax::NAT) {
                return None;
            }
            let domain = with_fixed_values(domain, &pinned);
            let inside = match idealis_syntax::integer_element_bounds(model, &domain) {
                Some(Some((first, last))) => first >= i128::from(low) && last <= i128::from(high),
                Some(None) => true,
                None => false,
            };
            (!inside).then(|| {
                format!(
                    "{}: the domain of {param} may hold integers outside the scope Int",
                    action.name
                )
            })
        })
    })
}
