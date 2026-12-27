//! Packed functions from atom keys to ordinal values. A word holds the rows
//! of as many keys as fit, and a relation takes as many words as it needs.
use crate::graph::Graph;
use idealis_syntax::Mult;
use std::sync::Arc;

pub(crate) struct Layout {
    /// Least significant row is the first declared key.
    rows: Vec<(u64, u64)>,
    radix: u64,
    limit: u64,
    count: usize,
    required: bool,
    allowed: Option<Arc<[u64]>>,
    /// The atoms that the digits from 1 stand for, where the values have
    /// atoms (#455).
    atoms: Option<Arc<[u64]>>,
    /// The keys of all words of the relation.
    keys: u64,
}

impl Layout {
    /// The words of a relation from `keys` to a sort of `values` values.
    /// `allowed` has the digits that keep the declaration, in order.
    pub(crate) fn words(
        keys: &[u64],
        values: usize,
        mult: Mult,
        allowed: Option<Arc<[u64]>>,
        atoms: Option<Arc<[u64]>>,
    ) -> Option<Vec<Self>> {
        let radix = u64::try_from(values).ok()?.checked_add(1)?;
        let required = mult == Mult::One;
        let choices = allowed.as_ref().map_or(values, |codes| codes.len());
        let fits = |rows: &usize| radix.checked_pow(*rows as u32).is_some();
        let rows = (1..=keys.len().max(1)).rev().find(fits)?;
        let all = keys.iter().fold(0, |mask, key| mask | key);
        // A relation without keys has a word as well.
        let words = keys.chunks(rows).chain(keys.is_empty().then_some(keys));
        words
            .map(|keys| {
                let rows = (keys.iter().enumerate())
                    .map(|(index, &key)| (key, radix.pow(index as u32)))
                    .collect();
                Some(Self {
                    rows,
                    radix,
                    limit: radix.pow(keys.len() as u32),
                    count: (choices + usize::from(!required)).checked_pow(keys.len() as u32)?,
                    required,
                    allowed: allowed.clone(),
                    atoms: atoms.clone(),
                    keys: all,
                })
            })
            .collect()
    }

    pub(crate) fn mult(&self) -> Mult {
        if self.required { Mult::One } else { Mult::Lone }
    }

    /// The keys that have a row in this word.
    pub(crate) fn key_mask(&self) -> u64 {
        self.rows.iter().fold(0, |mask, (key, _)| mask | key)
    }

    /// The keys that have a row in this word or another.
    pub(crate) fn all_keys(&self) -> u64 {
        self.keys
    }

    /// The atoms of the values, or none where they have codes of their own.
    pub(crate) fn atoms(&self) -> Option<&Arc<[u64]>> {
        self.atoms.as_ref()
    }

    /// The digit of a set of at most one atom, and none for another set.
    pub(crate) fn digit_of(&self, atoms: u64) -> Option<u64> {
        if atoms == 0 {
            return Some(0);
        }
        let place = self
            .atoms
            .as_ref()?
            .iter()
            .position(|&atom| atom == atoms)?;
        Some(place as u64 + 1)
    }

    fn atom(&self, digit: u64) -> u64 {
        let atoms = self.atoms.as_ref().expect("values with atoms");
        (digit as usize)
            .checked_sub(1)
            .map_or(0, |place| atoms[place])
    }

    /// The atoms in the rows of some keys.
    pub(crate) fn image(&self, word: u64, keys: u64) -> u64 {
        if keys.is_power_of_two() {
            return self.atom(self.row(word, keys));
        }
        (self.rows.iter())
            .filter(|(key, _)| keys & key != 0)
            .fold(0, |atoms, (_, weight)| {
                atoms | self.atom(self.digit(word, *weight))
            })
    }

    /// The keys whose row has one of some atoms.
    pub(crate) fn preimage(&self, word: u64, atoms: u64) -> u64 {
        self.values(word)
            .filter(|&(_, digit)| self.atom(digit) & atoms != 0)
            .fold(0, |keys, (key, _)| keys | key)
    }

    /// The word of the rows of a graph, or none if a key has two values, or
    /// lies outside its sort.
    pub(crate) fn pack(&self, graph: &Graph) -> Option<u64> {
        if graph.keys() & !self.keys != 0 {
            return None;
        }
        (self.rows.iter()).try_fold(0, |word, (key, weight)| {
            Some(word + self.digit_of(graph.image(*key))? * weight)
        })
    }

    /// The word of the pairs of a key and the code of its value, or none if a
    /// key has two values, or lies outside its sort.
    pub(crate) fn pack_codes(&self, pairs: &[(u64, u64)]) -> Option<u64> {
        pairs.iter().try_fold(0, |word, &(key, code)| {
            match self.rows.iter().find(|(own, _)| *own == key) {
                Some(&(_, weight)) => match self.digit(word, weight) {
                    0 => Some(word + code * weight),
                    own => (own == code).then_some(word),
                },
                // Another word has its row.
                None => (key & self.keys != 0).then_some(word),
            }
        })
    }

