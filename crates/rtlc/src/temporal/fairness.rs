use super::{
    Arena, AtomCache, CoreError, EdgePosition, EdgePredicate, EvalContext, Formula, Pool,
    evaluate_atom,
};
use std::collections::HashSet;

/// Recurrence needs a witness edge. Each Streett pair needs a recurrence
/// witness or a loop on which its persistence predicate always holds.
#[derive(Default)]
pub(super) struct Fairness {
    recurring: Vec<usize>,
    streett: Vec<(EdgePredicate, usize)>,
    checked_only: Vec<EdgePredicate>,
}

impl Fairness {
    pub(super) fn classify<'p>(
        pool: &Pool<'p>,
        conjuncts: Vec<usize>,
        arena: &mut Arena<'p>,
    ) -> Result<Option<Self>, CoreError> {
        let mut fairness = Self::default();
        let mut todo: Vec<_> = conjuncts.into_iter().map(|id| (id, true)).collect();
        while let Some((id, active)) = todo.pop() {
            match pool.formulas[id] {
                Formula::True => {}
                Formula::False if !active => {}
                Formula::And(left, right) => todo.extend([(right, active), (left, active)]),
                Formula::Recurring(_) if active => fairness.recurring.push(id),
                Formula::Recurring(predicate) => fairness.checked_only.push(predicate),
                Formula::Or(left, right) => {
                    if let Some((q, p)) =
                        streett_pair(pool, left, right).or_else(|| streett_pair(pool, right, left))
                    {
                        if active {
                            fairness.streett.push((q, p));
                        } else {
                            // Tableau expansion evaluates both arms of an Or.
                            // Keep evaluation errors visible in an inactive arm.
                            fairness.checked_only.extend([q, recurring(pool, p)]);
                        }
                    } else if let Some(value) = constant(pool, left, arena)? {
                        todo.push((right, active && !value));
                    } else if let Some(value) = constant(pool, right, arena)? {
                        todo.push((left, active && !value));
                    } else {
                        return Ok(None);
                    }
                }
                Formula::Atom(..)
                    if constant(pool, id, arena)?.is_some_and(|value| value || !active) => {}
                _ => return Ok(None),
            }
            if fairness.recurring.len() + 2 * fairness.streett.len() > u64::BITS as usize {
                return Ok(None);
            }
        }
        Ok((!fairness.streett.is_empty() || !fairness.recurring.is_empty()).then_some(fairness))
    }

    pub(super) fn recurrence_bits(&self) -> u64 {
        if self.recurring.len() == u64::BITS as usize {
            u64::MAX
        } else {
            (1 << self.recurring.len()) - 1
        }
    }

    /// Each pair uses one bit for persistence Q and then one for recurrence P.
    pub(super) fn pair_bits(&self) -> impl Iterator<Item = (u64, u64)> {
        (0..self.streett.len()).map(|pair| {
            let q = 1 << (self.recurring.len() + 2 * pair);
            (q, q << 1)
        })
    }
}

fn streett_pair(
    pool: &Pool<'_>,
    persistence: usize,
    recurrence: usize,
) -> Option<(EdgePredicate, usize)> {
    let Formula::Until(truth, inner) = pool.formulas[persistence] else {
        return None;
    };
    let Formula::Release(falsity, condition) = pool.formulas[inner] else {
        return None;
    };
    if !matches!(pool.formulas[truth], Formula::True)
        || !matches!(pool.formulas[falsity], Formula::False)
        || !matches!(pool.formulas[recurrence], Formula::Recurring(_))
    {
        return None;
    }
    Some((pool.edge_predicate(condition)?, recurrence))
}

fn constant<'p>(
    pool: &Pool<'p>,
    id: usize,
    arena: &mut Arena<'p>,
) -> Result<Option<bool>, CoreError> {
    let Formula::Atom(expression, negative, lexical) = &pool.formulas[id] else {
        return Ok(None);
    };
    if !expression.is_constant() {
        return Ok(None);
    }
    match evaluate_atom(
        expression,
        *negative,
        lexical,
        EvalContext::new(&[], &[]),
        arena,
    ) {
        Ok(value) => Ok(Some(value)),
        Err(error) if matches!(error.code, "protocol" | "value") => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) struct Labels<'a> {
    pub(super) fairness: &'a Fairness,
    masks: Vec<u64>,
    known: Vec<u64>,
    entered: HashSet<usize>,
}

impl<'a> Labels<'a> {
    pub(super) fn new(fairness: &'a Fairness, edge_count: usize) -> Option<Self> {
        let mut masks = Vec::new();
        masks.try_reserve_exact(edge_count).ok()?;
        masks.resize(edge_count, 0);
        let words = edge_count.div_ceil(u64::BITS as usize);
        let mut known = Vec::new();
        known.try_reserve_exact(words).ok()?;
        known.resize(words, 0);
        Some(Self {
            fairness,
            masks,
            known,
            entered: HashSet::new(),
        })
    }

    pub(super) fn evaluate<'p>(
        &mut self,
        pool: &Pool<'p>,
        ctx: EvalContext<'_, 'p>,
        cache: &mut AtomCache,
        position: EdgePosition,
        arena: &mut Arena<'p>,
    ) -> Result<u64, CoreError> {
        let slot = &mut self.masks[position.edge];
        let known = &mut self.known[position.edge / u64::BITS as usize];
        let bit = 1 << (position.edge % u64::BITS as usize);
        if *known & bit != 0 {
            return Ok(*slot);
        }

        self.entered.clear();
        let mut mask = 0;
        let mut evaluate = |predicate: EdgePredicate| {
            arena.tick()?;
            predicate.evaluate(pool, ctx, &mut self.entered, cache, position, arena)
        };
        for (bit, id) in self.fairness.recurring.iter().enumerate() {
            if evaluate(recurring(pool, *id))? {
                mask |= 1 << bit;
            }
        }
        for ((persistence, id), (q, p)) in
            self.fairness.streett.iter().zip(self.fairness.pair_bits())
        {
            if evaluate(recurring(pool, *id))? {
                mask |= p;
            }
            if evaluate(*persistence)? {
                mask |= q;
            }
        }
        for predicate in &self.fairness.checked_only {
            evaluate(*predicate)?;
        }
        *slot = mask;
        *known |= bit;
        Ok(mask)
    }
}

fn recurring(pool: &Pool<'_>, id: usize) -> EdgePredicate {
    let Formula::Recurring(predicate) = pool.formulas[id] else {
        unreachable!("classified recurrence");
    };
    predicate
}
