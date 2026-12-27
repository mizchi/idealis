//! Relations of sets with bits of their own, where the pairs of all relations
//! outnumber the bits of a word (#457). What an assignment stores in them is
//! computed row by row, as an `Edges`.
use super::*;
use crate::set_rows;

impl Compiler<'_> {
    /// The words of a relation of sets with bits of its own (#457), and none
    /// of another.
    pub(super) fn set_words(
        &self,
        shape: &Shape,
    ) -> Result<Option<Vec<Arc<set_rows::Layout>>>, Unsupported> {
        let Shape::Binary { from, to, mult } = shape else {
            return Ok(None);
        };
        if !self.spread || self.sparse.is_none() || !matches!(mult, Mult::Set | Mult::Some) {
            return Ok(None);
        }
        self.require_atoms(shape)?;
        // Relations between the same sorts have the same words.
        let same = self.set_rows.iter().find(|(name, _)| {
            (self.model.relation(name)).is_some_and(|relation| {
                matches!(&relation.shape, Shape::Binary { from: keys, to: values, .. }
                    if keys == from && values == to)
            })
        });
        if let Some((_, words)) = same {
            return Ok(Some(words.clone()));
        }
        let words = set_rows::Layout::words(self.sort(from)?, self.sort(to)?);
        Ok(Some(words.into_iter().map(Arc::new).collect()))
    }

    /// What each word of such a relation may hold.
    pub(super) fn set_domains(
        &self,
        shape: &Shape,
        words: &[Arc<set_rows::Layout>],
    ) -> Result<Vec<bits::Domain>, Unsupported> {
        let Shape::Binary { from, to, mult } = shape else {
            return Err(indexed_expression());
        };
        let values = self.sort(to)?;
        let pairs = self.sort(from)?.len() * values.len();
        let range = self.model.range(to).is_some();
        let domain = |word: &Arc<_>| bits::Domain::sets(word, *mult, values, pairs, range);
        Ok(words.iter().map(domain).collect())
    }

    /// What an assignment stores in each word of a relation of sets.
    pub(super) fn stored_sets(
        &self,
        relation: &idealis_syntax::Relation,
        value: &Expr,
        bound: &Bindings,
    ) -> Result<Vec<Term>, Unsupported> {
        let Shape::Binary { from, to, .. } = &relation.shape else {
            return Err(indexed_expression());
        };
        let word = |layout: &Arc<set_rows::Layout>| {
            let (edges, _) = self.edges(value, bound, false, Some((from, to)))?;
            Ok(match edges.within(layout.key_mask(), layout.all_keys()) {
                Edges::Rows(rows) if rows.is_empty() => Term::Const(0),
                Edges::Sets(mut words) if words.len() == 1 && Arc::ptr_eq(&words[0].0, layout) => {
                    words.remove(0).1
                }
                edges => Term::PackSets(Arc::clone(layout), Box::new(edges)),
            })
        };
        self.set_rows[relation.name.as_str()]
            .iter()
            .map(word)
            .collect()
    }

    /// The number of pairs that have a bit.
    pub(super) fn taken_pairs(&self) -> usize {
        self.sparse.as_ref().map_or(0, |pairs| pairs.borrow().len())
    }

    /// The refusal of a relation. Where the bits for its pairs run out, it
    /// tells how many pairs the relation has, and how many bits those before
    /// it have `taken`.
    pub(super) fn refused(
        &self,
        relation: &idealis_syntax::Relation,
        taken: usize,
        error: Unsupported,
    ) -> Unsupported {
        let Shape::Binary { from, to, .. } = &relation.shape else {
            return error.of(&relation.name);
        };
        if error.reason != CROWDED_PAIRS {
            return error.of(&relation.name);
        }
        // Each integer of the scope has a column where the values are a range.
        let values = match self.model.range(to) {
            Some(_) => self.integer_atoms().map_or(0, |atoms| atoms.len()),
            None => self.sort(to).map_or(0, <[u64]>::len),
        };
        let own = self.sort(from).map_or(0, <[u64]>::len) * values;
        let counts = match own > u64::BITS as usize {
            true => format!("{own} in this relation"),
            false => format!("{own} in this relation and {taken} in those before it"),
        };
        Unsupported {
            reason: format!("{}: {CROWDED_PAIRS}: {counts}", relation.name),
            ..error
        }
    }
}
