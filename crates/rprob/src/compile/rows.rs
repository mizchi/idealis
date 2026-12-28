//! Relations with one value for each key, whose rows are numbers: a word
//! holds the digits of as many rows as fit. The values have no atoms, or they
//! have, and the pairs outnumber the bits of a word (#455).
//!
//! An operation on rows treats each key on its own, so each word of a
//! relation is computed from the words of the same keys.
use super::*;

/// How many answers about rows are kept.
const KNOWN: usize = 64;

/// Whether the digits of a relation may not hold some rows.
pub(super) struct Scattered {
    relation: String,
    rows: Expr,
    bound: Bindings,
    answer: bool,
}

fn rows_expression(relation: &idealis_syntax::Relation) -> Unsupported {
    Unsupported::new(format!(
        "the values of {} are numbered, which supports rows built with \
         ->, +, ++, -, &, withoutKeys, map and if",
        relation.name
    ))
}

fn key_outside(relation: &idealis_syntax::Relation) -> Unsupported {
    Unsupported::new(format!(
        "a key of {} may lie outside its sort, which is not supported in this expression",
        relation.name
    ))
}

fn indexed_rows(
    layout: &Arc<indexed_rows::Layout>,
    op: indexed_rows::Operation,
    left: Term,
    right: Term,
) -> Term {
    use indexed_rows::Operation;
    if let (Term::Const(left), Term::Const(right)) = (&left, &right)
        && let Some(rows) = layout.store(op, *left, *right)
    {
        return Term::Const(rows);
    }
    // Another word has the rows of these keys.
    let elsewhere =
        |keys: u64| keys != 0 && keys & layout.key_mask() == 0 && keys & !layout.all_keys() == 0;
    match (op, left, right) {
        (Operation::Product, Term::Const(keys), _) if elsewhere(keys) => Term::Const(0),
        (Operation::WithoutKeys, rows, Term::Const(keys)) if elsewhere(keys) => rows,
        (Operation::Union, Term::Const(0), rows)
        | (Operation::Union | Operation::Override, rows, Term::Const(0)) => rows,
        (op, left, right) => {
            Term::IndexedRows(Arc::clone(layout), op, Box::new(left), Box::new(right))
        }
    }
}

/// The union of the sets that the words of a relation give.
pub(super) fn joined(terms: impl IntoIterator<Item = Term>) -> Term {
    (terms.into_iter())
        .reduce(|left, right| match (left, right) {
            (Term::Const(left), Term::Const(right)) => Term::Const(left | right),
            (Term::Const(0), term) | (term, Term::Const(0)) => term,
            (left, right) => Term::Binary(|a, b| a | b, Box::new(left), Box::new(right)),
        })
        .unwrap_or(Term::Const(0))
}

/// A word of a relation, and its layout.
type Word = (Arc<indexed_rows::Layout>, Term);

/// The keys of rows that an expression lists, or none if it has others.
fn added_keys(rows: &Expr) -> Option<Vec<&Expr>> {
    fn parts<'e>(keys: &'e Expr, found: &mut Vec<&'e Expr>) {
        match keys {
            Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                parts(left, found);
                parts(right, found);
            }
            key => found.push(key),
        }
    }
    match rows {
        Expr::None => Some(Vec::new()),
        Expr::Binary(SetOp::Product, keys, _) => {
            let mut found = Vec::new();
            parts(keys, &mut found);
            Some(found)
        }
        Expr::Binary(SetOp::Union, left, right) | Expr::If(_, left, right) => {
            let mut keys = added_keys(left)?;
            keys.extend(added_keys(right)?);
            Some(keys)
        }
        _ => None,
    }
}

/// `r` and `s` where rows are `r.s`: `keys.(r.s)` is `(keys.r).s`.
pub(super) fn composed(rows: &Expr) -> Option<(Expr, Expr)> {
    match rows {
        Expr::At(phase, inner) => {
            let (through, rows) = composed(inner)?;
            let at = |expr| Expr::At(*phase, Box::new(expr));
            Some((at(through), at(rows)))
        }
        Expr::Binary(SetOp::Join, through, rows) => {
            Some((through.as_ref().clone(), rows.as_ref().clone()))
        }
        _ => None,
    }
}

