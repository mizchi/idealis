//! Expressions that read rows from a `map`, or from `key -> value`, whose keys
//! or values have no atom each (#467), or a field of each value in rows (#469),
//! as `gathered::Rows`. An assignment stores such rows as well (#498).
use super::*;
use crate::gathered::{Rows, Stored};

const MAY_LEAVE: &str = "the values that a map gathers may leave the scope, which is supported only where they are stored, compared, counted or visited";

/// How an expression reads rows as a set.
enum Read<'e> {
    /// `keys.rows`
    Values(&'e Expr, &'e Expr),
    /// `keys(rows)`, or `rows.values`
    Keys(&'e Expr, Option<&'e Expr>),
    /// `reachableFrom(roots, rows)`
    Reached(&'e Expr, &'e Expr),
}

/// A question about the keys or the values of rows.
type Ask<'a, T> = &'a dyn Fn(&Expr, &Bindings) -> Option<T>;

impl<'m> Compiler<'m> {
    /// Whether an expression gives rows that are gathered one by one. A stored
    /// relation of numbered values is read, and compared, by its own words
    /// where they hold the rows.
    pub(super) fn gathers(&self, rows: &Expr, bound: &Bindings) -> bool {
        self.gathers_any(&[rows], bound)
    }

    /// Whether any of these rows, which are read together, are gathered.
    fn gathers_any(&self, sides: &[&Expr], bound: &Bindings) -> bool {
        let stored = sides.iter().find_map(|side| self.indexed_relation(side));
        let stored = stored.filter(|own| !self.has_atom_rows(&own.name));
        sides.iter().any(|side| {
            self.lacks_keys(side, bound)
                || match stored {
                    Some(relation) => self.scatters(relation, side, bound),
                    None => self.lacks_values(side, bound),
                }
        })
    }

    /// Whether rows are gathered whatever they are read with: a key may have no
    /// atom, which one of a stored relation has, or a field is taken from
    /// values that have no atoms.
    fn lacks_keys(&self, rows: &Expr, bound: &Bindings) -> bool {
        match rows {
            Expr::Map(name, sort, domain, _) => {
                self.is_visited(name, sort, Some(domain))
                    || self.numbers(sort).is_some() && !self.sorts.contains_key(sort.as_str())
            }
            Expr::Binary(SetOp::Product, keys, _) => self.may_lack_atoms(keys, bound),
            Expr::Binary(SetOp::WithoutKeys, inner, keys) => {
                self.gathers_for(inner, keys, bound) || self.lacks_keys(inner, bound)
            }
            Expr::Field(inner, _) => {
                self.leads_to_codes(inner, bound) || self.gathers(inner, bound)
            }
            _ => self.any_rows(rows, bound, &|rows| self.lacks_keys(rows, bound)),
        }
    }

    fn lacks_values(&self, rows: &Expr, bound: &Bindings) -> bool {
        match rows {
            Expr::Map(..) | Expr::Binary(SetOp::Product, ..) => {
                let lacks = |values: &Expr, bound: &Bindings| {
                    self.may_lack_atoms(values, bound).then_some(())
                };
                self.of_values(rows, bound, &lacks).is_some()
            }
            _ => self.any_rows(rows, bound, &|rows| self.lacks_values(rows, bound)),
        }
    }

    /// Whether rows are gathered since they are read with a set of keys or of
    /// values that may have no atom each. A stored relation is not.
    fn gathers_for(&self, rows: &Expr, set: &Expr, bound: &Bindings) -> bool {
        self.has_map(rows, bound) && self.may_lack_atoms(set, bound)
    }

    fn has_map(&self, rows: &Expr, bound: &Bindings) -> bool {
        matches!(rows, Expr::Map(..))
            || self.any_rows(rows, bound, &|rows| self.has_map(rows, bound))
    }

    /// Whether any of the rows that others are made of are so.
    fn any_rows(&self, rows: &Expr, bound: &Bindings, ask: &dyn Fn(&Expr) -> bool) -> bool {
        match rows {
            Expr::At(_, inner)
            | Expr::Closure(inner)
            | Expr::Field(inner, _)
            | Expr::Binary(SetOp::WithoutKeys, inner, _) => ask(inner),
            Expr::Binary(SetOp::Join, left, right) => {
                self.is_relation(left, bound)
                    && self.is_relation(right, bound)
                    && (ask(left) || ask(right))
            }
            Expr::If(_, left, right) | Expr::Binary(_, left, right) => ask(left) || ask(right),
            _ => false,
        }
    }

