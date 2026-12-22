//! Linear integer arithmetic for `solve_cdcl` (plan 0177): the general
//! simplex of Dutertre and de Moura over exact rationals with Bland's rule,
//! and branch and bound for integer values.
//!
//! A conflict names the rows whose bounds refute the system. Branch bounds
//! carry no row, so the union of the rows of every refuted leaf refutes the
//! rows at the root over the integers.
use crate::cdcl::Budget;
use num_bigint::BigInt;
use num_traits::{One, Signed, Zero};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn gcd(a: &BigInt, b: &BigInt) -> BigInt {
    let (mut a, mut b) = (a.abs(), b.abs());
    while !b.is_zero() {
        let rest = &a % &b;
        a = b;
        b = rest;
    }
    a
}

/// `a / b` rounded toward negative infinity, for `b > 0`.
pub(crate) fn floor_div(a: &BigInt, b: &BigInt) -> BigInt {
    let quotient = a / b;
    if a.is_negative() && !(a % b).is_zero() {
        quotient - 1
    } else {
        quotient
    }
}

/// A reduced fraction with a positive denominator.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Q {
    n: BigInt,
    d: BigInt,
}

impl Q {
    fn int(n: BigInt) -> Self {
        Q {
            n,
            d: BigInt::one(),
        }
    }
    fn zero() -> Self {
        Q::int(BigInt::zero())
    }
    fn new(n: BigInt, d: BigInt) -> Self {
        let (n, d) = if d.is_negative() { (-n, -d) } else { (n, d) };
        let g = gcd(&n, &d);
        if g.is_one() || g.is_zero() {
            Q { n, d }
        } else {
            Q {
                n: n / &g,
                d: d / &g,
            }
        }
    }
    fn is_zero(&self) -> bool {
        self.n.is_zero()
    }
    fn is_int(&self) -> bool {
        self.d.is_one()
    }
    fn add(&self, other: &Q) -> Q {
        if self.d == other.d {
            return Q::new(&self.n + &other.n, self.d.clone());
        }
        Q::new(&self.n * &other.d + &other.n * &self.d, &self.d * &other.d)
    }
    fn sub(&self, other: &Q) -> Q {
        self.add(&other.neg())
    }
    fn mul(&self, other: &Q) -> Q {
        Q::new(&self.n * &other.n, &self.d * &other.d)
    }
    fn div(&self, other: &Q) -> Q {
        Q::new(&self.n * &other.d, &self.d * &other.n)
    }
    fn neg(&self) -> Q {
        Q {
            n: -&self.n,
            d: self.d.clone(),
        }
    }
    fn floor(&self) -> BigInt {
        floor_div(&self.n, &self.d)
    }
    fn ceil(&self) -> BigInt {
        -floor_div(&-&self.n, &self.d)
    }
}

impl PartialOrd for Q {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Q {
    fn cmp(&self, other: &Self) -> Ordering {
        (&self.n * &other.d).cmp(&(&other.n * &self.d))
    }
}

/// `sum of coefficient * slot <= bound`; slot 0 is the constant zero.
pub(crate) struct Row {
    pub terms: Vec<(usize, BigInt)>,
    pub bound: BigInt,
}

pub(crate) enum Outcome {
    /// An integer value for every slot of the rows but 0.
    Sat(BTreeMap<usize, BigInt>),
    /// Rows that have no integer solution together.
    Conflict(Vec<usize>),
}

/// A bound and the row it comes from, none for a branch.
type Bound = Option<(Q, Option<usize>)>;

struct Simplex {
    /// Per tableau row, the basic variable as coefficients of all
    /// variables; nonzero at nonbasic ones only.
    coefficients: Vec<Vec<Q>>,
    basic_of: Vec<usize>,
    row_of: Vec<Option<usize>>,
    value: Vec<Q>,
    lower: Vec<Bound>,
    upper: Vec<Bound>,
}

/// The deepest branch and bound; deeper counts as running out of work, so
/// the recursion stays within the stack.
const DEPTH: usize = 512;

impl Simplex {
    fn below_lower(&self, var: usize) -> bool {
        matches!(&self.lower[var], Some((bound, _)) if self.value[var] < *bound)
    }
    fn above_upper(&self, var: usize) -> bool {
        matches!(&self.upper[var], Some((bound, _)) if self.value[var] > *bound)
    }
    fn can_increase(&self, var: usize) -> bool {
        !matches!(&self.upper[var], Some((bound, _)) if self.value[var] >= *bound)
    }
    fn can_decrease(&self, var: usize) -> bool {
        !matches!(&self.lower[var], Some((bound, _)) if self.value[var] <= *bound)
    }

