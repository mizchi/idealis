//! Reference evaluation and replay for checked Idealis models.

mod initial;
pub mod reference;
mod unroll;

pub use initial::{
    Definition, conjuncts, fixed_initial_values, initial_definitions, lacks_first_value,
    with_fixed_values,
};
pub use unroll::{written_out, written_out_but_loops};

use idealis_syntax::Model;

/// Why a behavior parameter's domain (#321) may hold an integer outside
/// `scope Int`, if it may: an integer member, or a field or payload of a
/// structured member. The checkers range the parameters of a sort over the
/// values of the scope; a member outside it would be dropped and the
/// answer would claim less than the model says, so every checker refuses
/// such a model. The ends are estimated with the values the facts and the
/// config pin, as for a range bound by a quantifier (#267).
pub fn parameter_domain_outside_scope(model: &Model) -> Option<String> {
    let (low, high) = model.scope.ints?;
    let pinned: std::collections::BTreeMap<_, _> = fixed_initial_values(model)
        .into_iter()
        .filter(|(name, _)| model.relation(name).is_some_and(|r| !r.var))
        .collect();
    model.actions.iter().find_map(|action| {
        let domains: std::collections::BTreeMap<_, _> = action
            .domains
            .iter()
            .map(|(param, domain)| (param.as_str(), with_fixed_values(domain, &pinned)))
            .collect();
        action
            .params
            .iter()
            .enumerate()
            .find_map(|(index, (param, _))| {
                let domain = domains.get(param.as_str())?;
                // `b: a..a` reads the values of `a`, which may leave the scope.
                let earlier: Vec<_> = action.params[..index]
                    .iter()
                    .map(|(name, sort)| (name.as_str(), sort.as_str(), domains.get(name.as_str())))
                    .collect();
                let inside = match idealis_syntax::parameter_element_bounds(model, &earlier, domain)
                {
                    Some(Some((first, last))) => {
                        first >= i128::from(low) && last <= i128::from(high)
                    }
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