    fn may_lack_atoms(&self, set: &Expr, bound: &Bindings) -> bool {
        let is_value = |sort| self.model.is_value(sort) && !self.model.is_integer_sort(sort);
        let sort = self.sort_of(set, bound);
        self.lacks_atom(set, bound)
            || self.computed_value(set)
            || sort.is_some_and(|sort| {
                self.has_no_atoms(sort) || is_value(sort) && self.lengthens(set)
            })
    }

    /// Whether the values of a stored relation have codes and no atoms. Its
    /// words give the row of a key, but not the keys of a value (#468).
    fn holds_codes(&self, rows: &Expr) -> bool {
        self.indexed_relation(rows).is_some_and(|relation| {
            let Shape::Binary { to, .. } = &relation.shape else {
                return false;
            };
            !self.has_atom_rows(&relation.name) && !self.model.is_integer_sort(to)
        })
    }

    /// Whether any of the rows that others are made of have such values.
    fn leads_to_codes(&self, rows: &Expr, bound: &Bindings) -> bool {
        self.holds_codes(rows)
            || self.any_rows(rows, bound, &|rows| self.leads_to_codes(rows, bound))
    }

    fn reading<'e>(&self, expr: &'e Expr, bound: &Bindings) -> Option<Read<'e>> {
        let gathers = |rows, set| self.gathers(rows, bound) || self.gathers_for(rows, set, bound);
        match expr {
            Expr::Keys(rows) => (self.gathers(rows, bound)).then_some(Read::Keys(rows, None)),
            Expr::Binary(SetOp::Join, left, right) => {
                match (
                    self.is_relation(left, bound),
                    self.is_relation(right, bound),
                ) {
                    (false, _) => gathers(right, left).then_some(Read::Values(left, right)),
                    (true, false) => (gathers(left, right) || self.holds_codes(left))
                        .then_some(Read::Keys(left, Some(right))),
                    (true, true) => None,
                }
            }
            Expr::ReachableFrom(roots, rows) => {
                gathers(rows, roots).then_some(Read::Reached(roots, rows))
            }
            _ => None,
        }
    }

    /// Whether an expression reads gathered rows as a set.
    pub(super) fn reads_gathered(&self, expr: &Expr, bound: &Bindings) -> bool {
        self.reading(expr, bound).is_some()
    }

    /// The first answer about the values in the rows, asked where what they
    /// read is bound.
    fn of_values<T>(&self, rows: &Expr, bound: &Bindings, ask: Ask<'_, T>) -> Option<T> {
        match rows {
            Expr::Map(name, sort, domain, values) => {
                let inside = |bound: &Bindings| Ok(ask(values, bound));
                (self.visiting((name, sort), Some(domain), bound, inside)).ok()?
            }
            Expr::Name(name) => match &self.model.relation(name)?.shape {
                Shape::Binary { to, .. } => ask(&Expr::Name(to.clone()), bound),
                Shape::Unary { .. } => None,
            },
            Expr::Binary(SetOp::Product | SetOp::Join, _, values) => match rows {
                Expr::Binary(SetOp::Product, ..) => ask(values, bound),
                _ => self.of_values(values, bound, ask),
            },
            Expr::At(_, inner)
            | Expr::Closure(inner)
            | Expr::Binary(SetOp::WithoutKeys, inner, _) => self.of_values(inner, bound, ask),
            Expr::Field(inner, field) => self.of_values(inner, bound, &|values, bound| {
                ask(&Expr::Field(Box::new(values.clone()), field.clone()), bound)
            }),
            Expr::If(_, left, right) | Expr::Binary(_, left, right) => {
                (self.of_values(left, bound, ask)).or_else(|| self.of_values(right, bound, ask))
            }
            _ => None,
        }
    }

    /// The first answer about the keys of the rows.
    fn of_keys<T>(&self, rows: &Expr, bound: &Bindings, ask: Ask<'_, T>) -> Option<T> {
        match rows {
            Expr::Map(_, _, keys, _) | Expr::Binary(SetOp::Product, keys, _) => ask(keys, bound),
            Expr::Name(name) => match &self.model.relation(name)?.shape {
                Shape::Binary { from, .. } => ask(&Expr::Name(from.clone()), bound),
                Shape::Unary { .. } => None,
            },
            Expr::At(_, inner)
            | Expr::Closure(inner)
            | Expr::Field(inner, _)
            | Expr::Binary(SetOp::WithoutKeys | SetOp::Join, inner, _) => {
                self.of_keys(inner, bound, ask)
            }
            Expr::If(_, left, right) | Expr::Binary(_, left, right) => {
                (self.of_keys(left, bound, ask)).or_else(|| self.of_keys(right, bound, ask))
            }
            _ => None,
        }
    }

    /// The first answer about what a set that is read from gathered rows holds,
    /// or none where the expression reads no such rows.
    fn of_gathered<T>(&self, expr: &Expr, bound: &Bindings, ask: Ask<'_, T>) -> Option<Option<T>> {
        Some(match self.reading(expr, bound)? {
            Read::Values(_, rows) => self.of_values(rows, bound, ask),
            Read::Keys(rows, _) => self.of_keys(rows, bound, ask),
            Read::Reached(roots, rows) => {
                ask(roots, bound).or_else(|| self.of_values(rows, bound, ask))
            }
        })
    }

    /// Whether such a set may hold integers that a step computes.
    pub(super) fn gathers_integers(&self, expr: &Expr) -> bool {
        let computed = |set: &Expr, _: &Bindings| self.computed_integers(set).then_some(());
        (self.of_gathered(expr, &Bindings::new(), &computed)).is_some_and(|found| found.is_some())
    }

    /// Whether such a set holds records, variants or sequences, which may have
    /// no code.
    pub(super) fn gathers_values(&self, expr: &Expr) -> bool {
        (self.gathered_sort(expr, &Bindings::new()))
            .is_some_and(|sort| self.model.is_value(sort) && !self.model.is_integer_sort(sort))
    }

    /// Whether such a set holds integers that are numbers.
    pub(super) fn gathers_numbers(&self, expr: &Expr, bound: &Bindings) -> Option<bool> {
        let number = |set: &Expr, bound: &Bindings| {
            (self.is_number(set, bound) || self.is_integers(set, bound) == Some(true)).then_some(())
        };
        let found = self.of_gathered(expr, bound, &number)?;
        Some(self.numbered && found.is_some())
    }

    /// The sort of the values in such a set, where they are numbered.
    pub(super) fn gathered_index(&self, expr: &Expr, bound: &Bindings) -> Option<&'m str> {
        let index = |set: &Expr, bound: &Bindings| {
            (self.indexed_set_sort(set, bound)).or_else(|| self.indexed_sort(set, bound))
        };
        self.of_gathered(expr, bound, &index)?
    }

    /// The sort of the values in such a set.
    pub(super) fn gathered_sort(&self, expr: &Expr, bound: &Bindings) -> Option<&'m str> {
        self.of_gathered(expr, bound, &|set, bound| self.sort_in(set, bound))?
    }

    fn sort_in(&self, set: &Expr, bound: &Bindings) -> Option<&'m str> {
        self.declared_sort(self.sort_of(set, bound)?)
    }

    /// A set that is read from gathered rows.
    pub(super) fn gathered_set(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<value_sets::Expression>, Unsupported> {
        use value_sets::Expression as Set;
        let Some(read) = self.reading(expr, bound) else {
            return Ok(None);
        };
        Ok(Some(match read {
            Read::Values(keys, rows) => {
                let rows = self.gathered_rows(rows, bound, after)?;
                Set::Gathered(Box::new((rows, self.items(keys, bound, after)?)))
            }
            Read::Keys(rows, values) => {
                let values = (values.map(|values| self.items(values, bound, after)))
                    .transpose()?
                    .map(Box::new);
                Set::Keys(Box::new(self.gathered_rows(rows, bound, after)?), values)
            }
            Read::Reached(roots, rows) => {
                let rows = self.gathered_rows(rows, bound, after)?;
                Set::Reached(Box::new((rows, self.items(roots, bound, after)?)))
            }
        }))
    }

    /// Integers that are read from gathered rows.
    pub(super) fn gathered_integers(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<IntegerOperand>, Unsupported> {
        let Some(set) = self.gathered_set(expr, bound, after)? else {
            return Ok(None);
        };
        let own = (self.coding(idealis_syntax::INT)).ok_or_else(indexed_expression)?;
        Ok(Some(IntegerOperand::Values(Box::new(set), own)))
    }

    /// Whether a set holds integers, where its form tells.
    fn is_integers(&self, set: &Expr, bound: &Bindings) -> Option<bool> {
        match set {
            Expr::At(_, inner) => self.is_integers(inner, bound),
            Expr::If(_, left, right) => {
                (self.is_integers(left, bound)).or_else(|| self.is_integers(right, bound))
            }
            Expr::Binary(op, left, right) if IntegerSetOp::from_set_op(*op).is_some() => {
                (self.is_integers(left, bound)).or_else(|| self.is_integers(right, bound))
            }
            _ if self.lacks_atom(set, bound) => Some(true),
            _ => (self.sort_of(set, bound)).map(|sort| self.model.is_integer_sort(sort)),
        }
    }

    /// The values of a set as the keys and the values of rows are held.
    /// Integers have the coding of every integer.
    fn items(
        &self,
        set: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<value_sets::Expression, Unsupported> {
        let sort = match self.is_integers(set, bound) {
            Some(true) => idealis_syntax::INT,
            Some(false) => "",
            // Integers with another code would not be found.
            None if self.numbered && !matches!(set, Expr::None) => {
                return Err(Unsupported::new(
                    "the form of a key or a value does not tell whether it is an integer",
                ));
            }
            None => "",
        };
        self.visited(sort, Some(set), bound, after)
    }

    /// How integers of a sort get the coding of every integer, where it is
    /// another one.
    fn recoding(&self, sort: &str) -> Option<(Integers, Integers)> {
        self.common_coding(sort, self.coding(sort))
    }

    /// `recoding` of the integers that a relation holds in the coding `own`.
    pub(super) fn common_coding(
        &self,
        sort: &str,
        own: Option<Integers>,
    ) -> Option<(Integers, Integers)> {
        if !self.model.is_integer_sort(sort) {
            return None;
        }
        let codings = own.zip(self.coding(idealis_syntax::INT));
        codings.filter(|(own, common)| own != common)
    }

    /// The rows of an expression that `gathers`, or that is read with one.
    pub(super) fn gathered_rows(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Rows, Unsupported> {
        self.spend()?;
        let rows = |expr| self.gathered_rows(expr, bound, after);
        let items = |set| self.items(set, bound, after);
        Ok(match expr {
            Expr::None => Rows::Empty,
            Expr::At(phase, inner) => {
                return self.gathered_rows(inner, bound, *phase == Phase::After);
            }
            Expr::Name(name)
                if let Some(Shape::Binary { from, to, .. }) =
                    self.model.relation(name).map(|relation| &relation.shape) =>
            {
                let codes = (self.indexed_rows.get(name.as_str()))
                    .filter(|words| words[0].atoms().is_none());
                let stored = match codes {
                    Some(words) => {
                        let words = words.iter().enumerate();
                        let stored = |(word, layout)| {
                            (Arc::clone(layout), self.stored_word(name, word, after))
                        };
                        Stored::Codes(words.map(stored).collect())
                    }
                    None => Stored::Atoms(Box::new(self.edges(expr, bound, after, None)?.0)),
                };
                let atoms = |sort: &str| self.common_coding(sort, self.integers);
                let values = match codes {
                    Some(_) => self.common_coding(to, self.numbers(to)),
                    None => atoms(to),
                };
                Rows::Stored(stored, [atoms(from), values])
            }
            Expr::If(condition, yes, no) => {
                let condition = self.predicate(condition, bound, after)?;
                Rows::If(Box::new((condition, rows(yes)?, rows(no)?)))
            }
            Expr::Map(_, _, domain, _) if self.is_empty(domain) => Rows::Empty,
            Expr::Map(name, sort, domain, values) => {
                let coding = self.recoding(sort);
                let keys = self.visited(sort, Some(domain), bound, after)?;
                let values = self.visiting((name, sort), Some(domain), bound, |bound| {
                    self.items(values, bound, after)
                })?;
                Rows::Map(Box::new((keys, values)), coding)
            }
            Expr::Binary(SetOp::Product, keys, values) => {
                Rows::Product(Box::new((items(keys)?, items(values)?)))
            }
            Expr::Binary(SetOp::WithoutKeys, inner, keys) => {
                Rows::WithoutKeys(Box::new((rows(inner)?, items(keys)?)))
            }
            Expr::Binary(SetOp::Override, left, right) => {
                Rows::Override(Box::new((rows(left)?, rows(right)?)))
            }
            Expr::Binary(SetOp::Join, left, right)
                if self.is_relation(left, bound) && self.is_relation(right, bound) =>
            {
                Rows::Join(Box::new((rows(left)?, rows(right)?)))
            }
            Expr::Binary(op, left, right)
                if let Some(op) = indexed_sets::Operation::from_op(*op) =>
            {
                Rows::Set(op, Box::new((rows(left)?, rows(right)?)))
            }
            Expr::Closure(inner) => Rows::Closure(Box::new(rows(inner)?)),
            Expr::Field(inner, field) => {
                let own = |values: &Expr, bound: &Bindings| self.sort_in(values, bound);
                let sort = (self.of_values(inner, bound, &own)).ok_or_else(indexed_expression)?;
                let part = self.field_part(sort, field)?;
                let coding = (self.field_sort(sort, field)).and_then(|sort| self.recoding(sort));
                Rows::Part(Box::new(rows(inner)?), part, coding)
            }
            _ => return Err(indexed_expression()),
        })
    }

    /// A test of rows as a whole. `forced` reads those that a stored relation
    /// of numbered values is compared with, too.
    pub(super) fn gathered_test(
        &self,
        formula: &Formula,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<Predicate>, Unsupported> {
        let rows = |expr| self.gathered_rows(expr, bound, after).map(Box::new);
        let gathers = |sides: &[&Expr]| self.gathers_any(sides, bound);
        Ok(Some(match formula {
            Formula::Compare(op, left, right) if gathers(&[left, right]) => {
                Predicate::Gathered(*op, rows(left)?, rows(right)?)
            }
            Formula::Mult(mult, term) if gathers(&[term]) => {
                Predicate::GatheredCount(Some(*mult), rows(term)?)
            }
            Formula::Empty(term) if gathers(&[term]) => Predicate::GatheredCount(None, rows(term)?),
            _ => return Ok(None),
        }))
    }

    /// How many pairs there are in rows that an expression gathers.
    pub(super) fn gathered_count(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<Number>, Unsupported> {
        if !self.gathers(expr, bound) {
            return Ok(None);
        }
        let rows = self.gathered_rows(expr, bound, after)?;
        Ok(Some(Number::CountGathered(Box::new(rows))))
    }

    /// A set of atoms that is read from gathered rows, and those that it may
    /// have.
    pub(super) fn gathered_atoms(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<(Width, Term, u64), Unsupported> {
        // Why the values have no atoms, where they are read without the rows.
        let lacks = |set: &Expr, bound: &Bindings| {
            let own = || self.lower_term(set, bound, after).err();
            (self.may_lack_atoms(set, bound))
                .then(|| own().unwrap_or_else(|| Unsupported::new(MAY_LEAVE)))
        };
        if let Some(refused) = self.of_gathered(expr, bound, &lacks).flatten() {
            return Err(refused);
        }
        // Every part of the set is asked, unless one of them is refused.
        let support = Cell::new(0);
        let atoms = |set: &Expr, bound: &Bindings| {
            let may = match self.atoms_of_parts(set, bound) {
                Some(may) => Ok(may),
                None => self.lower_term(set, bound, after).map(|(.., may)| may),
            };
            may.map(|may| support.set(support.get() | may)).err()
        };
        if let Some(refused) = self.of_gathered(expr, bound, &atoms).flatten() {
            return Err(refused);
        }
        let set = self.value_set(expr, bound, after)?;
        Ok((Width::Unary, Term::Values(set), support.get()))
    }
}
