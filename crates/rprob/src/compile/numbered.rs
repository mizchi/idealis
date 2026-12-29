//! Integers as numbers rather than atoms, for a model whose scope has more
//! of them than a word has bits (#450). A slot or a row that holds one
//! stores its place in its sort. A set of them exists only while an
//! expression is evaluated, so nothing that stores a set of integers, or
//! that has them as keys, is lowered this way.
//!
//! A range sort that is a key or an element of a stored set keeps an atom
//! for each of its integers, and is read as any other atoms are.
use super::*;

pub(super) const NOT_ATOMS: &str = "integers without an atom each are supported only where they are compared, counted, stored one by one, or read as keys";
const MAY_LEAVE: &str = "an integer that its sort may lack is supported only in an assignment";

/// The sorts whose values are keys, or elements of a set that a relation
/// stores, with those of their parts: each value needs an atom.
fn sorts_with_atoms(model: &Model) -> BTreeSet<&str> {
    let mut pending: Vec<&str> = Vec::new();
    for relation in &model.relations {
        let (values, mult) = match &relation.shape {
            Shape::Unary { sig, mult } => (sig, mult),
            Shape::Binary { from, to, mult } => {
                pending.push(from);
                (to, mult)
            }
        };
        if matches!(mult, Mult::Set | Mult::Some) {
            pending.push(values);
        }
    }
    let cases = model.variants.iter().flat_map(|variant| &variant.cases);
    pending.extend(cases.filter_map(|case| case.payload.as_deref()));
    let mut found = BTreeSet::new();
    while let Some(sort) = pending.pop() {
        if found.insert(sort) {
            pending.extend(parts(model, sort));
        }
    }
    found
}

/// The sorts of a record's fields, or of a sequence's elements.
fn parts<'m>(model: &'m Model, sort: &str) -> Vec<&'m str> {
    let fields = (model.record(sort).into_iter())
        .flat_map(|record| record.fields.iter().map(|(_, sort)| sort.as_str()));
    let elements = (model.sequence(sort).into_iter()).map(|seq| seq.element.as_str());
    fields.chain(elements).collect()
}

/// What needs an atom for each integer of the scope, or none.
fn stored_integers(model: &Model) -> Option<String> {
    let numeric = |sort: &str| matches!(sort, idealis_syntax::INT | idealis_syntax::NAT);
    let holds = |sort: &str| {
        let mut pending = vec![sort];
        while let Some(sort) = pending.pop() {
            if numeric(sort) {
                return true;
            }
            pending.extend(parts(model, sort));
        }
        false
    };
    let values = |sort: &str| match numeric(sort) {
        true => "integers".to_owned(),
        false => format!("{sort}, which holds integers,"),
    };
    let relations = model.relations.iter().find_map(|relation| {
        let (sort, mult) = match &relation.shape {
            Shape::Binary { from, .. } if holds(from) => {
                return Some(format!("{}: {} as keys", relation.name, values(from)));
            }
            Shape::Binary { to, mult, .. } => (to, mult),
            Shape::Unary { sig, mult } => (sig, mult),
        };
        (matches!(mult, Mult::Set | Mult::Some) && holds(sort))
            .then(|| format!("{}: a set of {}", relation.name, values(sort)))
    });
    relations.or_else(|| {
        let stored = stored_sorts(model);
        let variants = model.variants.iter();
        let mut cases = variants
            .filter(|variant| stored.contains(variant.name.as_str()))
            .flat_map(|variant| &variant.cases);
        cases.find_map(|case| {
            let payload = case.payload.as_deref().filter(|sort| holds(sort))?;
            Some(format!("{}: {} in a variant", case.tag, values(payload)))
        })
    })
}

/// A conjunction without the parts that hold in every state.
pub(super) fn all(parts: Vec<Predicate>) -> Predicate {
    let mut kept = Vec::with_capacity(parts.len());
    for part in parts {
        match part {
            Predicate::Constant(true) => {}
            Predicate::Constant(false) => return part,
            part => kept.push(part),
        }
    }
    Predicate::all(kept)
}

fn negate(test: Predicate) -> Predicate {
    match test {
        Predicate::Constant(value) => Predicate::Constant(!value),
        Predicate::Not(test) => *test,
        test => Predicate::Not(Box::new(test)),
    }
}

/// A comparison of two integers, of their codes where one coding has both.
fn compare_numbers(op: IntCompare, left: Number, right: Number) -> Predicate {
    let equality = match op {
        IntCompare::Equal => Some(Compare::Equal),
        IntCompare::NotEqual => Some(Compare::NotEqual),
        _ => None,
    };
    match (equality, left, right) {
        (_, Number::Literal(left), Number::Literal(right)) => {
            Predicate::Constant(compare_integers(op, left, right))
        }
        (Some(op), Number::Stored(term, own), Number::Literal(value))
        | (Some(op), Number::Literal(value), Number::Stored(term, own)) => own
            .code(value)
            .map_or(Predicate::Constant(op == Compare::NotEqual), |code| {
                Predicate::compare(op, true, *term, Term::Const(code))
            }),
        (Some(op), Number::Stored(left, a), Number::Stored(right, b)) if a == b => {
            Predicate::compare(op, true, *left, *right)
        }
        (_, left, right) => Predicate::Ints(op, left, right),
    }
}