/// Whether the form of the values in a row shows that they may be several.
fn lists_values(values: &Expr) -> bool {
    match values {
        Expr::At(_, inner) | Expr::Field(inner, _) => lists_values(inner),
        Expr::If(_, left, right) => lists_values(left) || lists_values(right),
        Expr::Binary(SetOp::Join, ..) => false,
        Expr::Binary(..)
        | Expr::Elements(_)
        | Expr::Select(..)
        | Expr::Keys(_)
        | Expr::ReachableFrom(..) => true,
        _ => false,
    }
}

/// Whether a set of keys names `key` as one of its parts.
fn names(keys: &Expr, key: &Expr) -> bool {
    keys == key
        || matches!(keys, Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right)
            if names(left, key) || names(right, key))
}

impl<'m> Compiler<'m> {
    /// The words of a relation whose rows are numbers, and none of another.
    pub(super) fn row_words(
        &self,
        shape: &Shape,
    ) -> Result<Option<Vec<Arc<indexed_rows::Layout>>>, Unsupported> {
        let Shape::Binary { from, to, mult } = shape else {
            return Ok(None);
        };
        self.require_atoms(shape)?;
        let words = if let Some(layout) = self.indexed.get(to.as_str()) {
            let allowed = self.refined.get(to.as_str()).cloned();
            let count = self.counted(to, layout)?;
            indexed_rows::Layout::words(self.sort(from)?, count, *mult, allowed, None)
        } else if self.packed && self.sparse.is_some() && matches!(mult, Mult::One | Mult::Lone) {
            // A value that breaks its declaration has a digit as well.
            let atoms = self.raw_sort(to)?;
            let allowed = self.refined.get(to.as_str()).map(|allowed| {
                (1..=atoms.len() as u64)
                    .filter(|&digit| allowed.binary_search(&atoms[digit as usize - 1]).is_ok())
                    .collect()
            });
            let atoms = Some(Arc::from(atoms));
            let values = self.raw_sort(to)?.len();
            indexed_rows::Layout::words(self.sort(from)?, values, *mult, allowed, atoms)
        } else {
            return Ok(None);
        };
        let words = words.ok_or_else(|| {
            Unsupported::new(format!("a row of {from} -> {to} exceeds one state word"))
        })?;
        Ok(Some(words.into_iter().map(Arc::new).collect()))
    }