    /// The pairs of a key and an atom in the rows.
    pub(crate) fn pairs(&self, word: u64) -> impl Iterator<Item = (u64, u64)> + '_ {
        (self.values(word)).map(|(key, digit)| (key, self.atom(digit)))
    }

    /// Every pair of a key of this word and a value's atom.
    pub(crate) fn all_pairs(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        let atoms = self.atoms.iter().flat_map(|atoms| atoms.iter().copied());
        (self.rows.iter()).flat_map(move |&(key, _)| atoms.clone().map(move |atom| (key, atom)))
    }

    fn digit(&self, word: u64, weight: u64) -> u64 {
        (word / weight) % self.radix
    }

    pub(crate) fn values(&self, word: u64) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.rows.iter().filter_map(move |&(key, weight)| {
            let value = self.digit(word, weight);
            (value != 0).then_some((key, value))
        })
    }

    pub(crate) fn keys(&self, word: u64) -> u64 {
        self.values(word).fold(0, |mask, (key, _)| mask | key)
    }

    pub(crate) fn row(&self, word: u64, key: u64) -> u64 {
        self.rows
            .iter()
            .find(|(own, _)| *own == key)
            .map_or(0, |(_, weight)| self.digit(word, *weight))
    }

    pub(crate) fn admits(&self, word: u64) -> bool {
        if word >= self.limit {
            return false;
        }
        let Some(allowed) = &self.allowed else {
            return !self.required || self.values(word).count() == self.rows.len();
        };
        self.rows.iter().all(|(_, weight)| {
            let digit = self.digit(word, *weight);
            if digit == 0 {
                !self.required
            } else {
                allowed.binary_search(&digit).is_ok()
            }
        })
    }

    pub(crate) fn candidate_count(&self) -> usize {
        self.count
    }

    pub(crate) fn candidate(&self, ordinal: usize) -> u64 {
        if let Some(codes) = &self.allowed {
            let base = codes.len() + usize::from(!self.required);
            let mut remaining = ordinal;
            return self.rows.iter().fold(0, |code, (_, weight)| {
                let digit = (remaining % base + usize::from(self.required))
                    .checked_sub(1)
                    .map_or(0, |index| codes[index]);
                remaining /= base;
                code + digit * weight
            });
        }
        if self.count as u64 == self.limit {
            return ordinal as u64;
        }
        let first = u64::from(self.required);
        let base = self.radix - first;
        let mut remaining = ordinal as u64;
        self.rows.iter().fold(0, |code, (_, weight)| {
            let digit = remaining % base + first;
            remaining /= base;
            code + digit * weight
        })
    }

    /// The rows that `fixed` leaves open, and the word of those it gives a
    /// value; none if the declaration refuses one of them.
    pub(crate) fn fix(&self, fixed: &[(u64, u64)]) -> Option<(Self, u64)> {
        let mut open = Vec::new();
        let mut word = 0;
        for &(key, weight) in &self.rows {
            let Some((_, value)) = fixed.iter().find(|(own, _)| *own == key) else {
                open.push((key, weight));
                continue;
            };
            let admitted = match (&self.allowed, *value) {
                (_, 0) => !self.required,
                (Some(allowed), value) => allowed.binary_search(&value).is_ok(),
                (None, value) => value < self.radix,
            };
            if !admitted {
                return None;
            }
            word += value * weight;
        }
        let values = (self.allowed.as_ref()).map_or(self.radix as usize - 1, |codes| codes.len());
        let count = (values + usize::from(!self.required)).pow(open.len() as u32);
        let open = Self {
            rows: open,
            count,
            allowed: self.allowed.clone(),
            atoms: self.atoms.clone(),
            ..*self
        };
        Some((open, word))
    }

    pub(crate) fn contains(&self, left: u64, right: u64) -> bool {
        self.rows.iter().all(|(_, weight)| {
            let value = self.digit(left, *weight);
            value == 0 || value == self.digit(right, *weight)
        })
    }

    /// The rows of both sides, or none if a key has two values: a digit
    /// holds one.
    fn union(&self, left: u64, right: u64) -> Option<u64> {
        self.rows.iter().try_fold(0, |word, (_, weight)| {
            let (left, right) = (self.digit(left, *weight), self.digit(right, *weight));
            (left == 0 || right == 0 || left == right).then(|| word + left.max(right) * weight)
        })
    }

    /// The rows as a relation stores them, or none if they break its
    /// declaration: a key has two values, or lies outside its sort (#427).
    pub(crate) fn store(&self, op: Operation, left: u64, right: u64) -> Option<u64> {
        match op {
            Operation::Product if right != 0 && left & !self.keys != 0 => None,
            Operation::Union => self.union(left, right),
            _ => Some(self.evaluate(op, left, right)),
        }
    }

    pub(crate) fn evaluate(&self, op: Operation, left: u64, right: u64) -> u64 {
        match op {
            Operation::Union => self
                .union(left, right)
                .expect("rows that meet are supported only in an assignment"),
            Operation::Product => self
                .rows
                .iter()
                .filter(|(key, _)| left & key != 0)
                .map(|(_, weight)| right * weight)
                .sum(),
            Operation::WithoutKeys => self
                .rows
                .iter()
                .filter(|(key, _)| right & key == 0)
                .map(|(_, weight)| self.digit(left, *weight) * weight)
                .sum(),
            Operation::Override => self
                .rows
                .iter()
                .map(|(_, weight)| {
                    let update = self.digit(right, *weight);
                    let value = if update == 0 {
                        self.digit(left, *weight)
                    } else {
                        update
                    };
                    value * weight
                })
                .sum(),
            Operation::Difference | Operation::Intersection => self
                .rows
                .iter()
                .filter(|(_, weight)| {
                    let equal = self.digit(left, *weight) == self.digit(right, *weight);
                    equal == matches!(op, Operation::Intersection)
                })
                .map(|(_, weight)| self.digit(left, *weight) * weight)
                .sum(),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Operation {
    Product,
    Union,
    WithoutKeys,
    Override,
    Difference,
    Intersection,
}