    /// Sets a nonbasic variable, moving the basic ones with it.
    fn update(&mut self, var: usize, to: Q) {
        let delta = to.sub(&self.value[var]);
        for (row, coefficients) in self.coefficients.iter().enumerate() {
            let c = &coefficients[var];
            if !c.is_zero() {
                let basic = self.basic_of[row];
                self.value[basic] = self.value[basic].add(&c.mul(&delta));
            }
        }
        self.value[var] = to;
    }

    fn pivot(&mut self, row: usize, entering: usize, to: Q) {
        let leaving = self.basic_of[row];
        let a = self.coefficients[row][entering].clone();
        let theta = to.sub(&self.value[leaving]).div(&a);
        self.value[leaving] = to;
        self.value[entering] = self.value[entering].add(&theta);
        for (other, coefficients) in self.coefficients.iter().enumerate() {
            if other != row && !coefficients[entering].is_zero() {
                let basic = self.basic_of[other];
                self.value[basic] = self.value[basic].add(&coefficients[entering].mul(&theta));
            }
        }
        // entering = (leaving - sum of the others) / a.
        let mut solved: Vec<Q> = self.coefficients[row]
            .iter()
            .map(|c| c.neg().div(&a))
            .collect();
        solved[entering] = Q::zero();
        solved[leaving] = Q::int(BigInt::one()).div(&a);
        for (other, coefficients) in self.coefficients.iter_mut().enumerate() {
            if other == row || coefficients[entering].is_zero() {
                continue;
            }
            let c = std::mem::replace(&mut coefficients[entering], Q::zero());
            for (var, s) in solved.iter().enumerate() {
                if !s.is_zero() {
                    coefficients[var] = coefficients[var].add(&c.mul(s));
                }
            }
        }
        self.coefficients[row] = solved;
        self.basic_of[row] = entering;
        self.row_of[entering] = Some(row);
        self.row_of[leaving] = None;
    }

    /// A rational point within every bound, or the bounds that refute
    /// them, as the rows they come from and whether a branch bound is
    /// among them.
    fn check(&mut self, budget: &mut Budget<'_>) -> Result<Result<(), BTreeSet<usize>>, ()> {
        loop {
            budget.tick()?;
            let violated = (0..self.value.len())
                .filter(|var| self.row_of[*var].is_some())
                .find(|var| self.below_lower(*var) || self.above_upper(*var));
            let Some(basic) = violated else {
                return Ok(Ok(()));
            };
            let row = self.row_of[basic].expect("basic");
            let raise = self.below_lower(basic);
            let entering = (0..self.value.len()).find(|var| {
                let c = &self.coefficients[row][*var];
                if c.is_zero() {
                    return false;
                }
                let positive = c.n.is_positive();
                if positive == raise {
                    self.can_increase(*var)
                } else {
                    self.can_decrease(*var)
                }
            });
            let Some(entering) = entering else {
                // Each nonbasic variable of the row is at the bound that
                // keeps the basic one out of its own.
                let mut rows = BTreeSet::new();
                let own = if raise {
                    &self.lower[basic]
                } else {
                    &self.upper[basic]
                };
                rows.extend(own.as_ref().and_then(|(_, row)| *row));
                for (var, c) in self.coefficients[row].iter().enumerate() {
                    if c.is_zero() {
                        continue;
                    }
                    let bound = if c.n.is_positive() == raise {
                        &self.upper[var]
                    } else {
                        &self.lower[var]
                    };
                    rows.extend(bound.as_ref().and_then(|(_, row)| *row));
                }
                return Ok(Err(rows));
            };
            let to = if raise {
                self.lower[basic].as_ref().expect("violated").0.clone()
            } else {
                self.upper[basic].as_ref().expect("violated").0.clone()
            };
            self.pivot(row, entering, to);
        }
    }

