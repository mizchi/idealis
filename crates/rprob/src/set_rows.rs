//! Relations of sets with bits of their own (#457). A word holds the rows of
//! as many keys as fit, and a relation takes as many words as it needs.
use crate::graph::Graph;

pub(crate) struct Layout {
    /// The keys of this word in the order of their sort, each with the place
    /// of its row.
    rows: Vec<(u64, u32)>,
    /// The atoms that a row may hold. A row has a bit for each atom from the
    /// first of them to the last, so they keep their order.
    values: u64,
    /// The keys of all words of the relation.
    keys: u64,
}

impl Layout {
    /// The words of a relation from `keys` to `values`.
    pub(crate) fn words(keys: &[u64], values: &[u64]) -> Vec<Self> {
        let all = |atoms: &[u64]| atoms.iter().fold(0_u64, |mask, atom| mask | atom);
        let (values, own) = (all(values), all(keys));
        let width = match values {
            0 => 1,
            _ => u64::BITS - values.leading_zeros() - values.trailing_zeros(),
        };
        let rows = (u64::BITS / width) as usize;
        // A relation without keys has a word as well.
        let words = keys.chunks(rows).chain(keys.is_empty().then_some(keys));
        words
            .map(|keys| Self {
                rows: (keys.iter().copied())
                    .zip((0..).step_by(width as usize))
                    .collect(),
                values,
                keys: own,
            })
            .collect()
    }

    /// The keys that have a row in this word.
    pub(crate) fn key_mask(&self) -> u64 {
        self.rows.iter().fold(0, |mask, (key, _)| mask | key)
    }

    /// The keys that have a row in this word or another.
    pub(crate) fn all_keys(&self) -> u64 {
        self.keys
    }

    /// The bits of some values in the row at a place.
    fn at(&self, place: u32, values: u64) -> u64 {
        (values >> (self.values.trailing_zeros() % u64::BITS)) << place
    }

    fn row(&self, word: u64, place: u32) -> u64 {
        (word >> place) << (self.values.trailing_zeros() % u64::BITS) & self.values
    }

    /// The keys of this word and the values of each, given its rows.
    pub(crate) fn rows(&self, word: u64) -> impl Iterator<Item = (u64, u64)> + '_ {
        (self.rows.iter()).map(move |&(key, place)| (key, self.row(word, place)))
    }

    /// The keys of this word, and the values that each may have.
    pub(crate) fn all_rows(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.rows.iter().map(|&(key, _)| (key, self.values))
    }

    /// The bits of the row of each key.
    pub(crate) fn masks(&self) -> impl Iterator<Item = u64> + '_ {
        (self.rows.iter()).map(|&(_, place)| self.at(place, self.values))
    }

    /// The bit of each pair, the values of the first key before those of the
    /// next.
    pub(crate) fn pairs<'a>(&'a self, values: &'a [u64]) -> impl Iterator<Item = u64> + 'a {
        (self.rows.iter())
            .flat_map(move |&(_, place)| values.iter().map(move |value| self.at(place, *value)))
    }

    /// The values of some keys.
    pub(crate) fn image(&self, word: u64, keys: u64) -> u64 {
        (self.rows.iter())
            .filter(|(key, _)| keys & key != 0)
            .fold(0, |values, &(_, place)| values | self.row(word, place))
    }

    /// The keys that have one of some values.
    pub(crate) fn preimage(&self, word: u64, values: u64) -> u64 {
        self.rows(word)
            .filter(|(_, row)| row & values != 0)
            .fold(0, |keys, (key, _)| keys | key)
    }

    /// The word without the rows of some keys.
    pub(crate) fn without(&self, word: u64, keys: u64) -> u64 {
        (self.rows.iter())
            .filter(|(key, _)| keys & key != 0)
            .fold(word, |word, &(_, place)| {
                word & !self.at(place, self.values)
            })
    }

    /// The word of each pair of a key and a value, or none if one of them has
    /// no bit in this word or another.
    pub(crate) fn product(&self, keys: u64, values: u64) -> Option<u64> {
        if keys == 0 || values == 0 {
            return Some(0);
        }
        let covered = keys & !self.keys == 0 && values & !self.values == 0;
        covered.then(|| {
            (self.rows.iter())
                .filter(|(key, _)| keys & key != 0)
                .fold(0, |word, &(_, place)| word | self.at(place, values))
        })
    }

    /// The word of the rows of a graph, or none if a pair of it has no bit.
    pub(crate) fn pack(&self, graph: &Graph) -> Option<u64> {
        (graph.rows()).try_fold(0, |word, (key, values)| {
            Some(word | self.product(key, values)?)
        })
    }
}
