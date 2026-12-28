//! Expressions that read whole relations where the pairs outnumber the bits
//! of a word (#458). They are computed row by row, as an `Edges`.
use super::*;
use crate::gathered::Write;
use crate::graph::{Edges, Graph, Operation};

impl Compiler<'_> {
    /// Whether an expression gives pairs, as far as its form shows: `none`
    /// may be an empty relation or an empty set.
    pub(super) fn is_relation(&self, expr: &Expr, bound: &Bindings) -> bool {
        match expr {
            Expr::Name(name) => {
                !bound.contains_key(name)
                    && (self.model.relation(name))
                        .is_some_and(|relation| matches!(relation.shape, Shape::Binary { .. }))
            }
            Expr::At(_, inner) | Expr::Field(inner, _) => self.is_relation(inner, bound),
            Expr::Map(..) | Expr::Closure(_) => true,
            Expr::If(_, left, right) => {
                self.is_relation(left, bound) || self.is_relation(right, bound)
            }
            Expr::Binary(op, left, right) => match op {
                SetOp::Product | SetOp::Override | SetOp::WithoutKeys => true,
                SetOp::Join => self.is_relation(left, bound) && self.is_relation(right, bound),
                _ => self.is_relation(left, bound) || self.is_relation(right, bound),
            },
            _ => false,
        }
    }

    /// Whether a relation may have more pairs than those that the bits of a
    /// word have been given to: it reads a table whose rows are numbers, or
    /// makes pairs of its own.
    fn is_wide(&self, expr: &Expr, bound: &Bindings) -> bool {
        match expr {
            Expr::Name(name) => {
                !bound.contains_key(name)
                    && (self.has_atom_rows(name) || self.set_rows.contains_key(name.as_str()))
            }
            Expr::Closure(_) => true,
            Expr::At(_, inner)
            | Expr::Field(inner, _)
            | Expr::Binary(SetOp::WithoutKeys, inner, _) => self.is_wide(inner, bound),
            Expr::Binary(SetOp::Product, ..) => false,
            Expr::Binary(SetOp::Join, left, right) => {
                self.is_relation(left, bound) && self.is_relation(right, bound)
            }
            Expr::If(_, left, right) | Expr::Binary(_, left, right) => {
                self.is_wide(left, bound) || self.is_wide(right, bound)
            }
            _ => false,
        }
    }

    /// Reads relations with a bit for each pair, and row by row where the
    /// bits run out.
    pub(super) fn or_by_rows<T>(
        &self,
        relations: bool,
        pairs: impl FnOnce() -> Result<T, Unsupported>,
        rows: impl FnOnce() -> Result<Option<T>, Unsupported>,
    ) -> Result<T, Unsupported> {
        let Some(layout) = self.sparse.as_ref().filter(|_| self.packed && relations) else {
            return pairs();
        };
        let saved = layout.borrow().clone();
        pairs().or_else(|error| {
            if !error.lacks_bits {
                return Err(error);
            }
            // The bits that it has taken are free again.
            layout.replace(saved);
            match rows() {
                Ok(read) => read.ok_or(error),
                Err(later) => Err(error.or_other_way(later)),
            }
        })
    }

    /// The refusal of an expression that reads a whole relation `r.s`, where
    /// the values of `s` have no atoms: how to read it instead.
    pub(super) fn explained(
        &self,
        relation: &Expr,
        bound: &Bindings,
        error: Unsupported,
    ) -> Unsupported {
        fn through<'m>(compiler: &Compiler<'m>, expr: &Expr) -> Option<&'m str> {
            match expr {
                Expr::Binary(SetOp::Join, _, rows) => {
                    let coded =
                        |own: &&idealis_syntax::Relation| !compiler.has_atom_rows(&own.name);
                    (compiler.indexed_relation(rows).filter(coded))
                        .map(|own| own.name.as_str())
                        .or_else(|| through(compiler, rows))
                }
                Expr::At(_, inner) | Expr::Binary(SetOp::WithoutKeys, inner, _) => {
                    through(compiler, inner)
                }
                Expr::Binary(SetOp::Product, ..) => None,
                Expr::If(_, left, right) | Expr::Binary(_, left, right) => {
                    through(compiler, left).or_else(|| through(compiler, right))
                }
                _ => None,
            }
        }
        match through(self, relation).filter(|_| self.is_relation(relation, bound)) {
            Some(name) if !error.lacks_bits => Unsupported::new(format!(
                "the values of {name} are numbered, so a relation joined with {name} is read \
                 only from some keys: x.r.{name} instead of r.{name}"
            )),
            _ => error,
        }
    }

    /// Whether a formula tests a relation as a whole.
    pub(super) fn tests_relation(&self, formula: &Formula, bound: &Bindings) -> bool {
        match formula {
            Formula::Compare(_, left, right) => {
                self.is_relation(left, bound) || self.is_relation(right, bound)
            }
            Formula::Mult(_, term) | Formula::Empty(term) => self.is_relation(term, bound),
            _ => false,
        }
    }

    /// The test of a relation row by row.
    pub(super) fn wide_test(
        &self,
        formula: &Formula,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<Predicate>, Unsupported> {
        let (mult, term) = match formula {
            Formula::Compare(op, left, right) => {
                return self.compare_edges(*op, left, right, bound, after, true);
            }
            Formula::Mult(mult, term) => (Some(*mult), term),
            Formula::Empty(term) => (None, term),
            _ => return Ok(None),
        };
        let edges = self.wide_edges(term, bound, after, true)?;
        Ok(edges.map(|(edges, _)| Predicate::EdgeCount(mult, edges)))
    }

    /// A relation as rows, or none where its pairs have bits and it is not
    /// `forced`.
    pub(super) fn wide_edges(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        forced: bool,
    ) -> Result<Option<(Box<Edges>, Graph)>, Unsupported> {
        let wide = || forced || self.is_wide(expr, bound);
        if !self.packed || !self.is_relation(expr, bound) || !wide() {
            return Ok(None);
        }
        let (edges, support) = self.edges(expr, bound, after, None)?;
        Ok(Some((Box::new(edges), support)))
    }

    /// The rows of a relation, and those that it may have. `write` has the
    /// sorts of the keys and the values where an assignment stores the rows: a
    /// computed key or value may have no atom, and what the rows may have is
    /// not told.
    pub(super) fn edges(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        write: Option<(&str, &str)>,
    ) -> Result<(Edges, Graph), Unsupported> {
        let read = self.atom_edges(expr, bound, after, write);
        let Some(sorts) = write else {
            return read;
        };
        read.or_else(
            |error| match self.gathered_write(expr, bound, after, sorts, self.integers) {
                Ok(rows) => Ok((Edges::Gathered(rows), Graph::empty())),
                Err(later) => Err(error.or_other_way(later)),
            },
        )
    }

    /// Rows that are gathered one by one and stored (#498), whose integers are
    /// values of the coding `own`.
    pub(super) fn gathered_write(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        (from, to): (&str, &str),
        own: Option<Integers>,
    ) -> Result<Box<Write>, Unsupported> {
        let coding = |sort: &str, own| {
            let coding = self.common_coding(sort, own);
            coding.map(|(own, common)| (common, own))
        };
        Ok(Box::new(Write {
            rows: self.gathered_rows(expr, bound, after)?,
            keys: coding(from, self.integers),
            values: coding(to, own),
            // A negative integer of the scope has an atom, but not as a Nat.
            among: match to {
                idealis_syntax::NAT if self.numbers(to).is_none() => {
                    self.sort(to)?.iter().fold(0, |mask, atom| mask | atom)
                }
                _ => u64::MAX,
            },
            escape: match self.model.range(to) {
                Some(_) => Escape::Declaration,
                None => Escape::Scope,
            },
        }))
    }

    /// `edges` where each key and each value that is read has an atom.
    fn atom_edges(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        write: Option<(&str, &str)>,
    ) -> Result<(Edges, Graph), Unsupported> {
        self.spend()?;
        let boxed = |expr, after, write| {
            let (edges, support) = self.edges(expr, bound, after, write)?;
            Ok::<_, Unsupported>((Box::new(edges), support))
        };
        let values = |values: &Expr, bound: &Bindings| match write {
            // Only a relation that is read needs to know what it may have.
            Some((_, sort)) => Ok((self.stored_values(sort, values, bound, after)?, 0)),
            None => {
                let (_, term, may) = self.lower_term(values, bound, after)?;
                Ok::<_, Unsupported>((term, may))
            }
        };
        Ok(match expr {
            Expr::None => (Edges::Rows(Vec::new()), Graph::empty()),
            Expr::At(phase, inner) => {
                return self.edges(inner, bound, *phase == Phase::After, write);
            }
            Expr::Name(name) if self.has_atom_rows(name) => {
                let mut support = Graph::empty();
                let words = self.indexed_rows[name.as_str()].iter().enumerate();
                let words = words.map(|(word, layout)| {
                    for (key, atom) in layout.all_pairs() {
                        support.insert(key, atom);
                    }
                    (Arc::clone(layout), self.stored_word(name, word, after))
                });
                (Edges::Words(words.collect()), support)
            }
            Expr::Name(name) if let Some(words) = self.set_rows.get(name.as_str()) => {
                let mut support = Graph::empty();
                let words = words.iter().enumerate().map(|(word, layout)| {
                    for (key, values) in layout.all_rows() {
                        support.insert(key, values);
                    }
                    (Arc::clone(layout), self.stored_word(name, word, after))
                });
                (Edges::Sets(words.collect()), support)
            }
            Expr::If(condition, yes, no) => {
                let condition = self.predicate(condition, bound, after)?;
                let (yes, left) = boxed(yes, after, write)?;
                let (no, right) = boxed(no, after, write)?;
                let support = Operation::Union.evaluate(left, &right);
                (Edges::If(Box::new(condition), yes, no), support)
            }
            Expr::Map(name, sort, domain, body) => {
                self.enumerable_domain(name, sort, Some(domain))?;
                let every = matches!(domain.as_ref(), Expr::Name(whole) if whole == sort);
                let mut nested = bound.clone();
                let (mut rows, mut support) = (Vec::new(), Graph::empty());
                for atom in self.atoms(sort, Some(domain), bound)? {
                    nested.insert(name.clone(), Binding::atom(atom, sort));
                    let (mut values, may) = values(body, &nested)?;
                    if !every
                        && let Some(member) = self.member(name, Some(domain), &nested, after)?
                    {
                        let none = Box::new(Term::Const(0));
                        values = Term::If(Box::new(member), Box::new(values), none);
                    }
                    support.insert(atom, may);
                    rows.push((atom, values));
                }
                (Edges::Rows(rows), support)
            }
            Expr::Closure(inner) => {
                let (edges, may) = boxed(inner, after, None)?;
                let support = may.map(|_, values| may.reach(values));
                (Edges::Closure(edges), support)
            }
            Expr::Field(inner, field) if self.is_relation(inner, bound) => {
                let (edges, may) = boxed(inner, after, None)?;
                let fields = self.field_atoms(field);
                self.spend_nodes(fields.len())?;
                let support = may.map(|_, values| values::project(values, &fields));
                (Edges::Field(edges, fields), support)
            }
            Expr::Binary(SetOp::Product, keys, own) => {
                let (_, keys, may_keys) = match write {
                    Some(_) => self.lower_keys(keys, bound, after, true)?,
                    None => self.lower_term(keys, bound, after)?,
                };
                let (values, may) = values(own, bound)?;
                let mut support = Graph::empty();
                for place in bits::indices(may_keys) {
                    support.insert(1 << place, may);
                }
                (Edges::Product(keys, values), support)
            }
            Expr::Binary(SetOp::WithoutKeys, rows, keys) => {
                let (edges, support) = boxed(rows, after, None)?;
                let (_, keys, _) = self.lower_keys(keys, bound, after, false)?;
                (Edges::WithoutKeys(edges, keys), support)
            }
            Expr::Binary(op, left, right) if self.is_relation(expr, bound) => {
                let operation = match op {
                    SetOp::Union | SetOp::SetUnion => Operation::Union,
                    SetOp::Difference | SetOp::SetDifference => Operation::Difference,
                    SetOp::Intersection => Operation::Intersection,
                    SetOp::Override => Operation::Override,
                    SetOp::Join => Operation::Compose,
                    _ => return Err(Unsupported::new("an arithmetic operation on relations")),
                };
                // What is taken away or replaced is not stored.
                let (a, b) = match operation {
                    Operation::Union => (write, write),
                    Operation::Override => (None, write),
                    _ => (None, None),
                };
                let ((left, may), (right, other)) =
                    (boxed(left, after, a)?, boxed(right, after, b)?);
                let support = match operation {
                    // What is taken from it, or replaces it, may be empty.
                    Operation::Difference => may,
                    Operation::Override => Operation::Union.evaluate(may, &other),
                    _ => operation.evaluate(may, &other),
                };
                (Edges::Both(operation, left, right), support)
            }
            // A relation of sets, whose pairs have bits.
            _ => {
                let (_, pairs, may) = self.lower_term(expr, bound, after)?;
                let entries = self.entries(may)?;
                let mut support = Graph::empty();
                for &(_, key, value) in &entries {
                    support.insert(key, value);
                }
                (Edges::Bits(pairs, entries), support)
            }
        })
    }

    /// `lower_term` of an expression that reads a wide relation: what it
    /// leads to, or the relation itself, whose pairs then need bits.
    pub(super) fn wide_term(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        forced: bool,
    ) -> Result<Option<(Width, Term, u64)>, Unsupported> {
        if !self.packed {
            return Ok(None);
        }
        let edges = |relation, forced| self.wide_edges(relation, bound, after, forced);
        let (term, support) = match expr {
            Expr::Keys(rows) => {
                let Some((edges, may)) = edges(rows, forced)? else {
                    return Ok(None);
                };
                (Term::EdgeKeys(edges), may.keys())
            }
            Expr::ReachableFrom(roots, relation) => {
                let Some((edges, may)) = edges(relation, forced)? else {
                    return Ok(None);
                };
                let (_, roots, support) = self.lower_term(roots, bound, after)?;
                (Term::Reach(edges, Box::new(roots)), may.reach(support))
            }
            Expr::Binary(SetOp::Join, left, right) if !self.is_relation(expr, bound) => {
                if let Some(joined) = self.join_rows(left, right, bound, after)? {
                    return Ok(Some(joined));
                }
                let forward = self.is_relation(right, bound);
                let (set, relation) = if forward {
                    (left, right)
                } else {
                    (right, left)
                };
                let Some((edges, may)) = edges(relation, forced)? else {
                    return Ok(None);
                };
                if forward {
                    let (_, set, support) = self.lower_keys(set, bound, after, false)?;
                    // The words of other keys are not read.
                    let edges = match set {
                        Term::Const(keys) => Box::new(edges.within(keys, u64::MAX)),
                        _ => edges,
                    };
                    (Term::Image(edges, Box::new(set), true), may.image(support))
                } else {
                    let (_, set, support) = self.lower_term(set, bound, after)?;
                    let keys = may.preimage(support);
                    (Term::Image(edges, Box::new(set), false), keys)
                }
            }
            _ => return self.wide_pairs(expr, bound, after),
        };
        Ok(Some((Width::Unary, term, support)))
    }

    /// A wide relation with a bit for each pair.
    fn wide_pairs(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<(Width, Term, u64)>, Unsupported> {
        let Some((edges, may)) = self.wide_edges(expr, bound, after, false)? else {
            return Ok(None);
        };
        let layout = self.sparse.as_ref().ok_or_else(indexed_expression)?;
        let mut support = 0;
        for (key, values) in may.rows() {
            for place in bits::indices(values) {
                support |= layout.borrow_mut().insert(key, 1 << place)?;
            }
        }
        let term = self.pairs(edges, support)?;
        Ok(Some((Width::Binary, term, support)))
    }

    /// A relation with the bits of the pairs in `support`.
    fn pairs(&self, edges: Box<Edges>, support: u64) -> Result<Term, Unsupported> {
        let entries = self.entries(support)?;
        Ok(Term::Pairs(edges, entries))
    }

    /// What some bits stand for: the bit, the key and the value of each.
    fn entries(&self, support: u64) -> Result<Vec<(u64, u64, u64)>, Unsupported> {
        let entries = bits::indices(support).map(|place| {
            let (key, value) = match &self.sparse {
                Some(layout) => layout.borrow().pair(place),
                None => (1 << (place / bits::ROW), 1 << (place % bits::ROW)),
            };
            (1 << place, key, value)
        });
        let entries: Vec<_> = entries.collect();
        self.spend_nodes(entries.len())?;
        Ok(entries)
    }

    /// What an assignment stores in a relation with a bit for each pair. One
    /// without a bit lies outside its declaration.
    pub(super) fn wide_assignment(
        &self,
        name: &str,
        value: &Expr,
        bound: &Bindings,
    ) -> Result<Option<Term>, Unsupported> {
        let Some(Shape::Binary { from, to, .. }) = self.model.relation(name).map(|own| &own.shape)
        else {
            return Ok(None);
        };
        let (edges, _) = self.edges(value, bound, false, Some((from, to)))?;
        self.pairs(Box::new(edges), self.slots[name].2).map(Some)
    }

    /// The values of a row that an assignment stores.
    pub(super) fn stored_values(
        &self,
        sort: &str,
        values: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Term, Unsupported> {
        let term = match self.integers {
            Some(integers)
                if self.model.is_integer_sort(sort) && self.lacks_atom(values, bound) =>
            {
                Term::EncodeInteger(self.integer_operand(values, bound, after)?, integers)
            }
            _ => self.value_write(values, false, bound, after)?,
        };
        let escape = if self.model.range(sort).is_some() {
            Escape::Declaration
        } else if sort == idealis_syntax::NAT {
            // A negative integer of the scope has an atom, but not as a Nat.
            Escape::Scope
        } else {
            return Ok(term);
        };
        let mask = self.sort(sort)?.iter().fold(0, |mask, atom| mask | atom);
        Ok(Term::Within(Box::new(term), mask, escape))
    }

    /// A comparison of two relations of which one is wide.
    pub(super) fn compare_edges(
        &self,
        op: Compare,
        left: &Expr,
        right: &Expr,
        bound: &Bindings,
        after: bool,
        forced: bool,
    ) -> Result<Option<Predicate>, Unsupported> {
        let wide = |side| self.is_relation(side, bound) && (forced || self.is_wide(side, bound));
        if !self.packed || !(wide(left) || wide(right)) {
            return Ok(None);
        }
        let (left, _) = self.edges(left, bound, after, None)?;
        let (right, _) = self.edges(right, bound, after, None)?;
        Ok(Some(Predicate::Edges(op, Box::new(left), Box::new(right))))
    }
}