    fn tighten(&mut self, var: usize, bound: Q, upper: bool) {
        let slot = if upper {
            &mut self.upper[var]
        } else {
            &mut self.lower[var]
        };
        *slot = Some((bound.clone(), None));
        let outside = if upper {
            self.value[var] > bound
        } else {
            self.value[var] < bound
        };
        if self.row_of[var].is_none() && outside {
            self.update(var, bound);
        }
    }

    /// Branch and bound over the first `integers` variables.
    fn branch(
        &mut self,
        integers: usize,
        budget: &mut Budget<'_>,
        depth: usize,
    ) -> Result<Result<(), BTreeSet<usize>>, ()> {
        if depth > DEPTH {
            return Err(());
        }
        if let Err(rows) = self.check(budget)? {
            return Ok(Err(rows));
        }
        let Some(var) = (0..integers).find(|var| !self.value[*var].is_int()) else {
            return Ok(Ok(()));
        };
        let value = self.value[var].clone();
        let mut refuted = BTreeSet::new();
        for upper in [true, false] {
            let saved = (self.lower[var].clone(), self.upper[var].clone());
            let bound = Q::int(if upper { value.floor() } else { value.ceil() });
            self.tighten(var, bound, upper);
            match self.branch(integers, budget, depth + 1)? {
                Ok(()) => return Ok(Ok(())),
                Err(rows) => refuted.extend(rows),
            }
            (self.lower[var], self.upper[var]) = saved;
        }
        Ok(Err(refuted))
    }
}

/// Whether the rows have an integer solution.
pub(crate) fn solve(rows: &[Row], budget: &mut Budget<'_>) -> Result<Outcome, ()> {
    let mut slots: BTreeMap<usize, usize> = BTreeMap::new();
    for row in rows {
        for (slot, _) in &row.terms {
            if *slot != 0 {
                let next = slots.len();
                slots.entry(*slot).or_insert(next);
            }
        }
    }
    let n = slots.len();
    let width = n + rows.len();
    let mut simplex = Simplex {
        coefficients: Vec::with_capacity(rows.len()),
        basic_of: Vec::with_capacity(rows.len()),
        row_of: vec![None; width],
        value: vec![Q::zero(); width],
        lower: vec![None; width],
        upper: vec![None; width],
    };
    for (index, row) in rows.iter().enumerate() {
        let mut coefficients = vec![Q::zero(); width];
        for (slot, c) in &row.terms {
            if *slot != 0 {
                let var = slots[slot];
                coefficients[var] = coefficients[var].add(&Q::int(c.clone()));
            }
        }
        let slack = n + index;
        simplex.coefficients.push(coefficients);
        simplex.basic_of.push(slack);
        simplex.row_of[slack] = Some(index);
        simplex.upper[slack] = Some((Q::int(row.bound.clone()), Some(index)));
    }
    Ok(match simplex.branch(n, budget, 0)? {
        Ok(()) => Outcome::Sat(
            slots
                .iter()
                .map(|(slot, var)| (*slot, simplex.value[*var].n.clone()))
                .collect(),
        ),
        Err(rows) => Outcome::Conflict(rows.into_iter().collect()),
    })
}