    /// The words of the rows that an expression gives for a relation.
    pub(super) fn words(
        &self,
        relation: &idealis_syntax::Relation,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<Vec<Word>, Unsupported> {
        let layouts = &self.indexed_rows[relation.name.as_str()];
        (layouts.iter().enumerate())
            .map(|(word, layout)| {
                let term = self.indexed_rows_term(relation, word, expr, bound, after, write)?;
                Ok((Arc::clone(layout), term))
            })
            .collect()
    }

    /// The words of the rows that a test reads. None where the expression is
    /// no such relation, or where its form needs a bit for each pair, which
    /// values with atoms have.
    pub(super) fn read_words(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<Vec<Word>>, Unsupported> {
        let Some(relation) = self.indexed_relation(expr) else {
            return Ok(None);
        };
        self.words_or_pairs(relation, self.words(relation, expr, bound, after, false))
    }

    fn words_or_pairs<T>(
        &self,
        relation: &idealis_syntax::Relation,
        words: Result<T, Unsupported>,
    ) -> Result<Option<T>, Unsupported> {
        match words {
            Err(_) if self.has_atom_rows(&relation.name) => Ok(None),
            words => words.map(Some),
        }
    }

    pub(super) fn has_atom_rows(&self, relation: &str) -> bool {
        (self.indexed_rows.get(relation)).is_some_and(|words| words[0].atoms().is_some())
    }

    /// A comparison of two relations by their rows, or none where the sides
    /// are no such relations.
    pub(super) fn compare_rows(
        &self,
        op: Compare,
        left: &Expr,
        right: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<Predicate>, Unsupported> {
        let relation = self.indexed_relation(left);
        let Some(relation) = relation.or_else(|| self.indexed_relation(right)) else {
            return Ok(None);
        };
        let read = |side| self.words(relation, side, bound, after, false);
        let sides = read(left).and_then(|left| Ok((left, read(right)?)));
        let Some((left, right)) = self.words_or_pairs(relation, sides)? else {
            return Ok(None);
        };
        let negated = matches!(op, Compare::NotEqual | Compare::NotIn);
        let tests = left
            .into_iter()
            .zip(right)
            .map(|((layout, left), (_, right))| match op {
                Compare::Equal | Compare::NotEqual => {
                    Predicate::compare(Compare::Equal, true, left, right)
                }
                Compare::In | Compare::NotIn => Predicate::IndexedRowsIn(layout, left, right),
            });
        let same = Predicate::all(tests.collect());
        Ok(Some(match negated {
            true => Predicate::Not(Box::new(same)),
            false => same,
        }))
    }

    /// The keys of the rows that an expression gives.
    pub(super) fn keys_of_rows(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<(Term, u64)>, Unsupported> {
        let words = self.read_words(expr, bound, after)?;
        Ok(words.map(|words| {
            let keys = words[0].0.all_keys();
            let terms = words
                .into_iter()
                .map(|(layout, rows)| Term::IndexedKeys(layout, Box::new(rows)));
            (joined(terms), keys)
        }))
    }

    /// The value in the row of a key. The values have codes.
    pub(super) fn coded_row(
        &self,
        keys: &Expr,
        rows: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Term, Unsupported> {
        let relation = self.indexed_relation(rows).ok_or_else(indexed_expression)?;
        let mut terms = Vec::new();
        for (layout, rows) in self.words(relation, rows, bound, after, false)? {
            let (_, key, _) = self.lower_keys(keys, bound, after, false)?;
            if !matches!(key, Term::Const(key) if key & layout.key_mask() == 0) {
                terms.push(Term::IndexedRow(layout, Box::new(rows), Box::new(key)));
            }
        }
        // A key has a row in one word, and none in the others.
        Ok(joined(terms))
    }

    /// The values in the rows of some keys. The values have codes.
    pub(super) fn coded_rows(
        &self,
        keys: &Expr,
        rows: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<indexed_sets::Expression, Unsupported> {
        use indexed_sets::{Expression as Set, Operation};
        if let Some((through, rows)) = composed(rows) {
            let keys = Expr::Binary(SetOp::Join, Box::new(keys.clone()), Box::new(through));
            return self.coded_rows(&keys, &rows, bound, after);
        }
        let relation = self.indexed_relation(rows).ok_or_else(indexed_expression)?;
        let mut sets = Vec::new();
        for (layout, rows) in self.words(relation, rows, bound, after, false)? {
            let keys = self.lower_keys(keys, bound, after, false)?.1;
            sets.push(Set::Rows(layout, rows, keys));
        }
        let union = |left, right| Set::Set(Operation::Union, Box::new(left), Box::new(right));
        Ok((sets.into_iter().reduce(union)).expect("a relation has a word"))
    }

    /// `keys.rows` and `rows.atoms` of a relation whose values have atoms,
    /// or none where the other side is no set of atoms.
    pub(super) fn join_rows(
        &self,
        left: &Expr,
        right: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<(Width, Term, u64)>, Unsupported> {
        let relation = |expr| {
            self.indexed_relation(expr)
                .filter(|own| self.has_atom_rows(&own.name))
        };
        let (forward, set, rows) = match (relation(left), relation(right)) {
            (None, Some(_)) => (true, left, right),
            (Some(_), None) => (false, right, left),
            _ => return Ok(None),
        };
        let read = || {
            if forward {
                self.lower_keys(set, bound, after, false)
            } else {
                self.lower_term(set, bound, after)
            }
        };
        match read()?.0 {
            Width::Unary => {}
            Width::Empty => return Ok(Some((Width::Empty, Term::Const(0), 0))),
            Width::Binary => return Ok(None),
        }
        let Some(words) = self.read_words(rows, bound, after)? else {
            return Ok(None);
        };
        let support = match (forward, words[0].0.atoms()) {
            (true, Some(atoms)) => atoms.iter().fold(0, |mask, atom| mask | atom),
            _ => words[0].0.all_keys(),
        };
        let mut terms = Vec::with_capacity(words.len());
        for (layout, rows) in words {
            let set = read()?.1;
            // Another word has the rows of these keys.
            if !forward || !matches!(set, Term::Const(keys) if keys & layout.key_mask() == 0) {
                let (rows, set) = (Box::new(rows), Box::new(set));
                terms.push(Term::RowAtoms(layout, rows, set, forward));
            }
        }
        Ok(Some((Width::Unary, joined(terms), support)))
    }

    /// A word of a relation as the state or the configuration has it.
    pub(super) fn stored_word(&self, name: &str, word: usize, after: bool) -> Term {
        match self.slots[name].0 {
            Slot::Config(first) => Term::Config(first + word),
            Slot::State(first) if after => Term::After(first + word),
            Slot::State(first) => Term::Before(first + word),
        }
    }

    /// What an assignment stores in each word of a relation.
    pub(super) fn stored_rows(
        &self,
        relation: &idealis_syntax::Relation,
        expr: &Expr,
        bound: &Bindings,
    ) -> Result<Vec<Term>, Unsupported> {
        let error = match self.words(relation, expr, bound, false, true) {
            Ok(words) => return Ok(words.into_iter().map(|(_, term)| term).collect()),
            Err(error) => error,
        };
        // Any other rows, whose keys and values may have no code (#498).
        let Shape::Binary { from, to, .. } = &relation.shape else {
            return Err(error);
        };
        let has_atoms = self.has_atom_rows(&relation.name);
        let pack = |layout: &Arc<indexed_rows::Layout>| {
            let layout = Arc::clone(layout);
            Ok(if has_atoms {
                let (edges, _) = self.edges(expr, bound, false, Some((from, to)))?;
                Term::PackRows(layout, Box::new(edges))
            } else {
                let own = self.numbers(to);
                Term::PackCodes(
                    layout,
                    self.gathered_write(expr, bound, false, (from, to), own)?,
                )
            })
        };
        let layouts = self.indexed_rows[relation.name.as_str()].iter();
        (layouts.map(pack).collect::<Result<_, _>>()).map_err(|later| error.or_other_way(later))
    }

    /// Whether the digits of a stored relation may not hold some rows, as their
    /// form shows: a key may have two values, or it or its value lie outside
    /// its sort (#468). Rows inside others are asked about once for each of
    /// these, so the last answers are kept.
    pub(super) fn scatters(
        &self,
        relation: &idealis_syntax::Relation,
        rows: &Expr,
        bound: &Bindings,
    ) -> bool {
        if let Expr::Name(_) | Expr::None = rows {
            return false;
        }
        let known = |known: &&Scattered| {
            known.relation == relation.name && known.rows == *rows && known.bound == *bound
        };
        if let Some(known) = self.scattered.borrow().iter().rev().find(known) {
            return known.answer;
        }
        let answer = self.may_scatter(relation, rows, bound);
        let mut answers = self.scattered.borrow_mut();
        if answers.len() == KNOWN {
            answers.clear();
        }
        answers.push(Scattered {
            relation: relation.name.clone(),
            rows: rows.clone(),
            bound: bound.clone(),
            answer,
        });
        answer
    }

    /// Whether the form of some keys shows that they are of the sort of a
    /// relation, without reading them.
    fn keeps_to_keys(
        &self,
        relation: &idealis_syntax::Relation,
        keys: &Expr,
        bound: &Bindings,
    ) -> bool {
        let Shape::Binary { from, .. } = &relation.shape else {
            return false;
        };
        if let Expr::Keys(rows) = keys
            && let Some(other) = self.indexed_relation(rows)
            && !self.has_atom_rows(&other.name)
            && matches!(&other.shape, Shape::Binary { from: own, .. } if own == from)
        {
            return !self.scatters(other, rows, bound);
        }
        !self.model.is_integer_sort(from)
            && !self.refined.contains_key(from.as_str())
            && self.sort_of(keys, bound) == Some(from.as_str())
    }

    fn may_scatter(
        &self,
        relation: &idealis_syntax::Relation,
        rows: &Expr,
        bound: &Bindings,
    ) -> bool {
        let layout = &self.indexed_rows[relation.name.as_str()][0];
        let scattered = |rows| self.scatters(relation, rows, bound);
        // Where nothing is bound, a parameter cannot be read, and the form of
        // an expression tells whether what it computes may leave its sort.
        let nothing_bound = bound.is_empty();
        let stays = |expr: &Expr| {
            nothing_bound
                && !self.lengthens(expr)
                && !self.computed_value(expr)
                && !self.computed_integers(expr)
        };
        let has_digit = |value: &Expr, bound: &Bindings| {
            !lists_values(value)
                && (self
                    .row_value(relation, layout, value, bound, false, false)
                    .is_ok()
                    || stays(value))
        };
        match rows {
            Expr::At(_, inner) | Expr::Binary(SetOp::WithoutKeys, inner, _) => scattered(inner),
            Expr::Map(name, sort, keys, value) => {
                let mut nested = bound.clone();
                let atoms = self.atoms(sort, Some(keys), bound).unwrap_or_default();
                !atoms.into_iter().all(|atom| {
                    nested.insert(name.clone(), Binding::atom(atom, sort));
                    atom & !layout.all_keys() == 0 && has_digit(value, &nested)
                })
            }
            Expr::Binary(SetOp::Product, keys, value) => {
                let within = || {
                    let (_, own, support) = self.lower_keys(keys, bound, false, false).ok()?;
                    Some(!self.keys_outside(layout, keys, &own, support, bound))
                };
                let within =
                    self.keeps_to_keys(relation, keys, bound) || within().unwrap_or(stays(keys));
                !within || !has_digit(value, bound)
            }
            Expr::Binary(SetOp::Union, left, right) => {
                scattered(left)
                    || scattered(right)
                    || !(self.rows_apart(left, right, bound, false)).unwrap_or_default()
            }
            Expr::If(_, left, right) | Expr::Binary(_, left, right) => {
                scattered(left) || scattered(right)
            }
            _ => false,
        }
    }

    /// Whether some of the keys of `->` may lie outside the sort of a
    /// relation.
    fn keys_outside(
        &self,
        layout: &indexed_rows::Layout,
        keys: &Expr,
        own: &Term,
        support: u64,
        bound: &Bindings,
    ) -> bool {
        support & !layout.all_keys() != 0
            || self.lacks_atom(keys, bound) && !matches!(own, Term::Const(1..))
    }

    /// The digit of a value that a row takes.
    fn row_value(
        &self,
        relation: &idealis_syntax::Relation,
        layout: &Arc<indexed_rows::Layout>,
        value: &Expr,
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<Term, Unsupported> {
        let Shape::Binary { to, .. } = &relation.shape else {
            return Err(indexed_expression());
        };
        if layout.atoms().is_none() {
            return self.indexed_term(to, value, bound, after, write);
        }
        if !write && !self.at_most_one(value, bound) {
            return Err(rows_expression(relation));
        }
        // Rows that meet may give a key two integers, or none.
        let atoms = match write && self.model.is_integer_sort(to) {
            true => self.stored_values(to, value, bound, after)?,
            false => self.indexed_field(to, value, bound, after, write)?,
        };
        Ok(match atoms {
            Term::Const(atoms) if let Some(digit) = layout.digit_of(atoms) => Term::Const(digit),
            atoms => Term::RowDigit(Arc::clone(layout), Box::new(atoms)),
        })
    }

    /// Whether the form of an expression shows that it gives no two values.
    fn at_most_one(&self, expr: &Expr, bound: &Bindings) -> bool {
        match expr {
            Expr::At(_, inner) | Expr::Field(inner, _) | Expr::Payload(inner, _) => {
                self.at_most_one(inner, bound)
            }
            Expr::If(_, yes, no) => self.at_most_one(yes, bound) && self.at_most_one(no, bound),
            Expr::Record(..)
            | Expr::Variant(..)
            | Expr::Sequence(..)
            | Expr::Index(..)
            | Expr::Choose(..) => true,
            Expr::Binary(SetOp::Join, keys, rows) => {
                self.at_most_one(keys, bound) && self.one_value_each(rows)
            }
            _ => self.single_key(expr, bound),
        }
    }

    /// Whether the form of a relation shows that no key has two values.
    fn one_value_each(&self, rows: &Expr) -> bool {
        match rows {
            Expr::Name(name) => self.indexed_rows.contains_key(name.as_str()),
            Expr::At(_, inner) => self.one_value_each(inner),
            Expr::If(_, left, right) | Expr::Binary(SetOp::Override, left, right) => {
                self.one_value_each(left) && self.one_value_each(right)
            }
            Expr::Binary(SetOp::WithoutKeys | SetOp::Difference | SetOp::Intersection, left, _) => {
                self.one_value_each(left)
            }
            _ => false,
        }
    }

    /// Whether no key of the rows on one side of `+` has a row on the other,
    /// as their form shows.
    fn rows_apart(
        &self,
        left: &Expr,
        right: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<bool, Unsupported> {
        for (rows, others) in [(right, left), (left, right)] {
            if let Some(keys) = added_keys(rows) {
                let mut apart = true;
                for key in keys {
                    apart = apart && self.lacks_key(others, key, bound, after)?;
                }
                if apart {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Whether the form of a relation shows that `key` has no row in it.
    fn lacks_key(
        &self,
        relation: &Expr,
        key: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<bool, Unsupported> {
        self.spend()?;
        let support = |keys: &Expr| {
            self.lower_term(keys, bound, after)
                .map(|(_, _, support)| support)
        };
        Ok(match relation {
            Expr::None => true,
            Expr::Binary(SetOp::WithoutKeys, base, removed) => {
                names(removed, key)
                    || matches!(self.lower_term(removed, bound, after)?.1,
                        Term::Const(removed) if support(key)? & !removed == 0)
                    || self.lacks_key(base, key, bound, after)?
            }
            Expr::Binary(SetOp::Product, keys, _) | Expr::Map(_, _, keys, _) => {
                support(keys)? & support(key)? == 0
            }
            Expr::Binary(SetOp::Union | SetOp::Override, left, right)
            | Expr::If(_, left, right) => {
                self.lacks_key(left, key, bound, after)?
                    && self.lacks_key(right, key, bound, after)?
            }
            Expr::Binary(SetOp::Difference | SetOp::Intersection, left, _) => {
                self.lacks_key(left, key, bound, after)?
            }
            _ => false,
        })
    }

    /// The rows of a relation to numbered values, one digit for each key.
    /// `write` allows rows that no digits hold, which break the declaration
    /// of the relation that an assignment stores them in.
    fn indexed_rows_term(
        &self,
        relation: &idealis_syntax::Relation,
        word: usize,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<Term, Unsupported> {
        use indexed_rows::Operation;
        let layout = &self.indexed_rows[relation.name.as_str()][word];
        let Shape::Binary { from, to, .. } = &relation.shape else {
            return Err(indexed_expression());
        };
        self.spend()?;
        Ok(match expr {
            Expr::None => Term::Const(0),
            Expr::Name(name)
                if self.indexed_rows.contains_key(name.as_str())
                    && matches!(&self.model.relation(name).expect("known relation").shape,
                    Shape::Binary { from: keys, to: values, .. } if keys == from && values == to) =>
            {
                self.stored_word(name, word, after)
            }
            Expr::At(phase, inner) => {
                return self.indexed_rows_term(
                    relation,
                    word,
                    inner,
                    bound,
                    *phase == Phase::After,
                    write,
                );
            }
            Expr::If(condition, yes, no) => Term::If(
                Box::new(self.predicate(condition, bound, after)?),
                Box::new(self.indexed_rows_term(relation, word, yes, bound, after, write)?),
                Box::new(self.indexed_rows_term(relation, word, no, bound, after, write)?),
            ),
            Expr::Map(name, sort, domain, body) => {
                self.enumerable_domain(name, sort, Some(domain))?;
                let every = matches!(domain.as_ref(), Expr::Name(whole) if whole == sort);
                let mut nested = bound.clone();
                let mut rows = Term::Const(0);
                for atom in self.atoms(sort, Some(domain), bound)? {
                    if atom & !layout.all_keys() != 0 {
                        if !write {
                            return Err(key_outside(relation));
                        }
                    } else if atom & layout.key_mask() == 0 {
                        continue;
                    }
                    nested.insert(name.clone(), Binding::atom(atom, sort));
                    let value = self.row_value(relation, layout, body, &nested, after, write)?;
                    let mut row =
                        indexed_rows(layout, Operation::Product, Term::Const(atom), value);
                    if !every {
                        let key = Expr::Name(name.clone());
                        let member = Formula::Compare(Compare::In, key, domain.as_ref().clone());
                        row = Term::If(
                            Box::new(self.predicate(&member, &nested, after)?),
                            Box::new(row),
                            Box::new(Term::Const(0)),
                        );
                    }
                    rows = indexed_rows(layout, Operation::Union, rows, row);
                }
                rows
            }
            Expr::Binary(op, left, right) => {
                let (op, left, right) = match op {
                    SetOp::Product => {
                        let (_, keys, support) = self.lower_keys(left, bound, after, write)?;
                        if !write && self.keys_outside(layout, left, &keys, support, bound) {
                            return Err(key_outside(relation));
                        }
                        (
                            Operation::Product,
                            keys,
                            self.row_value(relation, layout, right, bound, after, write)?,
                        )
                    }
                    SetOp::Union => {
                        if !write && !self.rows_apart(left, right, bound, after)? {
                            return Err(Unsupported::new(format!(
                                "the rows of {} that + joins may give one key two values, \
                                 which is not supported in this expression",
                                relation.name
                            )));
                        }
                        (
                            Operation::Union,
                            self.indexed_rows_term(relation, word, left, bound, after, write)?,
                            self.indexed_rows_term(relation, word, right, bound, after, write)?,
                        )
                    }
                    SetOp::WithoutKeys => (
                        Operation::WithoutKeys,
                        self.indexed_rows_term(relation, word, left, bound, after, false)?,
                        self.lower_keys(right, bound, after, false)?.1,
                    ),
                    SetOp::Override | SetOp::Difference | SetOp::Intersection => (
                        match op {
                            SetOp::Override => Operation::Override,
                            SetOp::Difference => Operation::Difference,
                            _ => Operation::Intersection,
                        },
                        self.indexed_rows_term(relation, word, left, bound, after, false)?,
                        self.indexed_rows_term(
                            relation,
                            word,
                            right,
                            bound,
                            after,
                            write && *op == SetOp::Override,
                        )?,
                    ),
                    _ => return Err(rows_expression(relation)),
                };
                indexed_rows(layout, op, left, right)
            }
            _ => return Err(rows_expression(relation)),
        })
    }
}