/// Whether an integer lies between two.
fn between(
    low: Number,
    value: impl Fn() -> Result<Number, Unsupported>,
    high: Number,
) -> Result<Predicate, Unsupported> {
    Ok(all(vec![
        compare_numbers(IntCompare::LessEqual, low, value()?),
        compare_numbers(IntCompare::LessEqual, value()?, high),
    ]))
}

/// The sorts of the keys and of the values of a relation.
type Columns<'m> = (Option<&'m str>, Option<&'m str>);

impl<'m> Compiler<'m> {
    /// Gives a coding to each integer sort, and atoms to the integers of the
    /// range sorts that need them.
    pub(super) fn number_integers(&mut self) -> Result<(), Unsupported> {
        let model = self.model;
        let Some((low, high)) = model.scope.ints else {
            return Ok(());
        };
        if let Some(what) = stored_integers(model) {
            return Err(Unsupported::lacking_bits(format!(
                "{what} needs an atom for each integer of scope Int = {low}..{high}, \
                 more than the 64 atoms or pairs of atoms that rprob has"
            )));
        }
        let mut number = |name: &'m str, low: i64, high: i64, range: bool| {
            let integers = Integers {
                low,
                count: u32::try_from(high - low + 1).unwrap_or(0),
                coding: Coding::Numbers { range },
            };
            (self.indexed).insert(name, Arc::new(indexed::Layout::numbered(integers)));
        };
        number(idealis_syntax::INT, low, high, false);
        number(idealis_syntax::NAT, low.max(0), high, false);
        let with_atoms = sorts_with_atoms(model);
        let mut atoms: Option<(i64, i64)> = None;
        let mut others = Vec::new();
        for range in &model.ranges {
            let (first, last) = model
                .range_bounds(&range.name)
                .expect("a checked model fixes its range ends");
            if first <= last && (first < low || last > high) {
                return Err(Unsupported::new(format!(
                    "entity {} = {first}..{last} leaves the scope Int",
                    range.name
                )));
            }
            if !with_atoms.contains(range.name.as_str()) {
                others.push((&range.name, first, last));
            } else if first <= last {
                atoms = Some(atoms.map_or((first, last), |(low, high)| {
                    (low.min(first), high.max(last))
                }));
            }
        }
        for (name, first, last) in others {
            // A table to integers that are keys as well can be followed.
            let keys = atoms.is_some_and(|(low, high)| low <= first && last <= high);
            if !self.packed || !keys {
                number(name, first, last, true);
            }
        }
        let (low, count) = atoms.map_or((low, 0), |(low, high)| (low, high - low + 1));
        let first = self.atom_count as u32;
        self.allocate(count as usize)?;
        self.integers = Some(Integers {
            low,
            count: count as u32,
            coding: Coding::Bits(first),
        });
        Ok(())
    }

    /// The coding of a sort whose integers are numbers.
    pub(super) fn numbers(&self, sort: &str) -> Option<Integers> {
        self.indexed.get(sort)?.integers()
    }

    /// The coding of an integer sort.
    pub(super) fn coding(&self, sort: &str) -> Option<Integers> {
        self.numbers(sort).or(self.integers)
    }

    /// The atoms of integers.
    pub(super) fn integer_atoms(&self) -> Result<Vec<u64>, Unsupported> {
        if !self.numbered {
            return self.sort(idealis_syntax::INT).map(<[u64]>::to_vec);
        }
        let integers = self.integers.ok_or_else(indexed_expression)?;
        Ok(integers
            .values()
            .filter_map(|value| integers.bit(value))
            .collect())
    }

    /// What a variable of a sort is bound to, one by one. The integers that its
    /// domain never holds are left out: its body need not be readable for them.
    pub(super) fn elements(
        &self,
        sort: &str,
        domain: Option<&Expr>,
        bound: &Bindings,
    ) -> Result<Vec<Binding>, Unsupported> {
        let Some(integers) = self.numbers(sort) else {
            let atoms = self.atoms(sort, domain, bound)?;
            return Ok((atoms.into_iter())
                .map(|atom| Binding::atom(atom, sort))
                .collect());
        };
        let reach = self.reach_of(sort, domain, bound);
        Ok(integers
            .values()
            .filter(|&value| reach.holds(value))
            .map(Binding::Integer)
            .collect())
    }

    /// `elements` of a sort of atoms.
    pub(super) fn atoms(
        &self,
        sort: &str,
        domain: Option<&Expr>,
        bound: &Bindings,
    ) -> Result<Vec<u64>, Unsupported> {
        let atoms = self.sort(sort)?.to_vec();
        if !self.model.is_integer_sort(sort) {
            return Ok(atoms);
        }
        Ok(self.integers_in(self.reach_of(sort, domain, bound), atoms))
    }

    /// What a variable of a sort may be bound to, where only its sort counts.
    fn any_element(&self, sort: &str) -> Binding {
        match self.numbers(sort) {
            Some(integers) => Binding::Integer(integers.low),
            None => {
                let atoms = self.sort(sort).unwrap_or_default();
                Binding::atom(atoms.first().copied().unwrap_or(0), sort)
            }
        }
    }

    /// The sort of the values that an expression gives, or none where it is
    /// a relation or its form does not name one.
    pub(super) fn sort_of(&self, expr: &Expr, bound: &Bindings) -> Option<&'m str> {
        if let Some(held) = self.held(expr) {
            return Some(held.sort);
        }
        if self.reads_gathered(expr, bound) {
            return self.gathered_sort(expr, bound);
        }
        match expr {
            Expr::Name(name) => match bound.get(name) {
                Some(Binding::Parameter { sort, .. } | Binding::Constant { sort, .. }) => {
                    self.declared_sort(sort)
                }
                Some(Binding::Integer(_)) => Some(idealis_syntax::INT),
                None => match self.model.relation(name) {
                    Some(relation) => match &relation.shape {
                        Shape::Unary { sig, .. } => Some(sig),
                        Shape::Binary { .. } => None,
                    },
                    None => (self.member_sort(name)).or_else(|| self.declared_sort(name)),
                },
            },
            Expr::Literal(_)
            | Expr::Count(_)
            | Expr::Length(_)
            | Expr::Arith(..)
            | Expr::Sum(..)
            | Expr::Range(..)
            | Expr::Extremum(..) => Some(idealis_syntax::INT),
            Expr::Select(_, sort, ..) | Expr::Choose(sort, ..) => self.declared_sort(sort),
            Expr::Fold(fold) => self.declared_sort(&fold.accumulator_sort),
            Expr::At(_, inner)
            | Expr::Append(inner, _)
            | Expr::Tail(inner)
            | Expr::Take(inner, _)
            | Expr::RemoveAt(inner, _)
            | Expr::RemoveAll(inner, _)
            | Expr::ReachableFrom(inner, _) => self.sort_of(inner, bound),
            Expr::Record(sort, _) => Some(&self.model.record(sort)?.name),
            Expr::Sequence(sort, _) => Some(&self.model.sequence(sort)?.name),
            Expr::Variant(..) => self.value_sort(expr),
            Expr::If(_, left, right) => {
                (self.sort_of(left, bound)).or_else(|| self.sort_of(right, bound))
            }
            Expr::Binary(op, left, right) if IntegerSetOp::from_set_op(*op).is_some() => {
                (self.sort_of(left, bound)).or_else(|| self.sort_of(right, bound))
            }
            Expr::Binary(SetOp::Join, left, right) => {
                match (self.rows_of(left, bound), self.rows_of(right, bound)) {
                    (None, Some((_, to))) => to,
                    (Some((from, _)), None) => from,
                    _ => None,
                }
            }
            Expr::Keys(relation) => self.rows_of(relation, bound)?.0,
            Expr::Elements(seq) | Expr::Index(seq, _) => {
                let seq = self.model.sequence(self.sort_of(seq, bound)?)?;
                Some(&seq.element)
            }
            Expr::Field(receiver, field) => self.field_sort(self.sort_of(receiver, bound)?, field),
            Expr::Payload(..) => self.value_sort(expr),
            _ => None,
        }
    }

    pub(super) fn field_sort(&self, record: &str, field: &str) -> Option<&'m str> {
        let fields = &self.model.record(record)?.fields;
        let (_, sort) = fields.iter().find(|(name, _)| name == field)?;
        Some(sort)
    }

    /// The sort that a name of a value is a member of.
    fn member_sort(&self, name: &str) -> Option<&'m str> {
        let enums = (self.model.enums.iter()).map(|(sort, members)| (sort, members));
        let mut sorts = enums.chain(&self.model.sig_members);
        let (sort, _) = sorts.find(|(_, members)| members.iter().any(|own| own == name))?;
        Some(sort)
    }

    /// The sorts of the keys and the values of a relation, each where the form
    /// names it, or none where the expression is no relation.
    fn rows_of(&self, expr: &Expr, bound: &Bindings) -> Option<Columns<'m>> {
        match expr {
            Expr::Name(name) if !bound.contains_key(name) => {
                match &self.model.relation(name)?.shape {
                    Shape::Binary { from, to, .. } => Some((Some(from), Some(to))),
                    Shape::Unary { .. } => None,
                }
            }
            Expr::At(_, inner)
            | Expr::Closure(inner)
            | Expr::Binary(SetOp::WithoutKeys, inner, _) => self.rows_of(inner, bound),
            Expr::If(_, left, right)
            | Expr::Binary(
                SetOp::Union | SetOp::Override | SetOp::Difference | SetOp::Intersection,
                left,
                right,
            ) => match (self.rows_of(left, bound), self.rows_of(right, bound)) {
                (Some(left), Some(right)) => Some((left.0.or(right.0), left.1.or(right.1))),
                (left, right) => left.or(right),
            },
            Expr::Binary(SetOp::Product, keys, values) => {
                Some((self.sort_of(keys, bound), self.sort_of(values, bound)))
            }
            Expr::Binary(SetOp::Join, left, right) => {
                let (from, _) = self.rows_of(left, bound)?;
                Some((from, self.rows_of(right, bound)?.1))
            }
            Expr::Map(name, sort, _, body) => {
                let mut bound = bound.clone();
                bound.insert(name.clone(), self.any_element(sort));
                Some((self.declared_sort(sort), self.sort_of(body, &bound)))
            }
            Expr::Field(receiver, field) => {
                let (from, to) = self.rows_of(receiver, bound)?;
                Some((from, to.and_then(|to| self.field_sort(to, field))))
            }
            _ => None,
        }
    }

    /// Whether an expression gives integers that are numbers.
    pub(super) fn is_number(&self, expr: &Expr, bound: &Bindings) -> bool {
        if !self.numbered {
            return false;
        }
        match expr {
            Expr::Literal(value) => (self.integers).is_none_or(|own| own.bit(*value).is_none()),
            Expr::Count(_)
            | Expr::Length(_)
            | Expr::Arith(..)
            | Expr::Sum(..)
            | Expr::Range(..)
            | Expr::Extremum(..) => true,
            Expr::Choose(sort, ..) => self.model.is_integer_sort(sort),
            Expr::At(_, inner) => self.is_number(inner, bound),
            Expr::If(_, left, right) => self.is_number(left, bound) || self.is_number(right, bound),
            Expr::Binary(op, left, right) if IntegerSetOp::from_set_op(*op).is_some() => {
                self.is_number(left, bound) || self.is_number(right, bound)
            }
            Expr::Name(name) if matches!(bound.get(name), Some(Binding::Integer(_))) => true,
            Expr::Keys(_) | Expr::Binary(SetOp::Join, ..) | Expr::ReachableFrom(..)
                if let Some(numbers) = self.gathers_numbers(expr, bound) =>
            {
                numbers
            }
            // Keys have atoms, and a relation that leads to integers is no set.
            Expr::Binary(SetOp::Join, keys, rows) => {
                self.rows_of(rows, bound).is_some()
                    && !self.is_relation(keys, bound)
                    && self.holds_numbers(rows, bound)
            }
            Expr::Name(_)
            | Expr::Fold(_)
            | Expr::Select(..)
            | Expr::Elements(_)
            | Expr::Index(..)
            | Expr::Field(..)
            | Expr::Payload(..) => {
                (self.sort_of(expr, bound)).is_some_and(|sort| self.numbers(sort).is_some())
            }
            _ => false,
        }
    }

    /// Whether the values of a relation are integers that are numbers.
    fn holds_numbers(&self, rows: &Expr, bound: &Bindings) -> bool {
        match rows {
            Expr::Binary(SetOp::Product, _, values) | Expr::Map(_, _, _, values) => {
                self.is_number(values, bound)
            }
            Expr::Binary(SetOp::Join, _, inner)
            | Expr::At(_, inner)
            | Expr::Closure(inner)
            | Expr::Binary(SetOp::WithoutKeys, inner, _) => self.holds_numbers(inner, bound),
            Expr::If(_, left, right) | Expr::Binary(_, left, right) => {
                self.holds_numbers(left, bound) || self.holds_numbers(right, bound)
            }
            _ => (self.rows_of(rows, bound).and_then(|(_, to)| to))
                .is_some_and(|to| self.numbers(to).is_some()),
        }
    }

    /// Whether an expression gives integers that may have no atom.
    pub(super) fn lacks_atom(&self, expr: &Expr, bound: &Bindings) -> bool {
        self.computed_integers(expr) || self.is_number(expr, bound)
    }

    /// Whether an expression gives one value in every state that keeps the
    /// declarations.
    fn exactly_one(&self, expr: &Expr, bound: &Bindings) -> bool {
        match expr {
            Expr::Literal(_)
            | Expr::Count(_)
            | Expr::Length(_)
            | Expr::Arith(..)
            | Expr::Sum(..)
            | Expr::Record(..)
            | Expr::Fold(_)
            | Expr::Choose(..) => true,
            Expr::Name(name) => {
                bound.contains_key(name)
                    || self.held(expr).is_some()
                    || self.members.contains_key(name.as_str())
                    || self.model.relation(name).is_some_and(|relation| {
                        matches!(
                            relation.shape,
                            Shape::Unary {
                                mult: Mult::One,
                                ..
                            }
                        )
                    })
            }
            Expr::At(_, inner) | Expr::Field(inner, _) => self.exactly_one(inner, bound),
            Expr::If(_, left, right) => {
                self.exactly_one(left, bound) && self.exactly_one(right, bound)
            }
            Expr::Extremum(_, set) => {
                let mut parts = vec![set.as_ref()];
                while let Some(part) = parts.pop() {
                    match part {
                        Expr::Binary(SetOp::Union | SetOp::SetUnion, left, right) => {
                            parts.extend([left.as_ref(), right.as_ref()]);
                        }
                        _ if self.exactly_one(part, bound) => return true,
                        _ => {}
                    }
                }
                false
            }
            Expr::Binary(SetOp::Join, key, rows) => {
                let mut rows = rows.as_ref();
                while let Expr::At(_, inner) = rows {
                    rows = inner;
                }
                let Expr::Name(name) = rows else {
                    return false;
                };
                let Some(Shape::Binary {
                    from,
                    mult: Mult::One,
                    ..
                }) = self.model.relation(name).map(|relation| &relation.shape)
                else {
                    return false;
                };
                self.exactly_one(key, bound) && self.is_in(key, from, bound)
            }
            _ => false,
        }
    }

    /// Whether what a field is given is one value where the field is read. `max`
    /// and `min` of an empty set are none, as is `at` outside a sequence (#505),
    /// but the type checker requires that there is known to be a value there.
    pub(super) fn one_in_field(&self, expr: &Expr, bound: &Bindings) -> bool {
        match expr {
            Expr::Extremum(..) | Expr::Index(..) => true,
            Expr::At(_, inner) => self.one_in_field(inner, bound),
            Expr::If(_, yes, no) => self.one_in_field(yes, bound) && self.one_in_field(no, bound),
            _ => self.exactly_one(expr, bound),
        }
    }

    /// Whether the form of a value shows that a sort of atoms has it.
    fn is_in(&self, value: &Expr, sort: &str, bound: &Bindings) -> bool {
        let atom = match value {
            Expr::Name(name) => match (bound.get(name), self.members.get(name.as_str())) {
                (Some(Binding::Constant { atom, .. }), _) => Some(*atom),
                (None, Some(member)) => Some(*member),
                _ => None,
            },
            Expr::Literal(value) => self.integers.and_then(|own| own.bit(*value)),
            _ => None,
        };
        match atom {
            Some(atom) => (self.sort(sort)).is_ok_and(|atoms| atoms.contains(&atom)),
            None => self.sort_of(value, bound) == Some(sort),
        }
    }

    /// An integer that the form of an expression fixes.
    pub(super) fn fixed_number(&self, expr: &Expr, bound: &Bindings) -> Option<i64> {
        match expr {
            Expr::Literal(value) => Some(*value),
            Expr::Name(name) => match bound.get(name)? {
                Binding::Integer(value) => Some(*value),
                Binding::Constant { atom, .. } => (self.integers)
                    .filter(|own| own.contains_bit(*atom))
                    .map(|own| own.decode(*atom)),
                Binding::Parameter { .. } => None,
            },
            Expr::At(_, inner) => self.fixed_number(inner, bound),
            _ => None,
        }
    }

    /// The number that a slot, a row, a field or an element stores.
    fn stored_number(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<(Term, Integers)>, Unsupported> {
        if let Expr::At(phase, inner) = expr {
            return self.stored_number(inner, bound, *phase == Phase::After);
        }
        let stored = matches!(
            expr,
            Expr::Name(_)
                | Expr::Fold(_)
                | Expr::Binary(SetOp::Join, ..)
                | Expr::Field(..)
                | Expr::Index(..)
        ) && !self.computed_integers(expr);
        if !stored {
            return Ok(None);
        }
        let Some((sort, own)) =
            (self.indexed_sort(expr, bound)).and_then(|sort| Some((sort, self.numbers(sort)?)))
        else {
            return Ok(None);
        };
        Ok(Some((
            self.indexed_value(sort, expr, bound, after, false)?,
            own,
        )))
    }

    /// An integer as a slot or a part of a value stores it.
    pub(super) fn integer_code(
        &self,
        integers: Integers,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<Term, Unsupported> {
        self.spend()?;
        match expr {
            Expr::None => return Ok(Term::Const(0)),
            Expr::At(phase, inner) => {
                return self.integer_code(integers, inner, bound, *phase == Phase::After, write);
            }
            Expr::If(condition, yes, no) => {
                return Ok(Term::If(
                    Box::new(self.predicate(condition, bound, after)?),
                    Box::new(self.integer_code(integers, yes, bound, after, write)?),
                    Box::new(self.integer_code(integers, no, bound, after, write)?),
                ));
            }
            _ => {}
        }
        if let Some(code) = (self.fixed_number(expr, bound)).and_then(|value| integers.code(value))
        {
            return Ok(Term::Const(code));
        }
        if let Some((term, own)) = self.stored_number(expr, bound, after)? {
            if own == integers {
                return Ok(term);
            }
            let values = own.values();
            let reach = self.held(expr).map(|held| held.reach);
            if integers.covers(values.start, values.end - 1)
                || reach.is_some_and(|reach| reach.is_within(integers.values()))
            {
                return Ok(Term::Recode(Box::new(term), own, integers));
            }
        }
        if write {
            let operand = self.numbered_operand(expr, bound, after)?;
            return Ok(Term::EncodeInteger(Box::new(operand), integers));
        }
        let within = (self.sort_of(expr, bound))
            .and_then(|sort| self.model.range_bounds(sort))
            .is_some_and(|(low, high)| integers.covers(low, high));
        if let Some(own) = self.integers
            && within
            && !self.is_number(expr, bound)
            && self.exactly_one(expr, bound)
        {
            let (_, term) = self.term(expr, bound, after)?;
            return Ok(Term::Recode(Box::new(term), own, integers));
        }
        let reach = self.reach_of_integer(expr, bound);
        if self.one_in_field(expr, bound) && reach.is_within(integers.values()) {
            let operand = Box::new(self.numbered_operand(expr, bound, after)?);
            let value = value_sets::Expression::Integers(operand, integers);
            return Ok(Term::OnlyValue(Box::new(value)));
        }
        Err(Unsupported::new(MAY_LEAVE))
    }

    /// The atoms of keys. `write` keeps a key that has none, which breaks
    /// the declaration of the relation that would store its row.
    pub(super) fn lower_keys(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
        write: bool,
    ) -> Result<(Width, Term, u64), Unsupported> {
        let own = match self.integers {
            Some(own) if self.lacks_atom(expr, bound) => own,
            _ => return self.lower_term(expr, bound, after),
        };
        if let Some(value) = self.fixed_number(expr, bound)
            && let Some(bit) = own.bit(value).or((!write).then_some(0))
        {
            return Ok((Width::Unary, Term::Const(bit), bit));
        }
        let keys = self.integer_operand(expr, bound, after)?;
        let support = self.integer_atoms()?.iter().fold(0, |mask, bit| mask | bit);
        Ok((Width::Unary, Term::KeyIntegers(keys, own, write), support))
    }

    /// The atom of a number that a field of a range sort surely has.
    pub(super) fn atom_in_field(
        &self,
        sort: &str,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<Term>, Unsupported> {
        let stays = self.is_number(expr, bound)
            && !self.indexed.contains_key(sort)
            && self.stays_in_field(sort, expr, bound);
        if !stays {
            return Ok(None);
        }
        let (_, atom, _) = self.lower_keys(expr, bound, after, false)?;
        Ok(Some(atom))
    }

    /// Whether a value is surely one integer of the range sort of a field.
    pub(super) fn stays_in_field(&self, sort: &str, expr: &Expr, bound: &Bindings) -> bool {
        (self.model.range_bounds(sort)).is_some_and(|(low, high)| {
            let reach = self.reach_of_integer(expr, bound);
            self.one_in_field(expr, bound) && reach.is_within(low..high + 1)
        })
    }

    /// `rows.integers`: the keys of the rows that hold one of them.
    pub(super) fn keys_of_numbers(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<(Width, Term, u64)>, Unsupported> {
        if !self.numbered {
            return Ok(None);
        }
        let Expr::Binary(SetOp::Join, rows, values) = expr else {
            return Ok(None);
        };
        let Some(relation) = self.indexed_relation(rows) else {
            return Ok(None);
        };
        let Shape::Binary { to, .. } = &relation.shape else {
            return Ok(None);
        };
        let Some(own) = self.numbers(to) else {
            return Ok(None);
        };
        let mut terms = Vec::new();
        let mut keys = 0;
        for (layout, rows) in self.words(relation, rows, bound, after, false)? {
            let values = Box::new(self.numbered_operand(values, bound, after)?);
            keys = layout.all_keys();
            terms.push(Term::KeysOf(layout, Box::new(rows), values, own));
        }
        Ok(Some((Width::Unary, rows::joined(terms), keys)))
    }

    /// A number, for what the other forms of a scalar do not read.
    pub(super) fn numbered_scalar(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<Number>, Unsupported> {
        let (true, Some(own)) = (self.numbered, self.integers) else {
            return Ok(None);
        };
        if let Some(value) = self.fixed_number(expr, bound) {
            return Ok(Some(Number::Literal(value)));
        }
        if let Some((term, own)) = self.stored_number(expr, bound, after)? {
            return Ok(Some(Number::Stored(Box::new(term), own)));
        }
        let several = match expr {
            Expr::Extremum(_, set) => self.one_integers(set).is_none(),
            Expr::Count(_)
            | Expr::Length(_)
            | Expr::Arith(..)
            | Expr::Sum(..)
            | Expr::At(..)
            | Expr::If(..) => false,
            Expr::None => true,
            _ => self.is_number(expr, bound),
        };
        if !several {
            return Ok(None);
        }
        let set = Box::new(self.numbered_operand(expr, bound, after)?);
        Ok(Some(Number::Extreme(Extremum::Min, set, own)))
    }

    /// The numbers of a domain whose condition holds, each of them asked for.
    fn unrolled_numbers(
        &self,
        (name, sort): (&str, &str),
        domain: Option<&Expr>,
        condition: &Formula,
        bound: &Bindings,
        after: bool,
    ) -> Result<IntegerOperand, Unsupported> {
        self.enumerable_domain(name, sort, domain)?;
        let mut nested = bound.clone();
        let mut choices = Vec::new();
        for element in self.elements(sort, domain, bound)? {
            let Binding::Integer(value) = element else {
                return Err(indexed_expression());
            };
            nested.insert(name.to_owned(), element);
            let member = self.member(name, domain, &nested, after)?;
            let condition = self.predicate(condition, &nested, after)?;
            let chosen = all(member.into_iter().chain([condition]).collect());
            if !matches!(chosen, Predicate::Constant(false)) {
                choices.push((value, chosen));
            }
        }
        Ok(IntegerOperand::Select(choices))
    }

    /// The integers of an expression, whether they are numbers or atoms.
    pub(super) fn numbered_operand(
        &self,
        expr: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<IntegerOperand, Unsupported> {
        use IntegerOperand as Set;
        self.spend()?;
        let own = self.integers.ok_or_else(indexed_expression)?;
        if let Some(set) = self.gathered_integers(expr, bound, after)? {
            return Ok(set);
        }
        if let Some((term, own)) = self.stored_number(expr, bound, after)? {
            return Ok(Set::Stored(term, own));
        }
        let read = |expr: &Expr| self.numbered_operand(expr, bound, after).map(Box::new);
        let sort = self.sort_of(expr, bound);
        let numbers = sort.and_then(|sort| self.numbers(sort));
        Ok(match expr {
            Expr::None => Set::Select(Vec::new()),
            Expr::At(phase, inner) => {
                return self.numbered_operand(inner, bound, *phase == Phase::After);
            }
            Expr::If(condition, yes, no) => Set::If(
                Box::new(self.predicate(condition, bound, after)?),
                read(yes)?,
                read(no)?,
            ),
            Expr::Binary(op, left, right) if let Some(op) = IntegerSetOp::from_set_op(*op) => {
                Set::Set(op, read(left)?, read(right)?)
            }
            Expr::Range(low, high) => Set::Range(
                Box::new(self.scalar(low, bound, after)?),
                Box::new(self.scalar(high, bound, after)?),
            ),
            Expr::Extremum(extremum, set) if self.one_integers(set).is_none() => {
                Set::Extreme(*extremum, read(set)?)
            }
            Expr::Choose(_, false, _) => return Err(Unsupported::new(CHOOSE_MAY_BE_EMPTY)),
            Expr::Choose(_, true, set) => Set::Extreme(Extremum::Min, read(set)?),
            Expr::Literal(_)
            | Expr::Count(_)
            | Expr::Length(_)
            | Expr::Arith(..)
            | Expr::Sum(..)
            | Expr::Extremum(..) => Set::Scalar(self.scalar(expr, bound, after)?),
            Expr::Name(name) if bound.contains_key(name) => {
                Set::Scalar(self.scalar(expr, bound, after)?)
            }
            _ if self.holds_integer(expr) => Set::Scalar(self.scalar(expr, bound, after)?),
            // A sort as a set.
            Expr::Name(_) if let Some(numbers) = numbers => {
                let values = numbers.values();
                Set::Range(
                    Box::new(Number::Literal(values.start)),
                    Box::new(Number::Literal(values.end - 1)),
                )
            }
            Expr::Select(name, sort, domain, condition)
                if self.is_visited(name, sort, domain.as_deref()) =>
            {
                let domain = domain.as_deref();
                let visited = || {
                    let chosen = self.selected((name, sort), domain, condition, bound, after)?;
                    Ok(Set::Values(Box::new(chosen), numbers.unwrap_or(own)))
                };
                self.or_unrolling(sort, domain, visited, || {
                    self.unrolled_numbers((name, sort), domain, condition, bound, after)
                })?
            }
            Expr::Select(name, sort, domain, condition) if let Some(numbers) = numbers => {
                let domain = domain.as_deref();
                let unrolled =
                    || self.unrolled_numbers((name, sort), domain, condition, bound, after);
                self.or_visiting(name, unrolled, || {
                    let chosen = self.chosen((name, sort), domain, condition, bound, after)?;
                    Ok(Set::Values(Box::new(chosen), numbers))
                })?
            }
            // The integers of other rows have atoms.
            Expr::Binary(SetOp::Join, keys, rows)
                if let Some(own) = numbers
                    && self.is_number(expr, bound) =>
            {
                Set::Rows(Box::new(self.coded_rows(keys, rows, bound, after)?), own)
            }
            Expr::Elements(seq) | Expr::Index(seq, _) => {
                let own = numbers.unwrap_or(own);
                let items = self.sequence_items(expr, seq, bound, after)?;
                Set::Values(Box::new(items), own)
            }
            Expr::Field(receiver, _) | Expr::Payload(receiver, _)
                if numbers.is_some() || self.computed_value(receiver) =>
            {
                let own = numbers.unwrap_or(own);
                let part = self.value_part(expr, receiver, bound, after)?;
                Set::Values(Box::new(part), own)
            }
            _ => {
                let (width, term) = self.term(expr, bound, after)?;
                if matches!(width, Width::Binary) {
                    return Err(Unsupported::new("expected a set of integers"));
                }
                Set::Stored(term, own)
            }
        })
    }

    /// A test of integers that are numbers.
    pub(super) fn numbered_test(
        &self,
        formula: &Formula,
        bound: &Bindings,
        after: bool,
    ) -> Result<Option<Predicate>, Unsupported> {
        let (true, Some(own)) = (self.numbered, self.integers) else {
            return Ok(None);
        };
        Ok(Some(match formula {
            Formula::Ints(op, left, right) => compare_numbers(
                *op,
                self.number(left, bound, after)?,
                self.number(right, bound, after)?,
            ),
            Formula::Compare(op, left, right)
                if [left, right]
                    .iter()
                    .any(|side| self.lacks_atom(side, bound)) =>
            {
                let negated = matches!(op, Compare::NotIn | Compare::NotEqual);
                let test = if matches!(op, Compare::In | Compare::NotIn) {
                    self.contained(left, right, bound, after)?
                } else {
                    self.same_integers(left, right, bound, after)?
                };
                if negated { negate(test) } else { test }
            }
            Formula::Mult(mult, set) if self.lacks_atom(set, bound) => {
                if let Some((term, _)) = self.stored_number(set, bound, after)? {
                    match mult {
                        Mult::One | Mult::Some => negate(Predicate::Empty(term)),
                        Mult::Set | Mult::Lone => Predicate::Constant(true),
                    }
                } else {
                    let set = self.numbered_operand(set, bound, after)?;
                    Predicate::IntegerMultiplicity(*mult, Box::new(set), own)
                }
            }
            Formula::Empty(set) if self.lacks_atom(set, bound) => {
                if let Some((term, _)) = self.stored_number(set, bound, after)? {
                    Predicate::Empty(term)
                } else {
                    let set = Box::new(self.numbered_operand(set, bound, after)?);
                    negate(Predicate::IntegerMultiplicity(Mult::Some, set, own))
                }
            }
            _ => return Ok(None),
        }))
    }

    fn same_integers(
        &self,
        left: &Expr,
        right: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Predicate, Unsupported> {
        if self.exactly_one(left, bound) && self.exactly_one(right, bound) {
            return Ok(compare_numbers(
                IntCompare::Equal,
                self.scalar(left, bound, after)?,
                self.scalar(right, bound, after)?,
            ));
        }
        for (side, other) in [(left, right), (right, left)] {
            let Some((term, own)) = self.stored_number(side, bound, after)? else {
                continue;
            };
            if matches!(other, Expr::None) {
                return Ok(Predicate::Empty(term));
            }
            // The code of an integer differs from that of none.
            if let Some(value) = self.fixed_number(other, bound) {
                let stored = Number::Stored(Box::new(term), own);
                return Ok(compare_numbers(
                    IntCompare::Equal,
                    stored,
                    Number::Literal(value),
                ));
            }
            if let Some((other, coding)) = self.stored_number(other, bound, after)?
                && coding == own
            {
                return Ok(Predicate::compare(Compare::Equal, true, term, other));
            }
        }
        Ok(Predicate::IntegerSets(
            Compare::Equal,
            Box::new(self.numbered_operand(left, bound, after)?),
            Box::new(self.numbered_operand(right, bound, after)?),
            self.integers.ok_or_else(indexed_expression)?,
        ))
    }

    fn contained(
        &self,
        left: &Expr,
        right: &Expr,
        bound: &Bindings,
        after: bool,
    ) -> Result<Predicate, Unsupported> {
        if let Some(inclusion) = range_inclusion(left, right) {
            return self.predicate(&inclusion, bound, after);
        }
        let own = self.integers.ok_or_else(indexed_expression)?;
        let one = self.exactly_one(left, bound);
        let stored = if one {
            None
        } else {
            self.stored_number(left, bound, after)?
        };
        if !one && stored.is_none() {
            return Ok(Predicate::IntegerSets(
                Compare::In,
                Box::new(self.numbered_operand(left, bound, after)?),
                Box::new(self.numbered_operand(right, bound, after)?),
                own,
            ));
        }
        let value = || self.scalar(left, bound, after);
        let sort = match right {
            Expr::Name(name)
                if !bound.contains_key(name) && self.model.relation(name).is_none() =>
            {
                self.numbers(name)
            }
            _ => None,
        };
        let test = if let Some((phase, low, high)) = range_operand(right) {
            let after = phase.map_or(after, |phase| phase == Phase::After);
            let low = self.scalar(low, bound, after)?;
            let high = self.scalar(high, bound, after)?;
            between(low, value, high)?
        } else if let Some(sort) = sort {
            let values = sort.values();
            let ends = (
                Number::Literal(values.start),
                Number::Literal(values.end - 1),
            );
            between(ends.0, value, ends.1)?
        } else if self.exactly_one(right, bound) {
            compare_numbers(
                IntCompare::Equal,
                value()?,
                self.scalar(right, bound, after)?,
            )
        } else {
            let set = self.numbered_operand(right, bound, after)?;
            match (value()?, set) {
                (Number::Literal(value), IntegerOperand::Stored(term, own)) if own.numbered() => {
                    let stored = Number::Stored(Box::new(term), own);
                    compare_numbers(IntCompare::Equal, stored, Number::Literal(value))
                }
                (Number::Stored(value, coding), IntegerOperand::Stored(term, own))
                    if own.numbered() && own == coding =>
                {
                    Predicate::compare(Compare::Equal, true, *value, term)
                }
                (value, set) => Predicate::IntegerSets(
                    Compare::In,
                    Box::new(IntegerOperand::Scalar(value)),
                    Box::new(set),
                    own,
                ),
            }
        };
        Ok(match stored {
            Some((term, _)) => Predicate::Any(vec![Predicate::Empty(term), test]),
            None => test,
        })
    }
}
