//! Symbolic values for the inductive check (plans 0170, 0171). Atoms of finite sorts are
//! expanded; integers are unbounded `Int` terms. A set is a list of guarded
//! tuples; a guard is a Bool term and an element is an atom name or an Int
//! term. Terms are SMT-LIB text.
use idealis_model::{
    Arith, CheckKind, Compare, Expr, Formula, Int, IntCompare, Model, Mult, Quantifier, SetOp,
    Shape,
};
use std::collections::{BTreeMap, BTreeSet};

pub type Unsupported = String;

/// The most nodes whose closure squares the node matrix; a larger one is
/// ranked (plan 0177).
const SQUARED_NODES: usize = 16;

/// The most rows whose `lone` compares every pair (plan 0177).
const LADDER_ROWS: usize = 6;

/// The most values of a fold's accumulator carried as terms of the ones
/// before; more are named by fresh integers (#386).
const FOLD_ROWS: usize = 16;

/// The most elements of a range of literal bounds (plan 0177).
const RANGE_ELEMENTS: i64 = 4096;

/// The most `n^3` terms of a whole closure ranked from every node: encoding
/// is not counted against the work budget, and 80 nodes took minutes
/// before the solver started (plan 0177).
const RANKED_CLOSURE_TERMS: usize = 100_000;

/// The factors a product of two terms is split on: the CTI search first
/// bounds integers by 16.
const PRODUCT_FACTORS: i64 = 16;
type R<T> = Result<T, Unsupported>;
/// The rows of a set with picked elements that `#` compares pairwise.
const PICKED_ROWS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Elem {
    Atom(String),
    Int(String),
    /// A value of a record, by its fields in declaration order (plan 0177).
    Record(String, Vec<Elem>),
    /// A value of a variant: its tag, and its payload if the case has one.
    Variant(String, Vec<Elem>),
    /// A value of a sequence, its elements in order.
    Sequence(Vec<Elem>),
    /// One of the candidates, the one at the index the integer term holds:
    /// an element of a sequence whose values are too many to list, each
    /// position choosing its own. A template's index is a hole `?p.path`.
    Pick(String, std::sync::Arc<Vec<Elem>>),
}

/// A set of tuples, each present when its guard holds.
#[derive(Clone, Debug, Default)]
pub struct Set(pub Vec<(String, Vec<Elem>)>);

pub fn and(parts: impl IntoIterator<Item = String>) -> String {
    let mut kept: Vec<String> = Vec::new();
    for part in parts {
        match part.as_str() {
            "true" => {}
            "false" => return "false".into(),
            _ => {
                // Flatten nested conjunctions and drop repeats.
                for piece in split("and", part) {
                    if kept.contains(&not(piece.clone())) {
                        return "false".into();
                    }
                    if !kept.contains(&piece) {
                        kept.push(piece);
                    }
                }
            }
        }
    }
    match kept.len() {
        0 => "true".into(),
        1 => kept.pop().unwrap(),
        _ => nest("and", kept),
    }
}

pub fn or(parts: impl IntoIterator<Item = String>) -> String {
    let mut kept: Vec<String> = Vec::new();
    for part in parts {
        match part.as_str() {
            "false" => {}
            "true" => return "true".into(),
            _ => {
                for piece in split("or", part) {
                    if kept.contains(&not(piece.clone())) {
                        return "true".into();
                    }
                    if !kept.contains(&piece) {
                        kept.push(piece);
                    }
                }
            }
        }
    }
    match kept.len() {
        0 => "false".into(),
        1 => kept.pop().unwrap(),
        _ => nest("or", kept),
    }
}

/// `(op …)` with at most 64 operands, the arity rusmt accepts: longer
/// lists nest in groups of 64.
fn nest(op: &str, mut terms: Vec<String>) -> String {
    while terms.len() > 64 {
        terms = terms
            .chunks(64)
            .map(|chunk| match chunk {
                [one] => one.clone(),
                many => format!("({op} {})", many.join(" ")),
            })
            .collect();
    }
    format!("({op} {})", terms.join(" "))
}

/// The top-level terms of `(op t1 t2 …)`, or the term itself.
fn split(op: &str, term: String) -> Vec<String> {
    let Some(body) = term
        .strip_prefix(&format!("({op} "))
        .and_then(|rest| rest.strip_suffix(')'))
        .filter(|_| whole(&term))
    else {
        return vec![term];
    };
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    let mut in_quote = false;
    for (index, c) in body.char_indices() {
        match c {
            '|' => in_quote = !in_quote,
            '(' if !in_quote => depth += 1,
            ')' if !in_quote => depth -= 1,
            ' ' if !in_quote && depth == 0 => {
                if index > start {
                    out.push(body[start..index].to_owned());
                }
                start = index + 1;
            }
            _ => {}
        }
    }
    if start < body.len() {
        out.push(body[start..].to_owned());
    }
    out
}

/// Whether two guards cannot both hold, by a conjunct and its negation.
fn exclusive(a: &str, b: &str) -> bool {
    let a = split("and", a.to_owned());
    let b = split("and", b.to_owned());
    a.iter().any(|p| b.contains(&not(p.clone()))) || b.iter().any(|p| a.contains(&not(p.clone())))
}

/// Whether the parenthesis opening `term` closes at its end.
fn whole(term: &str) -> bool {
    let mut depth = 0i32;
    let mut in_quote = false;
    for (index, c) in term.char_indices() {
        match c {
            '|' => in_quote = !in_quote,
            '(' if !in_quote => depth += 1,
            ')' if !in_quote => {
                depth -= 1;
                if depth == 0 {
                    return index == term.len() - 1;
                }
            }
            _ => {}
        }
    }
    false
}

pub fn not(part: String) -> String {
    match part.as_str() {
        "true" => "false".into(),
        "false" => "true".into(),
        _ => match part
            .strip_prefix("(not ")
            .and_then(|rest| rest.strip_suffix(')'))
        {
            Some(inner) if whole(&part) => inner.to_owned(),
            _ => format!("(not {part})"),
        },
    }
}

pub fn implies(a: String, b: String) -> String {
    or([not(a), b])
}

pub fn iff(a: String, b: String) -> String {
    match (a.as_str(), b.as_str()) {
        ("true", _) => b,
        (_, "true") => a,
        ("false", _) => not(b),
        (_, "false") => not(a),
        _ if a == b => "true".into(),
        _ => format!("(= {a} {b})"),
    }
}

fn int_eq(a: &str, b: &str) -> String {
    if a == b {
        return "true".into();
    }
    if let (Ok(x), Ok(y)) = (a.parse::<i64>(), b.parse::<i64>()) {
        return if x == y { "true" } else { "false" }.into();
    }
    // One order for both sides, so a repeated equality is dropped.
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    format!("(= {a} {b})")
}

pub fn int_literal(value: i64) -> String {
    if value < 0 {
        format!("(- {})", -(value as i128))
    } else {
        value.to_string()
    }
}

fn elem_eq(a: &Elem, b: &Elem) -> String {
    match (a, b) {
        (Elem::Pick(x, xs), Elem::Pick(y, ys)) if xs == ys => int_eq(x, y),
        (Elem::Pick(index, candidates), other) | (other, Elem::Pick(index, candidates)) => {
            or(candidates.iter().enumerate().map(|(at, candidate)| {
                let equal = elem_eq(candidate, other);
                if equal == "false" {
                    equal
                } else {
                    and([int_eq(index, &at.to_string()), equal])
                }
            }))
        }
        (Elem::Atom(x), Elem::Atom(y)) => if x == y { "true" } else { "false" }.into(),
        (Elem::Int(x), Elem::Int(y)) => int_eq(x, y),
        (Elem::Record(x, xs), Elem::Record(y, ys))
        | (Elem::Variant(x, xs), Elem::Variant(y, ys))
            if x == y =>
        {
            tuple_eq(xs, ys)
        }
        (Elem::Sequence(xs), Elem::Sequence(ys)) => tuple_eq(xs, ys),
        _ => "false".into(),
    }
}

fn tuple_eq(a: &[Elem], b: &[Elem]) -> String {
    if a.len() != b.len() {
        return "false".into();
    }
    and(a.iter().zip(b).map(|(x, y)| elem_eq(x, y)))
}

impl Set {
    fn single(elem: Elem) -> Self {
        Set(vec![("true".into(), vec![elem])])
    }

    /// Merge entries with the same atom-only tuple, and drop false guards.
    /// Each picked element replaced by its candidates, for an operation
    /// that takes an element apart.
    fn expanded(self) -> Self {
        let mut out = Vec::new();
        for (guard, tuple) in self.0 {
            let mut rows = vec![(guard, Vec::new())];
            for elem in tuple {
                let options = picked(elem);
                let mut next = Vec::with_capacity(rows.len() * options.len());
                for (guard, prefix) in &rows {
                    for (chosen, value) in &options {
                        let mut tuple: Vec<Elem> = prefix.clone();
                        tuple.push(value.clone());
                        next.push((and([guard.clone(), chosen.clone()]), tuple));
                    }
                }
                rows = next;
            }
            out.extend(rows);
        }
        Set(out)
    }

    fn normalize(self) -> Self {
        let mut atoms: BTreeMap<Vec<Elem>, Vec<String>> = BTreeMap::new();
        let mut order = Vec::new();
        let mut ints = Vec::new();
        let mut seen: BTreeMap<Vec<Elem>, usize> = BTreeMap::new();
        for (guard, tuple) in self.0 {
            if guard == "false" {
                continue;
            }
            if tuple.iter().all(|e| constant(e).is_some()) {
                if !atoms.contains_key(&tuple) {
                    order.push(tuple.clone());
                }
                atoms.entry(tuple).or_default().push(guard);
            } else if let Some(&at) = seen.get(&tuple) {
                let (old, _): &mut (String, Vec<Elem>) = &mut ints[at];
                *old = or([std::mem::take(old), guard]);
            } else {
                seen.insert(tuple.clone(), ints.len());
                ints.push((guard, tuple));
            }
        }
        let mut out: Vec<_> = order
            .into_iter()
            .map(|tuple| {
                let guards = atoms.remove(&tuple).unwrap();
                (or(guards), tuple)
            })
            .collect();
        out.extend(ints);
        Set(out)
    }

    pub fn member(&self, tuple: &[Elem]) -> String {
        or(self
            .0
            .iter()
            .map(|(guard, other)| and([guard.clone(), tuple_eq(tuple, other)])))
    }

    fn subset(&self, other: &Set) -> String {
        let atoms = |tuple: &[Elem]| tuple.iter().all(|elem| matches!(elem, Elem::Atom(_)));
        // Two tuples of atoms are equal only when they are the same, so
        // those rows are looked up: a closure over 80 atoms has 6,400 rows
        // on each side.
        let mut exact: BTreeMap<&[Elem], Vec<String>> = BTreeMap::new();
        let mut rest = Vec::new();
        for (guard, tuple) in &other.0 {
            if atoms(tuple) {
                exact
                    .entry(tuple.as_slice())
                    .or_default()
                    .push(guard.clone());
            } else {
                rest.push((guard.clone(), tuple.clone()));
            }
        }
        let rest = Set(rest);
        and(self.0.iter().map(|(guard, tuple)| {
            let member = if atoms(tuple) {
                or(exact
                    .get(tuple.as_slice())
                    .into_iter()
                    .flatten()
                    .cloned()
                    .chain([rest.member(tuple)]))
            } else {
                other.member(tuple)
            };
            implies(guard.clone(), member)
        }))
    }

    fn some(&self) -> String {
        or(self.0.iter().map(|(guard, _)| guard.clone()))
    }

    /// At most one distinct tuple.
    fn lone(&self) -> String {
        let mut parts = Vec::new();
        for (i, (gi, ti)) in self.0.iter().enumerate() {
            for (gj, tj) in &self.0[i + 1..] {
                if exclusive(gi, gj) {
                    continue;
                }
                parts.push(implies(and([gi.clone(), gj.clone()]), tuple_eq(ti, tj)));
            }
        }
        and(parts)
    }

    fn mult(&self, mult: Mult) -> String {
        match mult {
            Mult::One => and([self.some(), self.lone()]),
            Mult::Lone => self.lone(),
            Mult::Some => self.some(),
            Mult::Set => "true".into(),
        }
    }
}

/// The finite sorts and their atoms.
pub struct Universe {
    pub atoms: BTreeMap<String, Vec<String>>,
    /// `scope Int`, the elements of a set of integers (plan 0177).
    pub ints: Option<(i64, i64)>,
    /// The fields of each record and data, with their sorts (plan 0177).
    pub records: BTreeMap<String, Vec<(String, String)>>,
    /// The cases of each variant, with their payload sorts.
    pub variants: BTreeMap<String, Vec<(String, Option<String>)>>,
    /// The element sort and the most elements of each sequence.
    pub sequences: BTreeMap<String, (String, usize)>,
    /// The values of each record of finitely many values, with their names
    /// (#385): every combination of its fields within the scope, as the
    /// reference semantics enumerates a record sort.
    pub keys: BTreeMap<String, Vec<(String, Elem)>>,
    /// The ends of each range sort that they are fixed for (#271), as a
    /// config fixes them: its values are those integers.
    pub ranges: BTreeMap<String, (i64, i64)>,
}

impl Universe {
    pub fn new(model: &Model) -> Self {
        let mut atoms = BTreeMap::new();
        let mut sorts: Vec<String> = model.sigs.clone();
        sorts.extend(model.enums.iter().map(|(name, _)| name.clone()));
        sorts.extend(model.sums.iter().map(|(name, _)| name.clone()));
        sorts.push(idealis_model::BOOL.into());
        let mut ranges = BTreeMap::new();
        for range in &model.ranges {
            if let Some(bounds) = model.range_bounds(&range.name) {
                ranges.insert(range.name.clone(), bounds);
            }
        }
        for sort in sorts {
            if let Some(bounds) = model.range_bounds(&sort) {
                ranges.insert(sort, bounds);
                continue;
            }
            atoms.insert(sort.clone(), idealis_model::bindings::keys(model, &sort));
        }
        let mut keys = BTreeMap::new();
        for record in &model.records {
            if key_count(model, &atoms, &record.name).is_some_and(|count| count <= TEMPLATES) {
                let values = idealis_model::bindings::key_values(model, &record.name)
                    .iter()
                    .map(|value| (label(value), data_elem(value)))
                    .collect();
                keys.insert(record.name.clone(), values);
            }
        }
        Universe {
            atoms,
            keys,
            ranges,
            ints: model.scope.ints,
            records: model
                .records
                .iter()
                .map(|record| (record.name.clone(), record.fields.clone()))
                .collect(),
            sequences: model
                .sequences
                .iter()
                .map(|seq| (seq.name.clone(), (seq.element.clone(), seq.max)))
                .collect(),
            variants: model
                .variants
                .iter()
                .map(|variant| {
                    let cases = variant
                        .cases
                        .iter()
                        .map(|case| (case.tag.clone(), case.payload.clone()))
                        .collect();
                    (variant.name.clone(), cases)
                })
                .collect(),
        }
    }

    /// A record, data or variant sort.
    fn structured(&self, sort: &str) -> bool {
        self.records.contains_key(sort)
            || self.variants.contains_key(sort)
            || self.sequences.contains_key(sort)
    }

    fn finite(&self, sort: &str) -> bool {
        self.atoms.contains_key(sort)
    }

    /// The values that key a relation from `sort`, with their names: its
    /// atoms, or the values of a key record.
    pub fn key_values(&self, sort: &str) -> Option<Vec<(String, Elem)>> {
        if let Some(atoms) = self.atoms.get(sort) {
            return Some(
                atoms
                    .iter()
                    .map(|atom| (atom.clone(), Elem::Atom(atom.clone())))
                    .collect(),
            );
        }
        if let Some(&(low, high)) = self.ranges.get(sort) {
            return Some(
                (low..=high)
                    .map(|value| (value.to_string(), Elem::Int(int_literal(value))))
                    .collect(),
            );
        }
        self.keys.get(sort).cloned()
    }

    fn atom(&self, name: &str) -> bool {
        self.atoms
            .values()
            .any(|atoms| atoms.iter().any(|a| a == name))
    }
}

/// How many values a record has before its refinements, when each field is
/// an atom, an integer within `scope Int`, a range of fixed ends, or such a
/// record; `None` otherwise, as for a range whose ends a config sets.
fn key_count(model: &Model, atoms: &BTreeMap<String, Vec<String>>, sort: &str) -> Option<usize> {
    let record = model.record(sort)?;
    record.fields.iter().try_fold(1usize, |count, (_, field)| {
        let values = if let Some(atoms) = atoms.get(field) {
            atoms.len()
        } else if let Some((low, high)) = model.range_bounds(field) {
            usize::try_from(high - low + 1).unwrap_or(0)
        } else if is_int(field) {
            let (low, high) = model.scope.ints?;
            let low = if field == idealis_model::NAT {
                low.max(0)
            } else {
                low
            };
            usize::try_from(high - low + 1).unwrap_or(0)
        } else {
            key_count(model, atoms, field)?
        };
        count.checked_mul(values)
    })
}

/// A key value as an element: integers are literals.
pub fn data_elem(value: &idealis_model::reference::Data) -> Elem {
    use idealis_model::reference::Data;
    match value {
        Data::Atom(atom) => Elem::Atom(atom.clone()),
        Data::Int(value) => Elem::Int(int_literal(*value)),
        Data::Record(name, fields) => Elem::Record(
            name.clone(),
            fields.iter().map(|(_, field)| data_elem(field)).collect(),
        ),
        Data::Sequence(items) => Elem::Sequence(items.iter().map(data_elem).collect()),
        Data::Variant(tag, payload) => Elem::Variant(
            tag.clone(),
            payload.iter().map(|value| data_elem(value)).collect(),
        ),
    }
}

/// A key value's part of a variable name: its atoms and integers in field
/// order.
fn label(value: &idealis_model::reference::Data) -> String {
    use idealis_model::reference::Data;
    match value {
        Data::Atom(atom) => atom.clone(),
        Data::Int(value) => value.to_string(),
        Data::Record(_, fields) => fields
            .iter()
            .map(|(_, field)| label(field))
            .collect::<Vec<_>>()
            .join("."),
        Data::Sequence(_) | Data::Variant(..) => idealis_model::bindings::key(value),
    }
}

/// The value of a literal integer element.
pub(super) fn constant(elem: &Elem) -> Option<i64> {
    match elem {
        Elem::Atom(_) => Some(0),
        Elem::Pick(..) => None,
        Elem::Record(_, fields) | Elem::Variant(_, fields) | Elem::Sequence(fields) => fields
            .iter()
            .try_for_each(|f| constant(f).map(|_| ()))
            .map(|()| 0),
        Elem::Int(term) => term.parse().ok().or_else(|| {
            let inner = term.strip_prefix("(- ")?.strip_suffix(')')?;
            inner.parse::<i64>().ok().map(|value| -value)
        }),
    }
}

/// The value of an integer expression of literals.
fn constant_expr(expr: &Expr) -> Option<i64> {
    match expr {
        Expr::Literal(value) => Some(*value),
        Expr::Arith(op, a, b) => {
            let (a, b) = (constant_expr(a)?, constant_expr(b)?);
            op.apply(a, b)
        }
        _ => None,
    }
}

/// The relations whose integers are encoded within `scope Int`: sets of
/// integers, and relations keyed by records with an integer (#385).
pub fn integer_sets(model: &Model) -> Vec<String> {
    fn integers(model: &Model, sort: &str) -> bool {
        model.record(sort).is_some_and(|record| {
            record
                .fields
                .iter()
                .any(|(_, field)| is_int(field) || integers(model, field))
        })
    }
    model
        .relations
        .iter()
        .filter(|relation| match &relation.shape {
            Shape::Unary { sig, mult } => is_int(sig) && matches!(mult, Mult::Set | Mult::Some),
            Shape::Binary { from, .. } => integers(model, from),
        })
        .map(|relation| relation.name.clone())
        .collect()
}

fn is_int(sort: &str) -> bool {
    sort == idealis_model::INT || sort == idealis_model::NAT
}

/// A state: each relation's set, and the declarations of its variables.
#[derive(Clone)]
pub struct State {
    pub relations: BTreeMap<String, Set>,
}

/// SMT declarations collected while encoding.
#[derive(Default)]
pub struct Decls {
    pub bools: Vec<String>,
    pub ints: Vec<String>,
    /// Constraints that hold of every declared value (`Nat` is nonnegative).
    pub facts: Vec<String>,
    seen: BTreeSet<String>,
}

impl Decls {
    fn bool(&mut self, name: String) -> String {
        let quoted = format!("|{name}|");
        self.bools.push(quoted.clone());
        quoted
    }
    fn int(&mut self, name: String, nat: bool) -> String {
        // A shared name declares one variable; `Nat` and `Int` holes at
        // the same path stay apart so the bound of one does not limit the
        // other.
        let name = if nat { name } else { format!("{name}.i") };
        let quoted = format!("|{name}|");
        if !self.seen.insert(quoted.clone()) {
            return quoted;
        }
        self.ints.push(quoted.clone());
        if nat {
            self.facts.push(format!("(>= {quoted} 0)"));
        }
        quoted
    }
}

/// The most values one declared slot of a record sort has.
const TEMPLATES: usize = 4096;

/// The values a declared slot of `sort` holds, one per combination of the
/// atoms of its finite parts: the atoms naming the combination, and the
/// value with a hole `?n.path` (`Nat`) or `?i.path` (`Int`) per integer.
pub fn templates(universe: &Universe, sort: &str) -> R<Vec<(Vec<String>, Elem)>> {
    if let Some(atoms) = universe.atoms.get(sort) {
        return Ok(atoms
            .iter()
            .map(|atom| (vec![atom.clone()], Elem::Atom(atom.clone())))
            .collect());
    }
    if let Some(&(low, high)) = universe.ranges.get(sort) {
        if high - low >= RANGE_ELEMENTS {
            return Err(format!("more than {RANGE_ELEMENTS} values of {sort}"));
        }
        return Ok((low..=high)
            .map(|value| (vec![value.to_string()], Elem::Int(int_literal(value))))
            .collect());
    }
    if is_int(sort) {
        let hole = if sort == idealis_model::NAT {
            "?n"
        } else {
            "?i"
        };
        return Ok(vec![(Vec::new(), Elem::Int(hole.into()))]);
    }
    if let Some((element, max)) = universe.sequences.get(sort) {
        // One template per length and elements; the key starts with the
        // length so that keys of different lengths differ.
        let options = templates(universe, element)?;
        let mut out = Vec::new();
        let mut level: Vec<(Vec<String>, Vec<Elem>)> = vec![(Vec::new(), Vec::new())];
        for length in 0..=*max {
            for (key, items) in &level {
                let mut named = vec![format!("n{length}")];
                named.extend(key.iter().cloned());
                out.push((named, Elem::Sequence(items.clone())));
            }
            if length == *max {
                break;
            }
            if out.len() + level.len() * options.len() > TEMPLATES {
                // Each position picks one of the element's values instead,
                // one template per length.
                if options.iter().any(|(_, option)| has_holes(option)) {
                    return Err(format!("more than {TEMPLATES} values of {sort}"));
                }
                let candidates: std::sync::Arc<Vec<Elem>> =
                    std::sync::Arc::new(options.into_iter().map(|(_, option)| option).collect());
                return Ok((0..=*max)
                    .map(|length| {
                        let items = (0..length)
                            .map(|at| Elem::Pick(format!("?p.i{at}"), candidates.clone()))
                            .collect();
                        (vec![format!("n{length}")], Elem::Sequence(items))
                    })
                    .collect());
            }
            let mut next = Vec::new();
            for (key, items) in &level {
                for (more, elem) in &options {
                    let mut key = key.clone();
                    key.extend(more.iter().cloned());
                    let mut items = items.clone();
                    items.push(under(elem, &format!("i{length}")));
                    next.push((key, items));
                }
            }
            level = next;
        }
        return Ok(out);
    }
    if let Some(cases) = universe.variants.get(sort) {
        let mut out = Vec::new();
        for (tag, payload) in cases {
            match payload {
                None => out.push((vec![tag.clone()], Elem::Variant(tag.clone(), Vec::new()))),
                Some(payload) => {
                    for (more, elem) in templates(universe, payload)? {
                        let mut key = vec![tag.clone()];
                        key.extend(more);
                        out.push((key, Elem::Variant(tag.clone(), vec![under(&elem, "value")])));
                    }
                }
            }
            if out.len() > TEMPLATES {
                return Err(format!("more than {TEMPLATES} values of {sort}"));
            }
        }
        return Ok(out);
    }
    let fields = universe
        .records
        .get(sort)
        .ok_or_else(|| format!("a value of {sort}"))?;
    let mut out: Vec<(Vec<String>, Vec<Elem>)> = vec![(Vec::new(), Vec::new())];
    for (field, field_sort) in fields {
        let options = templates(universe, field_sort)?;
        if out.len() * options.len() > TEMPLATES {
            return Err(format!("more than {TEMPLATES} values of {sort}"));
        }
        let mut next = Vec::new();
        for (key, elems) in &out {
            for (more, elem) in &options {
                let mut key = key.clone();
                key.extend(more.iter().cloned());
                let mut elems = elems.clone();
                elems.push(under(elem, field));
                next.push((key, elems));
            }
        }
        out = next;
    }
    Ok(out
        .into_iter()
        .map(|(key, elems)| (key, Elem::Record(sort.to_owned(), elems)))
        .collect())
}

/// `elem` as the value of `field`: its holes' paths start with the field.
fn under(elem: &Elem, field: &str) -> Elem {
    match elem {
        Elem::Int(hole) if hole.starts_with('?') => {
            Elem::Int(format!("{}.{field}{}", &hole[..2], &hole[2..]))
        }
        Elem::Record(name, fields) => Elem::Record(
            name.clone(),
            fields.iter().map(|f| under(f, field)).collect(),
        ),
        Elem::Variant(tag, payload) => Elem::Variant(
            tag.clone(),
            payload.iter().map(|f| under(f, field)).collect(),
        ),
        Elem::Sequence(items) => Elem::Sequence(items.iter().map(|f| under(f, field)).collect()),
        Elem::Pick(hole, candidates) if hole.starts_with('?') => Elem::Pick(
            format!("{}.{field}{}", &hole[..2], &hole[2..]),
            candidates.clone(),
        ),
        other => other.clone(),
    }
}

/// `template` with a fresh integer named `base` and the path per hole.
pub fn fill(template: &Elem, decls: &mut Decls, base: &str) -> Elem {
    match template {
        Elem::Int(hole) if hole.starts_with('?') => {
            let path = if hole.len() == 2 {
                ".value"
            } else {
                &hole[2..]
            };
            Elem::Int(decls.int(format!("{base}{path}"), hole.starts_with("?n")))
        }
        Elem::Record(name, fields) => Elem::Record(
            name.clone(),
            fields.iter().map(|f| fill(f, decls, base)).collect(),
        ),
        Elem::Variant(tag, payload) => Elem::Variant(
            tag.clone(),
            payload.iter().map(|f| fill(f, decls, base)).collect(),
        ),
        Elem::Sequence(items) => {
            Elem::Sequence(items.iter().map(|f| fill(f, decls, base)).collect())
        }
        Elem::Pick(hole, candidates) if hole.starts_with('?') => {
            let path = if hole.len() == 2 { ".pick" } else { &hole[2..] };
            pick(decls, format!("{base}{path}"), candidates.clone())
        }
        other => other.clone(),
    }
}

/// A pick among `candidates` by a fresh index named `name`.
fn pick(decls: &mut Decls, name: String, candidates: std::sync::Arc<Vec<Elem>>) -> Elem {
    let index = decls.int(name, true);
    decls
        .facts
        .push(format!("(< {index} {})", candidates.len()));
    Elem::Pick(index, candidates)
}

/// Each candidate of a picked element with the condition that it is the
/// one, or the element itself.
pub(super) fn picked(elem: Elem) -> Vec<(String, Elem)> {
    match elem {
        Elem::Pick(index, candidates) => candidates
            .iter()
            .enumerate()
            .map(|(at, candidate)| (int_eq(&index, &at.to_string()), candidate.clone()))
            .collect(),
        other => vec![("true".to_owned(), other)],
    }
}

fn has_holes(elem: &Elem) -> bool {
    match elem {
        Elem::Int(hole) | Elem::Pick(hole, _) => hole.starts_with('?'),
        Elem::Record(_, fields) | Elem::Variant(_, fields) | Elem::Sequence(fields) => {
            fields.iter().any(has_holes)
        }
        Elem::Atom(_) => false,
    }
}

/// The rows of one declared slot of a record sort: one per template, each
/// present by its own Boolean, unless the slot holds exactly one value of
/// a sort with one template.
fn record_rows(
    universe: &Universe,
    decls: &mut Decls,
    base: &str,
    name: &str,
    sort: &str,
    mult: Mult,
    key: &[Elem],
) -> R<Vec<(String, Vec<Elem>)>> {
    let templates = templates(universe, sort)?;
    if matches!(mult, Mult::Set | Mult::Some) && templates.iter().any(|(_, t)| has_holes(t)) {
        // One integer per template could not hold two values that differ
        // in an integer only.
        return Err(format!("{name}: a set of {sort} values with integers"));
    }
    let mut rows = Vec::new();
    let outer = base;
    for (parts, template) in &templates {
        let base = parts
            .iter()
            .fold(base.to_owned(), |base, part| format!("{base}.{part}"));
        let present = if mult == Mult::One && templates.len() == 1 {
            "true".to_owned()
        } else {
            decls.bool(format!("{base}.has"))
        };
        // At most one value of a `one` or `lone` slot is present, so its
        // templates share their integers: a field then reads as one term
        // rather than one per template (plan 0177).
        let shared = if matches!(mult, Mult::One | Mult::Lone) {
            outer
        } else {
            &base
        };
        let mut tuple = key.to_vec();
        tuple.push(fill(template, decls, shared));
        rows.push((present, tuple));
    }
    Ok(rows)
}

/// The symbolic set of a declared relation, with fresh variables.
fn declared(
    universe: &Universe,
    decls: &mut Decls,
    prefix: &str,
    name: &str,
    shape: &Shape,
) -> R<Set> {
    let var = |parts: &[&str]| format!("{prefix}.{name}.{}", parts.join("."));
    match shape {
        Shape::Unary { sig, mult } if universe.finite(sig) => Ok(Set(universe.atoms[sig]
            .iter()
            .map(|atom| (decls.bool(var(&[atom])), vec![Elem::Atom(atom.clone())]))
            .collect())),
        Shape::Unary { sig, mult } if is_int(sig) => {
            let nat = sig == idealis_model::NAT;
            let present = match mult {
                Mult::One => "true".to_owned(),
                Mult::Lone => decls.bool(var(&["present"])),
                _ => {
                    // One Boolean per integer of the scope (plan 0177);
                    // `Report::bounded` says the elements are limited.
                    let (lo, hi) = universe
                        .ints
                        .ok_or_else(|| format!("{name}: a set of integers without scope Int"))?;
                    let lo = if nat { lo.max(0) } else { lo };
                    return Ok(Set((lo..=hi)
                        .map(|value| {
                            (
                                decls.bool(var(&[&value.to_string()])),
                                vec![Elem::Int(int_literal(value))],
                            )
                        })
                        .collect()));
                }
            };
            Ok(Set(vec![(
                present,
                vec![Elem::Int(decls.int(var(&["value"]), nat))],
            )]))
        }
        Shape::Unary { sig, mult }
            if universe.structured(sig) || universe.ranges.contains_key(sig) =>
        {
            Ok(Set(record_rows(
                universe,
                decls,
                &format!("{prefix}.{name}"),
                name,
                sig,
                *mult,
                &[],
            )?))
        }
        Shape::Binary { from, to, mult } => {
            let keys = universe
                .key_values(from)
                .ok_or_else(|| format!("{name}: a relation of an unsupported shape"))?;
            let mut out = Vec::new();
            for (label, key) in &keys {
                if let Some(atoms) = universe.atoms.get(to) {
                    for b in atoms {
                        out.push((
                            decls.bool(var(&[label, b])),
                            vec![key.clone(), Elem::Atom(b.clone())],
                        ));
                    }
                } else if is_int(to) {
                    let nat = to == idealis_model::NAT;
                    let present = match mult {
                        Mult::One => "true".to_owned(),
                        Mult::Lone => decls.bool(var(&[label, "present"])),
                        _ => return Err(format!("{name}: a set of integers per key")),
                    };
                    out.push((
                        present,
                        vec![
                            key.clone(),
                            Elem::Int(decls.int(var(&[label, "value"]), nat)),
                        ],
                    ));
                } else if universe.structured(to) {
                    out.extend(record_rows(
                        universe,
                        decls,
                        &format!("{prefix}.{name}.{label}"),
                        name,
                        to,
                        *mult,
                        std::slice::from_ref(key),
                    )?);
                } else {
                    return Err(format!("{name}: a relation of an unsupported shape"));
                }
            }
            Ok(Set(out))
        }
        _ => Err(format!("{name}: a relation of an unsupported shape")),
    }
}

pub struct Encoder<'m> {
    pub model: &'m Model,
    pub universe: Universe,
    pub decls: Decls,
    /// The auxiliary integer named for each integer value with several
    /// rows, so a repeated `sat(x + 1)` is one term.
    named: BTreeMap<String, (String, String)>,
    /// The auxiliary count named for each counted set (plan 0176).
    counts: BTreeMap<String, String>,
    /// Auxiliary Bool variables declared so far.
    fresh: usize,
    /// The closure built for each relation, by its rows (plan 0177).
    closures: BTreeMap<String, Set>,
    /// How many closures were bounded instead of built.
    pub bounded: usize,
    /// Each ranked reach built so far, to relate it to the later ones.
    reaches: Vec<Reach>,
    /// Conditions under which an evaluation encoded so far fails, as a
    /// `choose` from an empty set does in the reference semantics (#320).
    faults: Vec<String>,
}

/// A ranked reach: its nodes and their membership, and the rows that may
/// justify a member, roots by node and edges by their ends.
#[derive(Clone)]
struct Reach {
    nodes: Vec<Elem>,
    inside: Vec<String>,
    roots: Vec<(String, usize)>,
    edges: Vec<(String, usize, usize)>,
}

/// The environment of an expression: the state and bound names.
#[derive(Clone)]
struct Env<'s> {
    state: &'s State,
    bound: BTreeMap<String, Elem>,
}

impl<'m> Encoder<'m> {
    pub fn new(model: &'m Model) -> Self {
        Encoder {
            universe: Universe::new(model),
            model,
            decls: Decls::default(),
            named: BTreeMap::new(),
            counts: BTreeMap::new(),
            closures: BTreeMap::new(),
            bounded: 0,
            reaches: Vec::new(),
            fresh: 0,
            faults: Vec::new(),
        }
    }

    /// The one value of a set as one element, with whether it has one: a
    /// set of several rows of the same shape gets fresh integers equal to
    /// the present row's, as `scalar` names an integer.
    fn single(&mut self, set: &Set) -> R<(String, Elem)> {
        let set = set.clone().normalize();
        if let [(guard, tuple)] = set.0.as_slice() {
            let [elem] = tuple.as_slice() else {
                return Err("a value of tuples".into());
            };
            return Ok((guard.clone(), elem.clone()));
        }
        let Some((_, first)) = set.0.first() else {
            return Err("an empty value".into());
        };
        let shape = skeleton(first);
        if first.len() != 1 || set.0.iter().any(|(_, tuple)| skeleton(tuple) != shape) {
            return Err("a value of several shapes".into());
        }
        fn fresh(elem: &Elem, decls: &mut Decls) -> Elem {
            match elem {
                Elem::Int(_) => {
                    Elem::Int(decls.int(format!("aux.value.{}", decls.ints.len()), false))
                }
                Elem::Record(name, fields) => Elem::Record(
                    name.clone(),
                    fields.iter().map(|f| fresh(f, decls)).collect(),
                ),
                Elem::Variant(tag, payload) => Elem::Variant(
                    tag.clone(),
                    payload.iter().map(|f| fresh(f, decls)).collect(),
                ),
                Elem::Sequence(items) => {
                    Elem::Sequence(items.iter().map(|f| fresh(f, decls)).collect())
                }
                Elem::Pick(_, candidates) => pick(
                    decls,
                    format!("aux.pick.{}", decls.ints.len()),
                    candidates.clone(),
                ),
                atom => atom.clone(),
            }
        }
        let value = fresh(&first[0], &mut self.decls);
        for (guard, tuple) in &set.0 {
            let holds = tuple_eq(std::slice::from_ref(&value), tuple);
            self.decls.facts.push(implies(guard.clone(), holds));
        }
        Ok((set.some(), value))
    }

    /// The condition under which an evaluation encoded since the last call
    /// fails (#320): `false` when none can.
    pub fn faults(&mut self) -> String {
        or(std::mem::take(&mut self.faults))
    }

    /// `encode`, whose evaluation fails only where `cond` holds: the
    /// reference evaluates that part only there, as the right side of an
    /// `and` after the left side holds.
    fn under<T>(&mut self, cond: &str, encode: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        let mark = self.faults.len();
        let out = encode(self)?;
        let fault = or(self.faults.split_off(mark));
        if fault != "false" {
            self.faults.push(and([cond.to_owned(), fault]));
        }
        Ok(out)
    }

    /// The one integer of a set, with whether it has one. A set with several
    /// rows gets an auxiliary integer equal to the present row's value: an
    /// `ite` in each comparison would make rusmt split on it every time.
    fn scalar(&mut self, set: &Set) -> R<(String, String)> {
        let expanded;
        let set = if set.0.iter().any(|(_, tuple)| tuple.iter().any(has_pick)) {
            expanded = set.clone().expanded();
            &expanded
        } else {
            set
        };
        if let [(guard, tuple)] = set.0.as_slice() {
            let [Elem::Int(term)] = tuple.as_slice() else {
                return Err("an integer expression of non-integers".into());
            };
            return Ok((guard.clone(), term.clone()));
        }
        let key = format!("{:?}", set.0);
        if let Some(found) = self.named.get(&key) {
            return Ok(found.clone());
        }
        let aux = self.decls.int(format!("aux.{}", self.named.len()), false);
        for (guard, tuple) in &set.0 {
            let [Elem::Int(term)] = tuple.as_slice() else {
                return Err("an integer expression of non-integers".into());
            };
            self.decls
                .facts
                .push(implies(guard.clone(), int_eq(&aux, term)));
        }
        let found = (set.some(), aux);
        self.named.insert(key, found.clone());
        Ok(found)
    }

    /// An auxiliary integer equal to `value` divided by a positive literal
    /// and rounded down (#384). Every value has exactly one such integer, so
    /// naming it neither adds nor removes a state.
    fn quotient(&mut self, value: &str, divisor: i64) -> String {
        let key = format!("{value} / {divisor}");
        if let Some((_, found)) = self.named.get(&key) {
            return found.clone();
        }
        let aux = self.decls.int(format!("aux.{}", self.named.len()), false);
        let least = format!("(* {divisor} {aux})");
        self.decls.facts.push(format!("(<= {least} {value})"));
        self.decls
            .facts
            .push(format!("(< {value} (+ {least} {divisor}))"));
        self.named.insert(key, ("true".into(), aux.clone()));
        aux
    }

    /// The quotient and remainder of `value` by a divisor that no fact or
    /// config fixes, rounded down: every config of the model fixes it to a
    /// positive integer, as parsing checks (#384), so it is at least 1
    /// here. Their product with the divisor is not linear, so they are
    /// integers bound only by what holds of every positive divisor, which
    /// admits the true quotient and remainder among others.
    fn quotient_by(&mut self, value: &str, divisor: &str) -> (String, String) {
        let key = format!("{value} / {divisor}");
        if let (Some((_, quotient)), Some((_, rest))) = (
            self.named.get(&key).cloned(),
            self.named.get(&format!("{key} rest")).cloned(),
        ) {
            return (quotient, rest);
        }
        let quotient = self.decls.int(format!("aux.{}", self.named.len()), false);
        self.named
            .insert(key.clone(), ("true".into(), quotient.clone()));
        let rest = self.decls.int(format!("aux.{}", self.named.len()), false);
        self.named
            .insert(format!("{key} rest"), ("true".into(), rest.clone()));
        let facts = [
            format!("(>= {divisor} 1)"),
            format!("(<= 0 {rest})"),
            format!("(< {rest} {divisor})"),
            // Rounded down, the quotient lies between 0 and the value, or
            // between the value and -1.
            implies(
                format!("(>= {value} 0)"),
                format!("(and (<= 0 {quotient}) (<= {quotient} {value}))"),
            ),
            implies(
                format!("(< {value} 0)"),
                format!("(and (<= {value} {quotient}) (<= {quotient} (- 1)))"),
            ),
            implies(format!("(>= {value} 0)"), format!("(<= {rest} {value})")),
            // Below the divisor, nothing is divided off; at or past it,
            // at least one divisor is.
            implies(
                format!("(and (<= 0 {value}) (< {value} {divisor}))"),
                format!("(and (= {quotient} 0) (= {rest} {value}))"),
            ),
            implies(
                format!("(>= {value} {divisor})"),
                format!("(and (>= {quotient} 1) (<= {rest} (- {value} {divisor})))"),
            ),
        ];
        self.decls.facts.extend(facts);
        (quotient, rest)
    }

    /// The product of two integer terms, neither a literal: an auxiliary
    /// integer equal to `k * b` where `a` is `k`, for each `k` within
    /// `PRODUCT_FACTORS`, and beyond of the sign the factors' signs give. The true product is among its
    /// values, and a CTI with integers within the bound has it exactly.
    fn product(&mut self, a: &str, b: &str) -> String {
        let key = format!("{a} * {b}");
        if let Some((_, product)) = self.named.get(&key) {
            return product.clone();
        }
        let product = self.decls.int(format!("aux.{}", self.named.len()), false);
        self.named.insert(key, ("true".into(), product.clone()));
        for factor in -PRODUCT_FACTORS..=PRODUCT_FACTORS {
            let k = int_literal(factor);
            self.decls.facts.push(implies(
                format!("(= {a} {k})"),
                format!("(= {product} (* {k} {b}))"),
            ));
        }
        let at_least = |term: &str| format!("(>= {term} 0)");
        let at_most = |term: &str| format!("(<= {term} 0)");
        self.decls.facts.extend([
            implies(and([at_least(a), at_least(b)]), at_least(&product)),
            implies(and([at_most(a), at_most(b)]), at_least(&product)),
            implies(and([at_least(a), at_most(b)]), at_most(&product)),
            implies(and([at_most(a), at_least(b)]), at_most(&product)),
        ]);
        product
    }

    /// A Bool variable equal to `term`, so a term used again in a
    /// closure or a count is not copied into every later one.
    /// A Bool variable equal to `term`, so that a solution gives its value.
    pub fn name(&mut self, term: String) -> String {
        if term == "true" || term == "false" {
            let name = self.decls.bool(format!("aux.b{}", self.fresh));
            self.fresh += 1;
            self.decls.facts.push(iff(name.clone(), term));
            return name;
        }
        self.name_bool(term)
    }

    fn name_bool(&mut self, term: String) -> String {
        if term == "true" || term == "false" || term.starts_with('|') {
            return term;
        }
        let name = self.decls.bool(format!("aux.b{}", self.fresh));
        self.fresh += 1;
        self.decls.facts.push(iff(name.clone(), term));
        name
    }

    /// The pairs joined by paths of one or more rows of `edges` (plan 0176):
    /// repeated squaring of the node matrix until the paths are as long as
    /// the nodes are many. Squaring by `Set` joins would build `n^4` terms;
    /// the matrix builds `n^3` per round. Past `SQUARED_NODES`, reach from
    /// each node is ranked instead (plan 0177).
    fn closure(&mut self, edges: Set) -> R<Set> {
        let edges = edges.normalize();
        let key = format!("{:?}", edges.0);
        if let Some(found) = self.closures.get(&key) {
            return Ok(found.clone());
        }
        let closure = self.closure_uncached(edges)?;
        self.closures.insert(key, closure.clone());
        Ok(closure)
    }

    fn closure_uncached(&mut self, edges: Set) -> R<Set> {
        let mut nodes: Vec<Elem> = Vec::new();
        for (_, tuple) in &edges.0 {
            if tuple.len() != 2 || tuple.iter().any(|elem| matches!(elem, Elem::Int(_))) {
                return Err("a closure of a relation that is not between atoms".into());
            }
            for elem in tuple {
                if !nodes.contains(elem) {
                    nodes.push(elem.clone());
                }
            }
        }
        let n = nodes.len();
        let rounds = usize::BITS - n.saturating_sub(1).leading_zeros();
        if n > SQUARED_NODES {
            // One ranked reach from each node's successors.
            if n.pow(3) > RANKED_CLOSURE_TERMS {
                return Ok(self.bounded_closure(&nodes, edges));
            }
            let mut out = Vec::new();
            for source in &nodes {
                let first = self.binary(SetOp::Join, Set::single(source.clone()), edges.clone())?;
                for (guard, tuple) in self.ranked_reach(first, &edges)?.0 {
                    out.push((guard, vec![source.clone(), tuple[0].clone()]));
                }
            }
            return Ok(Set(out));
        }
        let index = |elem: &Elem| nodes.iter().position(|node| node == elem).unwrap();
        let mut reach = vec![vec!["false".to_string(); n]; n];
        for (guard, tuple) in edges.0 {
            reach[index(&tuple[0])][index(&tuple[1])] = self.name_bool(guard);
        }
        for _ in 0..rounds {
            let mut longer = reach.clone();
            for (from, row) in longer.iter_mut().enumerate() {
                for (to, cell) in row.iter_mut().enumerate() {
                    let mut paths = vec![reach[from][to].clone()];
                    for via in 0..n {
                        if reach[from][via] != "false" && reach[via][to] != "false" {
                            paths.push(and([reach[from][via].clone(), reach[via][to].clone()]));
                        }
                    }
                    *cell = self.name_bool(or(paths));
                }
            }
            reach = longer;
        }
        let mut out = Vec::new();
        for (from, row) in reach.into_iter().enumerate() {
            for (to, guard) in row.into_iter().enumerate() {
                if guard != "false" {
                    out.push((guard, vec![nodes[from].clone(), nodes[to].clone()]));
                }
            }
        }
        Ok(Set(out))
    }

    /// A closure too large to build, as a relation of its own between the
    /// edges and the pairs from a node with an edge out to a node with an
    /// edge in. A condition is satisfiable for every relation in between,
    /// the closure among them, so an unsatisfiable one stays a proof; a step
    /// that keeps the edges is not checked against it (see `reads`).
    fn bounded_closure(&mut self, nodes: &[Elem], edges: Set) -> Set {
        let index = |elem: &Elem| nodes.iter().position(|node| node == elem).unwrap();
        let n = nodes.len();
        let mut out_of = vec![Vec::new(); n];
        let mut into = vec![Vec::new(); n];
        let mut direct = vec![vec!["false".to_string(); n]; n];
        for (guard, tuple) in edges.0 {
            let (from, to) = (index(&tuple[0]), index(&tuple[1]));
            let guard = self.name_bool(guard);
            out_of[from].push(guard.clone());
            into[to].push(guard.clone());
            direct[from][to] = or([std::mem::take(&mut direct[from][to]), guard]);
        }
        let out_of: Vec<String> = out_of.into_iter().map(|g| self.name_bool(or(g))).collect();
        let into: Vec<String> = into.into_iter().map(|g| self.name_bool(or(g))).collect();
        let id = self.fresh;
        self.fresh += 1;
        self.bounded += 1;
        let mut rows = Vec::new();
        for from in 0..n {
            if out_of[from] == "false" {
                continue;
            }
            for to in 0..n {
                if into[to] == "false" {
                    continue;
                }
                // A free choice between the bounds, with no fact: facts
                // are part of every condition.
                let free = self.decls.bool(format!("closure.{id}.{from}.{to}"));
                let pair = or([
                    direct[from][to].clone(),
                    and([free, out_of[from].clone(), into[to].clone()]),
                ]);
                rows.push((pair, vec![nodes[from].clone(), nodes[to].clone()]));
            }
        }
        Set(rows)
    }

    /// The number of rows of a set of atom tuples, as an auxiliary integer
    /// equal to `j` when exactly `j` rows are present (plan 0176). A sum of
    /// `ite` terms would leave difference logic; "at least j" is a
    /// sequential counter of Bool variables instead.
    fn count(&mut self, set: Set) -> R<String> {
        let mut set = set.normalize();
        if set.0.iter().any(|(_, tuple)| tuple.iter().any(has_pick)) && set.0.len() <= PICKED_ROWS {
            // A row counts where no row before it holds the same value.
            let rows = set.0.clone();
            for (at, (guard, tuple)) in set.0.iter_mut().enumerate() {
                let earlier = rows[..at]
                    .iter()
                    .map(|(other, before)| and([other.clone(), tuple_eq(tuple, before)]));
                *guard = and([guard.clone(), not(or(earlier))]);
            }
        } else if set
            .0
            .iter()
            .any(|(_, tuple)| tuple.iter().any(|elem| constant(elem).is_none()))
        {
            return Err("# of a set with integer terms".into());
        }
        let key = format!("{:?}", set.0);
        if let Some(found) = self.counts.get(&key) {
            return Ok(found.clone());
        }
        // Partial sums: each row adds one to the sum before it or keeps it.
        // `s_i - s_(i-1)` is 1 or 0, a difference constraint, where a sum of
        // `ite` terms is not.
        let id = self.counts.len();
        let mut sum = "0".to_string();
        for (row, (guard, _)) in set.0.iter().enumerate() {
            // Rows present or absent in every state keep the sum a literal,
            // which rusmt substitutes as a constant: `cap + #Handler - 1`
            // has two variables only while `#Handler` is a number.
            if let Ok(known) = sum.parse::<i64>() {
                match guard.as_str() {
                    "true" => {
                        sum = (known + 1).to_string();
                        continue;
                    }
                    "false" => continue,
                    _ => {}
                }
            }
            let next = self.decls.int(format!("count.{id}.{row}"), true);
            self.decls
                .facts
                .push(implies(guard.clone(), format!("(= {next} (+ {sum} 1))")));
            self.decls
                .facts
                .push(implies(not(guard.clone()), int_eq(&next, &sum)));
            sum = next;
        }
        let count = sum;
        self.counts.insert(key, count.clone());
        Ok(count)
    }

    /// The nodes reachable from `roots` by zero or more rows of `edges`
    /// (plan 0177): a set closed under the edges, each of whose members is
    /// a root or follows a member of lower rank. Closedness keeps every
    /// reachable node; the ranks, being integers that strictly decrease
    /// along the justifying edges, admit no other. `n^2` terms where
    /// squaring builds `n^3` per round.
    fn ranked_reach(&mut self, roots: Set, edges: &Set) -> R<Set> {
        let roots = roots.normalize();
        // The same roots and edges before and after a step (a rel) must be
        // one set: two rankings of it are equal only by induction on the
        // ranks, which clause learning does not find.
        let key = format!("reach {:?} {:?}", roots.0, edges.0);
        if let Some(found) = self.closures.get(&key) {
            return Ok(found.clone());
        }
        let reach = self.ranked_reach_uncached(roots, edges)?;
        self.closures.insert(key, reach.clone());
        Ok(reach)
    }

    fn ranked_reach_uncached(&mut self, roots: Set, edges: &Set) -> R<Set> {
        let mut nodes: Vec<Elem> = Vec::new();
        for (_, tuple) in roots.0.iter().chain(&edges.0) {
            for elem in tuple {
                if matches!(elem, Elem::Int(_)) {
                    return Err("a closure of a relation that is not between atoms".into());
                }
                if !nodes.contains(elem) {
                    nodes.push(elem.clone());
                }
            }
        }
        let id = self.fresh;
        self.fresh += 1;
        let inside: Vec<String> = (0..nodes.len())
            .map(|i| self.decls.bool(format!("reach.{id}.{i}")))
            .collect();
        let rank: Vec<String> = (0..nodes.len())
            .map(|i| self.decls.int(format!("rank.{id}.{i}"), false))
            .collect();
        let index = |elem: &Elem| nodes.iter().position(|node| node == elem).unwrap();
        let mut justified: Vec<Vec<String>> = vec![Vec::new(); nodes.len()];
        let mut reach = Reach {
            nodes: nodes.clone(),
            inside: inside.clone(),
            roots: Vec::new(),
            edges: Vec::new(),
        };
        for (guard, tuple) in &roots.0 {
            let at = index(&tuple[0]);
            reach.roots.push((guard.clone(), at));
            self.decls
                .facts
                .push(implies(guard.clone(), inside[at].clone()));
            justified[at].push(guard.clone());
        }
        for (guard, tuple) in &edges.0 {
            let guard = self.name_bool(guard.clone());
            let (from, to) = (index(&tuple[0]), index(&tuple[1]));
            reach.edges.push((guard.clone(), from, to));
            self.decls.facts.push(implies(
                and([inside[from].clone(), guard.clone()]),
                inside[to].clone(),
            ));
            justified[to].push(and([
                inside[from].clone(),
                guard,
                format!("(< {} {})", rank[from], rank[to]),
            ]));
        }
        for (at, reasons) in justified.into_iter().enumerate() {
            self.decls
                .facts
                .push(implies(inside[at].clone(), or(reasons)));
        }
        for other in self.reaches.clone() {
            self.least_lost(&reach, &other);
            self.least_lost(&other, &reach);
        }
        self.reaches.push(reach);
        Ok(Set(inside
            .into_iter()
            .zip(nodes)
            .map(|(guard, node)| (guard, vec![node]))
            .collect()))
    }

    /// A node of `least` outside `closed` has one whose justification
    /// left `closed` (plan 0177): the member of least rank among them is a
    /// lost root, or follows by an edge of `least` a member of both. Every
    /// model of the two reaches satisfies this, as `least` is justified by
    /// strictly increasing ranks; stating it spares the solver the
    /// induction on the ranks that shows two reaches of one chain equal.
    fn least_lost(&mut self, least: &Reach, closed: &Reach) {
        let in_closed: Vec<String> = least
            .nodes
            .iter()
            .map(|node| {
                closed
                    .nodes
                    .iter()
                    .position(|other| other == node)
                    .map_or_else(|| "false".to_string(), |at| closed.inside[at].clone())
            })
            .collect();
        let lost: Vec<String> = (0..least.nodes.len())
            .map(|at| {
                let term = and([least.inside[at].clone(), not(in_closed[at].clone())]);
                self.name_bool(term)
            })
            .collect();
        // `closed` holds its roots and is closed under its edges, so the
        // root or edge that left it is not one of its own.
        let position = |node: &Elem| closed.nodes.iter().position(|other| other == node);
        let mut closed_roots: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (guard, at) in &closed.roots {
            closed_roots.entry(*at).or_default().push(guard.clone());
        }
        let mut closed_edges: BTreeMap<(usize, usize), Vec<String>> = BTreeMap::new();
        for (guard, from, to) in &closed.edges {
            closed_edges
                .entry((*from, *to))
                .or_default()
                .push(guard.clone());
        }
        let mut boundary = Vec::new();
        for (guard, at) in &least.roots {
            let own = position(&least.nodes[*at])
                .and_then(|c| closed_roots.get(&c))
                .map_or_else(|| "false".to_string(), |guards| or(guards.clone()));
            boundary.push(and([guard.clone(), not(own), lost[*at].clone()]));
        }
        for (guard, from, to) in &least.edges {
            let own = position(&least.nodes[*from])
                .zip(position(&least.nodes[*to]))
                .and_then(|pair| closed_edges.get(&pair))
                .map_or_else(|| "false".to_string(), |guards| or(guards.clone()));
            boundary.push(and([
                guard.clone(),
                not(own),
                least.inside[*from].clone(),
                in_closed[*from].clone(),
                lost[*to].clone(),
            ]));
        }
        self.decls.facts.push(implies(or(lost), or(boundary)));
    }

    /// Whether a closure of these edges is past the squared matrix.
    fn large(edges: &Set) -> bool {
        let mut nodes: Vec<&Elem> = Vec::new();
        for (_, tuple) in &edges.0 {
            for elem in tuple {
                if !nodes.contains(&elem) {
                    nodes.push(elem);
                }
            }
        }
        nodes.len() > SQUARED_NODES
    }

    /// The least (or greatest) integer of a set of literal integers, as a
    /// set of at most one (plan 0177).
    fn extremum(&mut self, set: Set, greatest: bool) -> R<Set> {
        let set = set.normalize();
        let mut values = Vec::new();
        for (guard, tuple) in &set.0 {
            let [elem] = tuple.as_slice() else {
                return Err("an extremum of tuples".into());
            };
            let value = constant(elem).ok_or("an extremum of integer terms")?;
            values.push((value, guard.clone(), elem.clone()));
        }
        values.sort_by_key(|(value, _, _)| *value);
        if greatest {
            values.reverse();
        }
        let mut out = Vec::new();
        let mut earlier = "false".to_string();
        for (_, guard, elem) in values {
            out.push((and([guard.clone(), not(earlier.clone())]), vec![elem]));
            earlier = self.name_bool(or([earlier, guard]));
        }
        Ok(Set(out))
    }

    /// A state with fresh variables; rels come from `shared` when given.
    pub fn state(&mut self, prefix: &str, shared: Option<&State>) -> R<State> {
        let mut relations = BTreeMap::new();
        for relation in &self.model.relations {
            let set = match shared {
                Some(state) if !relation.var => state.relations[&relation.name].clone(),
                _ => declared(
                    &self.universe,
                    &mut self.decls,
                    if relation.var { prefix } else { "rel" },
                    &relation.name,
                    &relation.shape,
                )?,
            };
            relations.insert(relation.name.clone(), set);
        }
        Ok(State { relations })
    }

    fn expr(&mut self, expr: &Expr, env: &Env<'_>) -> R<Set> {
        Ok(match expr {
            Expr::Name(name) => {
                if let Some(elem) = env.bound.get(name) {
                    Set::single(elem.clone())
                } else if let Some(set) = env.state.relations.get(name) {
                    set.clone()
                } else if let Some(values) = self.universe.key_values(name) {
                    Set(values
                        .into_iter()
                        .map(|(_, value)| ("true".into(), vec![value]))
                        .collect())
                } else if self.universe.atom(name) {
                    Set::single(Elem::Atom(name.clone()))
                } else {
                    return Err(format!("the name {name}"));
                }
            }
            Expr::None => Set::default(),
            Expr::Literal(value) => Set::single(Elem::Int(int_literal(*value))),
            Expr::If(cond, then, other) => {
                let cond = self.formula(cond, env)?;
                let mut out = Vec::new();
                for (guard, tuple) in self.under(&cond, |this| this.expr(then, env))?.0 {
                    out.push((and([cond.clone(), guard]), tuple));
                }
                for (guard, tuple) in self
                    .under(&not(cond.clone()), |this| this.expr(other, env))?
                    .0
                {
                    out.push((and([not(cond.clone()), guard]), tuple));
                }
                Set(out).normalize()
            }
            Expr::Arith(op @ (Arith::Div | Arith::Mod), a, b) => {
                let set = self.expr(a, env)?;
                let (present, value) = self.scalar(&set)?;
                let Some(divisor) = self.model.divisor(b) else {
                    // A const that each config fixes, free without one.
                    let (divisor_present, divisor) = {
                        let set = self.expr(b, env)?;
                        self.scalar(&set)?
                    };
                    let (quotient, rest) = self.quotient_by(&value, &divisor);
                    let value = match op {
                        Arith::Div => quotient,
                        _ => rest,
                    };
                    return Ok(Set(vec![(
                        and([present, divisor_present]),
                        vec![Elem::Int(value)],
                    )]));
                };
                let quotient = self.quotient(&value, divisor);
                let value = match op {
                    Arith::Div => quotient,
                    _ => format!("(- {value} (* {divisor} {quotient}))"),
                };
                Set(vec![(present, vec![Elem::Int(value)])])
            }
            Expr::Arith(op, a, b) => {
                let (pa, va) = {
                    let set = self.expr(a, env)?;
                    self.scalar(&set)?
                };
                let (pb, vb) = {
                    let set = self.expr(b, env)?;
                    self.scalar(&set)?
                };
                // A factor that a fact or config fixes is its literal, so
                // that `size * size` stays linear.
                let fixed =
                    |expr: &Expr, term: String| self.model.divisor(expr).map_or(term, int_literal);
                let value = match op {
                    Arith::Add => format!("(+ {va} {vb})"),
                    Arith::Sub => format!("(- {va} {vb})"),
                    Arith::Mul => {
                        let (va, vb) = (fixed(a, va), fixed(b, vb));
                        let literal = |term: &str| constant(&Elem::Int(term.to_owned())).is_some();
                        if literal(&va) || literal(&vb) {
                            format!("(* {va} {vb})")
                        } else {
                            self.product(&va, &vb)
                        }
                    }
                    Arith::Div | Arith::Mod => unreachable!("matched above"),
                };
                Set(vec![(and([pa, pb]), vec![Elem::Int(value)])])
            }
            Expr::Binary(SetOp::Join, a, b) if matches!(b.as_ref(), Expr::Closure(_)) => {
                // `S.closure(r)` reaches from `S.r` without the whole closure.
                let Expr::Closure(edges) = b.as_ref() else {
                    unreachable!()
                };
                let a = self.expr(a, env)?;
                let edges = self.expr(edges, env)?.normalize();
                if Self::large(&edges) {
                    let first = self.binary(SetOp::Join, a, edges.clone())?;
                    self.ranked_reach(first, &edges)?
                } else {
                    let closure = self.closure(edges)?;
                    self.binary(SetOp::Join, a, closure)?
                }
            }
            Expr::Binary(op, a, b) => {
                let a = self.expr(a, env)?;
                let b = self.expr(b, env)?;
                self.binary(*op, a, b)?
            }
            Expr::Select(var, sort, bound, pred) => {
                let domain = self
                    .binder(sort, bound.as_deref(), env)
                    .ok_or_else(|| format!("select over {sort}"))??;
                let mut out = Vec::new();
                for (within, elem) in domain {
                    let mut inner = env.clone();
                    inner.bound.insert(var.clone(), elem.clone());
                    let holds = self.under(&within, |this| this.formula(pred, &inner))?;
                    out.push((and([within, holds]), vec![elem]));
                }
                Set(out)
            }
            Expr::Sum(var, _, domain, body) => {
                // Each element of the domain adds its value once: a domain
                // of literal elements, normalized, holds each in one row.
                let domain = self.expr(domain, env)?.normalize();
                let mut terms = Vec::new();
                let mut defined = Vec::new();
                for (guard, tuple) in &domain.0 {
                    let [elem] = tuple.as_slice() else {
                        return Err("a sum over tuples".into());
                    };
                    if constant(elem).is_none() {
                        return Err("a sum over a domain of terms".into());
                    }
                    let mut inner = env.clone();
                    inner.bound.insert(var.clone(), elem.clone());
                    let set = self.under(guard, |this| this.expr(body, &inner))?;
                    let (present, value) = self.scalar(&set)?;
                    // The reference reports a missing value as an error;
                    // here the sum is then absent.
                    defined.push(implies(guard.clone(), present));
                    terms.push(format!("(ite {guard} {value} 0)"));
                }
                let total = match terms.len() {
                    0 => "0".to_owned(),
                    1 => terms.pop().unwrap_or_default(),
                    _ => format!("(+ {})", terms.join(" ")),
                };
                Set(vec![(and(defined), vec![Elem::Int(total)])])
            }
            Expr::Fold(fold) if fold.carries_rows().is_some() => {
                return Err("a fold that carries a relation or a set".into());
            }
            Expr::Fold(fold) => {
                // Each element in order binds the accumulator the one before
                // it gave (#386): over the elements of each row of the
                // sequence, or of a range whose ends a fact or config fixes.
                let runs = match fold.ends(self.model) {
                    Some((low, high)) => {
                        let (Some(low), Some(high)) =
                            (self.model.divisor(low), self.model.divisor(high))
                        else {
                            return Err("a fold over a range whose ends vary".into());
                        };
                        if high - low >= RANGE_ELEMENTS {
                            return Err("a fold over a range of too many integers".into());
                        }
                        vec![(
                            "true".to_owned(),
                            (low..=high)
                                .map(|value| Elem::Int(int_literal(value)))
                                .collect(),
                        )]
                    }
                    None => self.sequences(&fold.domain, env)?,
                };
                let init = self.expr(&fold.init, env)?;
                let mut out = Vec::new();
                for (guard, items) in runs {
                    let acc = self.under(&guard, |this| {
                        // Every step's integers hold only in its own run, so
                        // the runs of absent sequences constrain nothing.
                        let mut acc = Set(init
                            .0
                            .iter()
                            .map(|(row, tuple)| (and([guard.clone(), row.clone()]), tuple.clone()))
                            .collect());
                        for item in items.iter().cloned() {
                            let options = picked(item);
                            // The body runs once per value the accumulator
                            // may have, so a branch's integers stay terms of
                            // the ones before; past a few values they are
                            // named instead.
                            if acc.0.len() > FOLD_ROWS {
                                let (present, value) = this.single(&acc)?;
                                acc = Set(vec![(present, vec![value])]);
                            }
                            let mut next = Vec::new();
                            for (row, tuple) in std::mem::take(&mut acc.0) {
                                let [value] = <[Elem; 1]>::try_from(tuple)
                                    .map_err(|_| "a fold of tuples".to_owned())?;
                                for (chosen, item) in &options {
                                    let row = and([row.clone(), chosen.clone()]);
                                    let mut inner = env.clone();
                                    inner.bound.insert(fold.element.clone(), item.clone());
                                    inner.bound.insert(fold.accumulator.clone(), value.clone());
                                    let body =
                                        this.under(&row, |this| this.expr(&fold.body, &inner))?;
                                    for (guard, tuple) in body.0 {
                                        next.push((and([row.clone(), guard]), tuple));
                                    }
                                }
                            }
                            acc = Set(next).normalize();
                        }
                        Ok(acc)
                    })?;
                    out.extend(
                        acc.0
                            .into_iter()
                            .map(|(row, tuple)| (and([guard.clone(), row]), tuple)),
                    );
                }
                // One value per sequence: as one element, an assignment of
                // it needs no comparison of every pair of rows.
                match self.single(&Set(out.clone())) {
                    Ok((present, value)) if out.len() > 1 => Set(vec![(present, vec![value])]),
                    _ => Set(out),
                }
            }
            Expr::Map(var, _, domain, body) => {
                // A row `k -> v` for each key of the domain and each value
                // of the body under it (#318).
                let domain = self.expr(domain, env)?;
                let mut out = Vec::new();
                for (guard, tuple) in &domain.0 {
                    let [key] = tuple.as_slice() else {
                        return Err("a map over tuples".into());
                    };
                    let mut inner = env.clone();
                    inner.bound.insert(var.clone(), key.clone());
                    for (value_guard, value) in self.under(guard, |this| this.expr(body, &inner))?.0
                    {
                        let mut row = vec![key.clone()];
                        row.extend(value);
                        out.push((and([guard.clone(), value_guard]), row));
                    }
                }
                Set(out)
            }
            Expr::Closure(edges) => {
                let edges = self.expr(edges, env)?;
                self.closure(edges)?
            }
            Expr::ReachableFrom(roots, edges) => {
                let roots = self.expr(roots, env)?;
                let edges = self.expr(edges, env)?.normalize();
                if Self::large(&edges) {
                    return self.ranked_reach(roots, &edges);
                }
                let closure = self.closure(edges)?;
                let reached = self.binary(SetOp::Join, roots.clone(), closure)?;
                self.binary(SetOp::Union, roots, reached)?
            }
            Expr::Count(e) => {
                let set = self.expr(e, env)?;
                Set::single(Elem::Int(self.count(set)?))
            }
            Expr::Choose(sort, nonempty, set) => {
                // The reference semantics reports choosing from an empty set
                // as an evaluation error; read as an empty value, the
                // encoding would let such a step pass (plan 0177).
                let set = self.expr(set, env)?;
                // A row present in every state, as of `-2..1`, also shows
                // the set nonempty. Otherwise an empty set is a fault, which
                // a condition answers as a CTI rather than an empty value
                // (#320).
                if !*nonempty && !set.0.iter().any(|(guard, _)| guard == "true") {
                    self.faults.push(not(set.some()));
                }
                if is_int(sort) {
                    return self.extremum(set, false);
                }
                let atoms = self
                    .universe
                    .atoms
                    .get(sort)
                    .ok_or_else(|| format!("a choose of {sort}"))?
                    .clone();
                // The first atom in declaration order that the set holds.
                let mut out = Vec::new();
                let mut earlier = "false".to_string();
                for atom in atoms {
                    let elem = Elem::Atom(atom);
                    let member = set.member(std::slice::from_ref(&elem));
                    out.push((and([member.clone(), not(earlier.clone())]), vec![elem]));
                    earlier = self.name_bool(or([earlier, member]));
                }
                Set(out)
            }
            Expr::Extremum(which, e) => {
                let set = self.expr(e, env)?;
                self.extremum(set, matches!(which, idealis_model::Extremum::Max))?
            }
            Expr::Range(lo, hi) => {
                // Only a range of literal bounds is a finite set here; a
                // membership in any range is a pair of comparisons.
                match (constant_expr(lo), constant_expr(hi)) {
                    (Some(lo), Some(hi)) if hi - lo < RANGE_ELEMENTS => Set((lo..=hi)
                        .map(|value| ("true".into(), vec![Elem::Int(int_literal(value))]))
                        .collect()),
                    _ => return Err("a range outside a membership".into()),
                }
            }
            Expr::Record(name, fields) => {
                // One row per combination of the fields' rows.
                let mut out: Vec<(String, Vec<Elem>)> = vec![("true".into(), Vec::new())];
                for field in fields {
                    let set = self.expr(field, env)?.normalize();
                    let mut next = Vec::new();
                    for (guard, elems) in &out {
                        for (field_guard, tuple) in &set.0 {
                            let [elem] = tuple.as_slice() else {
                                return Err("a record field of tuples".into());
                            };
                            let mut elems = elems.clone();
                            elems.push(elem.clone());
                            next.push((and([guard.clone(), field_guard.clone()]), elems));
                        }
                    }
                    out = next;
                }
                Set(out
                    .into_iter()
                    .map(|(guard, elems)| (guard, vec![Elem::Record(name.clone(), elems)]))
                    .collect())
            }
            Expr::Variant(tag, payload) => match payload {
                None => Set::single(Elem::Variant(tag.clone(), Vec::new())),
                Some(payload) => {
                    let set = self.expr(payload, env)?;
                    let mut out = Vec::new();
                    for (guard, tuple) in set.0 {
                        let [elem] = <[Elem; 1]>::try_from(tuple)
                            .map_err(|_| "a payload of tuples".to_string())?;
                        out.push((guard, vec![Elem::Variant(tag.clone(), vec![elem])]));
                    }
                    Set(out)
                }
            },
            Expr::Payload(value, tag) => {
                // The payload of the values with the tag; none for others.
                let set = self.expr(value, env)?.expanded();
                let mut out = Vec::new();
                for (guard, mut tuple) in set.0 {
                    match tuple.pop() {
                        Some(Elem::Variant(actual, mut payload)) => {
                            if actual == *tag
                                && let Some(value) = payload.pop()
                            {
                                tuple.push(value);
                                out.push((guard, tuple));
                            }
                        }
                        _ => return Err(format!("the payload {tag} of a non-variant")),
                    }
                }
                Set(out)
            }
            Expr::Sequence(_, items) => {
                let mut out: Vec<(String, Vec<Elem>)> = vec![("true".into(), Vec::new())];
                for item in items {
                    let set = self.expr(item, env)?;
                    out = extend(&out, &set)?;
                }
                Set(out
                    .into_iter()
                    .map(|(guard, items)| (guard, vec![Elem::Sequence(items)]))
                    .collect())
            }
            Expr::Append(seq, item) => {
                let rows = self.sequences(seq, env)?;
                let item = self.expr(item, env)?;
                Set(extend(&rows, &item)?
                    .into_iter()
                    .map(|(guard, items)| (guard, vec![Elem::Sequence(items)]))
                    .collect())
            }
            Expr::Tail(seq) => Set(self
                .sequences(seq, env)?
                .into_iter()
                .map(|(guard, items)| {
                    (
                        guard,
                        vec![Elem::Sequence(items.into_iter().skip(1).collect())],
                    )
                })
                .collect()),
            Expr::Elements(seq) => Set(self
                .sequences(seq, env)?
                .into_iter()
                .flat_map(|(guard, items)| {
                    items
                        .into_iter()
                        .map(move |item| (guard.clone(), vec![item]))
                })
                .collect()),
            Expr::Length(seq) => Set(self
                .sequences(seq, env)?
                .into_iter()
                .map(|(guard, items)| (guard, vec![Elem::Int(items.len().to_string())]))
                .collect()),
            Expr::Index(seq, index) => {
                let (present, index) = {
                    let set = self.expr(index, env)?;
                    self.scalar(&set)?
                };
                let mut out = Vec::new();
                for (guard, items) in self.sequences(seq, env)? {
                    for (position, item) in items.into_iter().enumerate() {
                        let at = int_eq(&index, &position.to_string());
                        for (chosen, item) in picked(item) {
                            let guard = and([guard.clone(), present.clone(), at.clone(), chosen]);
                            out.push((guard, vec![item]));
                        }
                    }
                }
                Set(out)
            }
            Expr::Take(seq, count) => {
                let (present, count) = {
                    let set = self.expr(count, env)?;
                    self.scalar(&set)?
                };
                let mut out = Vec::new();
                for (guard, items) in self.sequences(seq, env)? {
                    // The count clamped to 0..=len.
                    let n = items.len();
                    for kept in 0..=n {
                        let exactly = if n == 0 {
                            "true".to_string()
                        } else if kept == 0 {
                            format!("(<= {count} 0)")
                        } else if kept == n {
                            format!("(>= {count} {n})")
                        } else {
                            int_eq(&count, &kept.to_string())
                        };
                        out.push((
                            and([guard.clone(), present.clone(), exactly]),
                            vec![Elem::Sequence(items[..kept].to_vec())],
                        ));
                    }
                }
                Set(out)
            }
            Expr::RemoveAt(seq, index) => {
                let (present, index) = {
                    let set = self.expr(index, env)?;
                    self.scalar(&set)?
                };
                let mut out = Vec::new();
                for (guard, items) in self.sequences(seq, env)? {
                    let mut hits = Vec::new();
                    for position in 0..items.len() {
                        let at = int_eq(&index, &position.to_string());
                        hits.push(at.clone());
                        let mut kept = items.clone();
                        kept.remove(position);
                        out.push((
                            and([guard.clone(), present.clone(), at]),
                            vec![Elem::Sequence(kept)],
                        ));
                    }
                    out.push((
                        and([guard.clone(), present.clone(), not(or(hits))]),
                        vec![Elem::Sequence(items)],
                    ));
                }
                Set(out)
            }
            Expr::RemoveAll(seq, excluded) => {
                let excluded = self.expr(excluded, env)?;
                let mut out = Vec::new();
                for (guard, items) in self.sequences(seq, env)? {
                    if items.len() > 10 {
                        return Err("removeAll over more than 10 elements".into());
                    }
                    // Each element kept or removed as the set holds it.
                    let members: Vec<String> = items
                        .iter()
                        .map(|item| excluded.member(std::slice::from_ref(item)))
                        .collect();
                    for mask in 0..(1u32 << items.len()) {
                        let mut parts = vec![guard.clone()];
                        let mut kept = Vec::new();
                        for (position, item) in items.iter().enumerate() {
                            if mask >> position & 1 == 1 {
                                parts.push(not(members[position].clone()));
                                kept.push(item.clone());
                            } else {
                                parts.push(members[position].clone());
                            }
                        }
                        out.push((and(parts), vec![Elem::Sequence(kept)]));
                    }
                }
                Set(out)
            }
            Expr::Field(receiver, field) => {
                let set = self.expr(receiver, env)?.expanded();
                let mut out = Vec::new();
                for (guard, mut tuple) in set.0 {
                    let Some(Elem::Record(name, fields)) = tuple.pop() else {
                        return Err(format!("the field {field} of a non-record"));
                    };
                    let index = self
                        .model
                        .record(&name)
                        .and_then(|record| record.field_index(field))
                        .ok_or_else(|| format!("the field {field} of {name}"))?;
                    tuple.push(fields[index].clone());
                    out.push((guard, tuple));
                }
                Set(out)
            }
            Expr::Keys(e) => {
                let set = self.expr(e, env)?;
                Set(set
                    .0
                    .into_iter()
                    .map(|(guard, tuple)| (guard, tuple[..1].to_vec()))
                    .collect())
                .normalize()
            }
            other => return Err(format!("the expression {}", variant_name(other))),
        })
    }

    fn binary(&mut self, op: SetOp, a: Set, b: Set) -> R<Set> {
        Ok(match op {
            SetOp::Union | SetOp::SetUnion => {
                let mut out = a.0;
                out.extend(b.0);
                Set(out).normalize()
            }
            SetOp::Difference | SetOp::SetDifference => Set(a
                .0
                .iter()
                .map(|(guard, tuple)| (and([guard.clone(), not(b.member(tuple))]), tuple.clone()))
                .collect()),
            SetOp::Intersection => Set(a
                .0
                .iter()
                .map(|(guard, tuple)| (and([guard.clone(), b.member(tuple)]), tuple.clone()))
                .collect()),
            SetOp::Product => {
                let mut out = Vec::new();
                for (ga, ta) in &a.0 {
                    for (gb, tb) in &b.0 {
                        let mut tuple = ta.clone();
                        tuple.extend(tb.iter().cloned());
                        out.push((and([ga.clone(), gb.clone()]), tuple));
                    }
                }
                Set(out).normalize()
            }
            SetOp::Join => {
                let mut out = Vec::new();
                for (ga, ta) in &a.0 {
                    for (gb, tb) in &b.0 {
                        let (Some(last), Some(first)) = (ta.last(), tb.first()) else {
                            continue;
                        };
                        let mut tuple = ta[..ta.len() - 1].to_vec();
                        tuple.extend(tb[1..].iter().cloned());
                        if tuple.is_empty() {
                            return Err("a join to an empty tuple".into());
                        }
                        out.push((and([ga.clone(), gb.clone(), elem_eq(last, first)]), tuple));
                    }
                }
                Set(out).normalize()
            }
            SetOp::Override => {
                // a ++ b: the rows of b, and those of a whose key b lacks.
                let keys = Set(b
                    .0
                    .iter()
                    .map(|(guard, tuple)| (guard.clone(), tuple[..1].to_vec()))
                    .collect());
                let mut out: Vec<_> =
                    a.0.iter()
                        .map(|(guard, tuple)| {
                            (
                                and([guard.clone(), not(keys.member(&tuple[..1]))]),
                                tuple.clone(),
                            )
                        })
                        .collect();
                out.extend(b.0);
                Set(out).normalize()
            }
            SetOp::WithoutKeys => Set(a
                .0
                .iter()
                .map(|(guard, tuple)| {
                    (
                        and([guard.clone(), not(b.member(&tuple[..1]))]),
                        tuple.clone(),
                    )
                })
                .collect()),
            other => return Err(format!("the set operator {other:?}")),
        })
    }

    fn formula(&mut self, formula: &Formula, env: &Env<'_>) -> R<String> {
        Ok(match formula {
            Formula::Compare(op @ (Compare::In | Compare::NotIn), a, b)
                if matches!(b, Expr::Range(..)) =>
            {
                // `a in lo..hi`: every integer of `a` is within the bounds.
                // A range is a set of integers, outside the encoding; as the
                // right side of a membership it is two comparisons (plan 0177).
                let Expr::Range(lo, hi) = b else {
                    unreachable!()
                };
                let (lo_present, lo) = {
                    let set = self.expr(lo, env)?;
                    self.scalar(&set)?
                };
                let (hi_present, hi) = {
                    let set = self.expr(hi, env)?;
                    self.scalar(&set)?
                };
                let a = self.expr(a, env)?.expanded();
                let mut inside = Vec::new();
                for (guard, tuple) in &a.0 {
                    let [Elem::Int(value)] = tuple.as_slice() else {
                        return Err("a membership of non-integers in a range".into());
                    };
                    inside.push(implies(
                        guard.clone(),
                        and([
                            lo_present.clone(),
                            hi_present.clone(),
                            format!("(<= {lo} {value})"),
                            format!("(<= {value} {hi})"),
                        ]),
                    ));
                }
                let inside = and(inside);
                if *op == Compare::In {
                    inside
                } else {
                    not(inside)
                }
            }
            Formula::Compare(op, a, b) => {
                let a = self.expr(a, env)?;
                let b = self.expr(b, env)?;
                match op {
                    Compare::In => a.subset(&b),
                    Compare::NotIn => not(a.subset(&b)),
                    Compare::Equal => and([a.subset(&b), b.subset(&a)]),
                    Compare::NotEqual => not(and([a.subset(&b), b.subset(&a)])),
                }
            }
            Formula::Ints(op, a, b) => {
                let (pa, va) = self.int(a, env)?;
                let (pb, vb) = self.int(b, env)?;
                let relation = match op {
                    IntCompare::Less => format!("(< {va} {vb})"),
                    IntCompare::LessEqual => format!("(<= {va} {vb})"),
                    IntCompare::Greater => format!("(> {va} {vb})"),
                    IntCompare::GreaterEqual => format!("(>= {va} {vb})"),
                    IntCompare::Equal => int_eq(&va, &vb),
                    IntCompare::NotEqual => not(int_eq(&va, &vb)),
                };
                and([pa, pb, relation])
            }
            Formula::Mult(mult, e) => {
                let set = self.expr(e, env)?;
                self.mult(&set, *mult)
            }
            Formula::Empty(e) => not(self.expr(e, env)?.some()),
            Formula::Not(inner) => not(self.formula(inner, env)?),
            // Each part is evaluated only after the ones before it hold, the
            // right side of `or` only after the left fails, and of
            // `implies` only after the left holds, as in the reference.
            Formula::And(parts) => {
                let mut out = Vec::new();
                for part in parts {
                    let before = and(out.clone());
                    out.push(self.under(&before, |this| this.formula(part, env))?);
                }
                and(out)
            }
            Formula::Or(a, b) => {
                let a = self.formula(a, env)?;
                let b = self.under(&not(a.clone()), |this| this.formula(b, env))?;
                or([a, b])
            }
            Formula::Implies(a, b) => {
                let a = self.formula(a, env)?;
                let b = self.under(&a, |this| this.formula(b, env))?;
                implies(a, b)
            }
            Formula::Quantified(quantifier, var, sort, Some(bound), body) if is_int(sort) => {
                // Over a set of literal integers, such as a set of integers
                // within the scope, one instance per element (plan 0177).
                let set = self.expr(bound, env)?.normalize();
                let mut parts = Vec::new();
                for (guard, tuple) in &set.0 {
                    let [elem] = tuple.as_slice() else {
                        return Err(format!("a quantifier over {sort}"));
                    };
                    if constant(elem).is_none() {
                        return Err(format!("a quantifier over {sort} terms"));
                    }
                    let mut inner = env.clone();
                    inner.bound.insert(var.clone(), elem.clone());
                    let body = self.under(guard, |this| this.formula(body, &inner))?;
                    parts.push(match quantifier {
                        Quantifier::All => implies(guard.clone(), body),
                        Quantifier::Some => and([guard.clone(), body]),
                    });
                }
                match quantifier {
                    Quantifier::All => and(parts),
                    Quantifier::Some => or(parts),
                }
            }
            Formula::Quantified(quantifier, var, sort, None, body) if is_int(sort) => {
                // Like the reference evaluator, over the values of `scope
                // Int`, the nonnegative ones for `Nat` (plan 0177). Bounding
                // by a sequence's length would differ where the body holds
                // past the end, such as `all i: Nat | i < 2`.
                let (low, high) = self
                    .universe
                    .ints
                    .ok_or_else(|| format!("a quantifier over {sort} without scope Int"))?;
                let low = if sort == idealis_model::NAT {
                    low.max(0)
                } else {
                    low
                };
                let mut parts = Vec::new();
                for value in low..=high {
                    let mut inner = env.clone();
                    inner
                        .bound
                        .insert(var.clone(), Elem::Int(int_literal(value)));
                    parts.push(self.formula(body, &inner)?);
                }
                match quantifier {
                    Quantifier::All => and(parts),
                    Quantifier::Some => or(parts),
                }
            }
            Formula::Quantified(quantifier, var, sort, bound, body) => {
                let domain = self
                    .binder(sort, bound.as_deref(), env)
                    .ok_or_else(|| format!("a quantifier over {sort}"))??;
                let mut parts = Vec::new();
                for (within, elem) in domain {
                    let mut inner = env.clone();
                    inner.bound.insert(var.clone(), elem.clone());
                    let body = self.under(&within, |this| this.formula(body, &inner))?;
                    parts.push(match quantifier {
                        Quantifier::All => implies(within, body),
                        Quantifier::Some => and([within, body]),
                    });
                }
                match quantifier {
                    Quantifier::All => and(parts),
                    Quantifier::Some => or(parts),
                }
            }
            Formula::HasTag(value, tag) => {
                // Some value with the tag, as the reference reads `is`.
                let set = self.expr(value, env)?.expanded();
                let mut parts = Vec::new();
                for (guard, tuple) in &set.0 {
                    match tuple.last() {
                        Some(Elem::Variant(actual, _)) => {
                            if actual == tag {
                                parts.push(guard.clone());
                            }
                        }
                        _ => return Err(format!("is({tag}) of a non-variant")),
                    }
                }
                or(parts)
            }
            Formula::BesideConnective(..) => unreachable!("removed by type checking"),
        })
    }

    fn int(&mut self, int: &Int, env: &Env<'_>) -> R<(String, String)> {
        match int {
            Int::Literal(value) => Ok(("true".into(), int_literal(*value))),
            Int::Value(expr) | Int::LocatedValue(expr, _) => {
                let set = self.expr(expr, env)?;
                self.scalar(&set)
            }
            Int::Count(expr) => {
                let set = self.expr(expr, env)?;
                Ok(("true".into(), self.count(set)?))
            }
        }
    }

    /// What a quantifier or `select` over `sort` binds, each element with
    /// the condition that it is in the domain: the atoms of a finite sort,
    /// the rows of the bounding set of a record sort, or every value of a
    /// record sort of finitely many values. `None` for other sorts.
    fn binder(
        &mut self,
        sort: &str,
        bound: Option<&Expr>,
        env: &Env<'_>,
    ) -> Option<R<Vec<(String, Elem)>>> {
        let bound = match bound.map(|bound| self.expr(bound, env)) {
            Some(Ok(set)) => Some(set),
            Some(Err(reason)) => return Some(Err(reason)),
            None => None,
        };
        if let Some(atoms) = self.universe.atoms.get(sort) {
            return Some(Ok(atoms
                .iter()
                .map(|atom| {
                    let elem = Elem::Atom(atom.clone());
                    let within = bound
                        .as_ref()
                        .map_or("true".into(), |set| set.member(std::slice::from_ref(&elem)));
                    (within, elem)
                })
                .collect()));
        }
        if !self.universe.records.contains_key(sort) {
            return None;
        }
        match bound {
            Some(set) => Some(
                set.0
                    .into_iter()
                    .map(|(guard, tuple)| match <[Elem; 1]>::try_from(tuple) {
                        Ok([elem]) => Ok((guard, elem)),
                        Err(_) => Err(format!("a quantifier over {sort} tuples")),
                    })
                    .collect(),
            ),
            None => self.universe.key_values(sort).map(|values| {
                Ok(values
                    .into_iter()
                    .map(|(_, value)| ("true".to_owned(), value))
                    .collect())
            }),
        }
    }

    pub fn holds(&mut self, formula: &Formula, state: &State) -> R<String> {
        let env = Env {
            state,
            bound: BTreeMap::new(),
        };
        self.formula(formula, &env)
    }

    /// The declared multiplicities of every relation in `state`.
    pub fn multiplicities(&mut self, state: &State) -> String {
        let mut parts = Vec::new();
        for relation in &self.model.relations {
            let set = state.relations[&relation.name].clone();
            match &relation.shape {
                Shape::Unary { mult, .. } => parts.push(self.mult(&set, *mult)),
                Shape::Binary { from, mult, .. } => {
                    let keys = self.universe.key_values(from).unwrap_or_default();
                    for (_, key) in keys {
                        let row = Set(set
                            .0
                            .iter()
                            .filter(|(_, tuple)| tuple[0] == key)
                            .map(|(guard, tuple)| (guard.clone(), tuple[1..].to_vec()))
                            .collect());
                        parts.push(self.mult(&row, *mult));
                    }
                }
            }
        }
        // Every present value keeps its data's refinements (plan 0177).
        for relation in &self.model.relations {
            for (guard, tuple) in &state.relations[&relation.name].0 {
                for elem in tuple {
                    let holds = self.refined(elem);
                    if holds != "true" {
                        parts.push(implies(guard.clone(), holds));
                    }
                }
            }
        }
        and(parts)
    }

    /// The rows of a sequence expression, by their elements.
    fn sequences(&mut self, seq: &Expr, env: &Env<'_>) -> R<Vec<(String, Vec<Elem>)>> {
        let set = self.expr(seq, env)?.expanded();
        set.0
            .into_iter()
            .map(|(guard, tuple)| match <[Elem; 1]>::try_from(tuple) {
                Ok([Elem::Sequence(items)]) => Ok((guard, items)),
                _ => Err("a sequence operation on a non-sequence".to_string()),
            })
            .collect()
    }

    /// The refinements of the records in `elem` hold.
    fn refined(&self, elem: &Elem) -> String {
        let (name, fields) = match elem {
            Elem::Record(name, fields) => (name, fields),
            Elem::Variant(_, payload) | Elem::Sequence(payload) => {
                return and(payload.iter().map(|value| self.refined(value)));
            }
            Elem::Pick(..) => {
                return and(picked(elem.clone())
                    .into_iter()
                    .map(|(chosen, value)| implies(chosen, self.refined(&value))));
            }
            _ => return "true".into(),
        };
        let record = self.model.record(name).expect("a declared record");
        let operand = |operand: &idealis_model::RefinementOperand| -> String {
            match operand {
                idealis_model::RefinementOperand::Literal(value) => int_literal(*value),
                idealis_model::RefinementOperand::Field(path) => {
                    let mut at = elem;
                    for part in path {
                        let Elem::Record(name, fields) = at else {
                            unreachable!("a typed refinement path")
                        };
                        let index = self
                            .model
                            .record(name)
                            .and_then(|record| record.field_index(part))
                            .expect("a typed refinement path");
                        at = &fields[index];
                    }
                    let Elem::Int(term) = at else {
                        unreachable!("a numeric refinement operand")
                    };
                    term.clone()
                }
            }
        };
        let mut parts: Vec<String> = fields.iter().map(|field| self.refined(field)).collect();
        for clause in &record.refinements {
            let (a, b) = (operand(&clause.left), operand(&clause.right));
            parts.push(match clause.op {
                IntCompare::Less => format!("(< {a} {b})"),
                IntCompare::LessEqual => format!("(<= {a} {b})"),
                IntCompare::Greater => format!("(> {a} {b})"),
                IntCompare::GreaterEqual => format!("(>= {a} {b})"),
                IntCompare::Equal => int_eq(&a, &b),
                IntCompare::NotEqual => not(int_eq(&a, &b)),
            });
        }
        and(parts)
    }

    fn mult(&mut self, set: &Set, mult: Mult) -> String {
        match mult {
            Mult::One => and([set.some(), self.lone(set)]),
            Mult::Lone => self.lone(set),
            Mult::Some | Mult::Set => set.mult(mult),
        }
    }

    /// At most one row. Rows of distinct atom tuples are at most one
    /// present guard, a ladder of \"some earlier row\" Booleans: `n` terms
    /// where comparing every pair builds `n^2`, which for `Node -> lone
    /// Node` over 80 nodes was most of each condition (plan 0177).
    fn lone(&mut self, set: &Set) -> String {
        let set = set.clone().normalize();
        // Rows whose atoms differ hold different values, whatever their
        // integers (plan 0177).
        let skeletons: std::collections::BTreeSet<Vec<Elem>> =
            set.0.iter().map(|(_, tuple)| skeleton(tuple)).collect();
        let distinct_atoms = skeletons.len() == set.0.len();
        if set.0.len() <= LADDER_ROWS || !distinct_atoms {
            return set.lone();
        }
        let mut parts = Vec::new();
        let mut earlier = self.name_bool(set.0[0].0.clone());
        for (guard, _) in &set.0[1..] {
            parts.push(implies(guard.clone(), not(earlier.clone())));
            earlier = self.name_bool(or([earlier, guard.clone()]));
        }
        and(parts)
    }

    /// Every action instance: finite parameters expanded, integer ones
    /// fresh. Each with its guard and the next state's constraints.
    /// The values of a parameter whose domain is a set of literal integers
    /// in every state, with the parameters bound before it.
    fn literal_domain(
        &mut self,
        action: &idealis_model::Action,
        param: &str,
        instance: &[(String, Elem)],
        pre: &State,
    ) -> Option<Vec<i64>> {
        let domain = action.domains.get(param)?;
        let env = Env {
            state: pre,
            bound: instance.iter().cloned().collect(),
        };
        let set = self.expr(domain, &env).ok()?.normalize();
        let mut values: Vec<i64> = set
            .0
            .iter()
            .map(|(_, tuple)| match tuple.as_slice() {
                [elem @ Elem::Int(_)] => constant(elem),
                _ => None,
            })
            .collect::<Option<_>>()?;
        values.sort_unstable();
        values.dedup();
        Some(values)
    }

    pub fn steps(&mut self, pre: &State, post: &State) -> R<Vec<Step>> {
        let mut out = Vec::new();
        for action in &self.model.actions {
            let mark = self.faults.len();
            let mut instances: Vec<Vec<(String, Elem)>> = vec![Vec::new()];
            for (param, sort) in &action.params {
                let mut next = Vec::new();
                if let Some(atoms) = self.universe.atoms.get(sort) {
                    for instance in &instances {
                        for atom in atoms {
                            let mut grown = instance.clone();
                            grown.push((param.clone(), Elem::Atom(atom.clone())));
                            next.push(grown);
                        }
                    }
                } else if self.universe.structured(sort) {
                    // One instance per template, its integers fresh.
                    let templates = templates(&self.universe, sort)?;
                    for (index, instance) in instances.iter().enumerate() {
                        for (parts, template) in &templates {
                            let base = parts.iter().fold(
                                format!("arg.{}.{param}.{index}", action.name),
                                |base, part| format!("{base}.{part}"),
                            );
                            let mut grown = instance.clone();
                            grown.push((param.clone(), fill(template, &mut self.decls, &base)));
                            next.push(grown);
                        }
                    }
                } else if is_int(sort) {
                    for (index, instance) in instances.iter().enumerate() {
                        // A domain of literal integers, such as a set of
                        // integers within the scope, is expanded like a
                        // finite sort: `spent + n` is then a difference
                        // constraint (plan 0177). The guard still holds
                        // `n in domain`.
                        if let Some(values) = self.literal_domain(action, param, instance, pre) {
                            for value in values {
                                let mut grown = instance.clone();
                                grown.push((param.clone(), Elem::Int(int_literal(value))));
                                next.push(grown);
                            }
                            continue;
                        }
                        let term = self.decls.int(
                            format!("arg.{}.{param}.{index}", action.name),
                            sort == idealis_model::NAT,
                        );
                        let mut grown = instance.clone();
                        grown.push((param.clone(), Elem::Int(term)));
                        next.push(grown);
                    }
                } else {
                    return Err(format!("{}: a parameter of {sort}", action.name));
                }
                instances = next;
            }
            // A domain fails for every instance.
            let domains = or(self.faults.split_off(mark));
            for args in instances {
                let env = Env {
                    state: pre,
                    bound: args.iter().cloned().collect(),
                };
                let mark = self.faults.len();
                let mut guard = Vec::new();
                for formula in &action.guards {
                    let before = and(guard.clone());
                    guard.push(self.under(&before, |this| this.formula(formula, &env))?);
                }
                let guard_fault = or(self.faults.split_off(mark));
                let held = and(guard.clone());
                let mut frame = Vec::new();
                for relation in self.model.vars() {
                    let after = &post.relations[&relation.name];
                    let value = match action
                        .assignments
                        .iter()
                        .find(|(var, _)| *var == relation.name)
                    {
                        Some((_, expr)) => self.expr(expr, &env)?,
                        None => pre.relations[&relation.name].clone(),
                    };
                    frame.push(self.equal(&relation.shape, after, &value)?);
                }
                let update = or(self.faults.split_off(mark));
                let fault = or([domains.clone(), guard_fault, and([held, update])]);
                out.push(Step {
                    action: action.name.clone(),
                    args,
                    guard: and(guard),
                    update: and(frame),
                    fault,
                    kept: self
                        .model
                        .vars()
                        .filter(|relation| {
                            action
                                .assignments
                                .iter()
                                .all(|(var, _)| *var != relation.name)
                        })
                        .map(|relation| relation.name.clone())
                        .collect(),
                });
            }
        }
        Ok(out)
    }

    /// The declared set `after` holds exactly the tuples of `value`.
    fn equal(&self, shape: &Shape, after: &Set, value: &Set) -> R<String> {
        if after.0.iter().any(|(_, tuple)| {
            tuple
                .iter()
                .any(|e| matches!(e, Elem::Record(..) | Elem::Variant(..) | Elem::Sequence(..)))
        }) {
            return Ok(by_skeleton(after, value));
        }
        let ints = match shape {
            Shape::Unary { sig, .. } => is_int(sig),
            Shape::Binary { to, .. } => is_int(to),
        };
        if let Shape::Unary {
            sig,
            mult: Mult::Set | Mult::Some,
        } = shape
            && is_int(sig)
        {
            // A set of integers has one row per integer of the scope: each
            // is present exactly when the value holds it, and a value
            // element outside the scope is not stored (plan 0177).
            let mut parts = Vec::new();
            for (guard, tuple) in &value.0 {
                let stored = or(after.0.iter().map(|(_, t)| tuple_eq(t, tuple)));
                parts.push(implies(guard.clone(), stored));
            }
            for (present, tuple) in &after.0 {
                parts.push(iff(present.clone(), value.member(tuple)));
            }
            return Ok(and(parts));
        }
        if !ints {
            // Every value tuple is a declared one, and each declared tuple
            // is present exactly when the value has it. Tuples of atoms are
            // equal as written, so the value is indexed once: scanning it
            // per declared tuple costs `n^2` per step, 41M comparisons per
            // step for 80 x 80 nodes.
            let mut rows: BTreeMap<&[Elem], Vec<String>> = BTreeMap::new();
            for (guard, tuple) in &value.0 {
                rows.entry(tuple.as_slice())
                    .or_default()
                    .push(guard.clone());
            }
            let declared: std::collections::BTreeSet<&[Elem]> =
                after.0.iter().map(|(_, t)| t.as_slice()).collect();
            let mut parts = Vec::new();
            for (tuple, guards) in &rows {
                if !declared.contains(tuple) {
                    parts.push(not(or(guards.iter().cloned())));
                }
            }
            for (present, tuple) in &after.0 {
                let member = rows
                    .get(tuple.as_slice())
                    .map_or_else(|| "false".to_string(), |guards| or(guards.iter().cloned()));
                parts.push(iff(present.clone(), member));
            }
            return Ok(and(parts));
        }
        // Integers per key: present exactly when the value has a row for
        // the key, the value is the row's, and the value has one per key.
        let mut parts = Vec::new();
        for (present, tuple) in &after.0 {
            let (key, Elem::Int(term)) = (&tuple[..tuple.len() - 1], &tuple[tuple.len() - 1])
            else {
                unreachable!("an integer relation ends with an integer");
            };
            let row = Set(value
                .0
                .iter()
                .map(|(guard, t)| {
                    (
                        and([guard.clone(), tuple_eq(key, &t[..t.len() - 1])]),
                        t[t.len() - 1..].to_vec(),
                    )
                })
                .collect());
            // Each present row gives the value; an ite of the rows would
            // make rusmt split on every branch of it at once.
            parts.push(iff(present.clone(), row.some()));
            for (guard, t) in &row.0 {
                let Elem::Int(value) = &t[0] else {
                    return Err("a non-integer value of an integer relation".into());
                };
                parts.push(implies(guard.clone(), int_eq(term, value)));
            }
            parts.push(row.lone());
        }
        for (guard, tuple) in &value.0 {
            let key = &tuple[..tuple.len() - 1];
            if !after.0.iter().any(|(_, t)| &t[..t.len() - 1] == key) {
                parts.push(not(guard.clone()));
            }
        }
        Ok(and(parts))
    }
}

/// Each row of `rows` extended by each one-element row of `set`.
fn extend(rows: &[(String, Vec<Elem>)], set: &Set) -> R<Vec<(String, Vec<Elem>)>> {
    let mut out = Vec::new();
    for (guard, items) in rows {
        for (item_guard, tuple) in &set.0 {
            let [item] = tuple.as_slice() else {
                return Err("a sequence element of tuples".into());
            };
            let mut items = items.clone();
            items.push(item.clone());
            out.push((and([guard.clone(), item_guard.clone()]), items));
        }
    }
    Ok(out)
}

/// `tuple` with its integers left out: the atoms that name a declared row.
fn skeleton(tuple: &[Elem]) -> Vec<Elem> {
    tuple
        .iter()
        .map(|elem| match elem {
            Elem::Int(_) => Elem::Int(String::new()),
            Elem::Record(name, fields) => Elem::Record(name.clone(), skeleton(fields)),
            Elem::Variant(tag, payload) => Elem::Variant(tag.clone(), skeleton(payload)),
            Elem::Sequence(items) => Elem::Sequence(skeleton(items)),
            Elem::Pick(..) => Elem::Pick(String::new(), std::sync::Arc::new(Vec::new())),
            atom => atom.clone(),
        })
        .collect()
}

/// The declared rows `after` equal to `value` (plan 0177): each row of
/// `after` has its own atoms and literal integers, as a record key has
/// (#385), so it is present exactly when a value row with the same atoms
/// and those integers is, with the same other integers; at most one such
/// value row differs in its integers, and a value row no declared row
/// holds is absent.
fn by_skeleton(after: &Set, value: &Set) -> String {
    // The declared rows of picked elements are one per length, so a value
    // row is matched by the lengths of its sequences only.
    let picks = after.0.iter().any(|(_, tuple)| tuple.iter().any(has_pick));
    let skeleton = |tuple: &[Elem]| {
        if picks {
            coarse(tuple)
        } else {
            skeleton(tuple)
        }
    };
    let mut rows: BTreeMap<Vec<Elem>, Vec<(String, Vec<Elem>)>> = BTreeMap::new();
    for (guard, tuple) in &value.0 {
        rows.entry(skeleton(tuple))
            .or_default()
            .push((guard.clone(), tuple.clone()));
    }
    let mut slots: BTreeMap<Vec<Elem>, Vec<&Vec<Elem>>> = BTreeMap::new();
    for (_, tuple) in &after.0 {
        slots.entry(skeleton(tuple)).or_default().push(tuple);
    }
    let mut parts = Vec::new();
    for (present, tuple) in &after.0 {
        let Some(matching) = rows.get(&skeleton(tuple)) else {
            parts.push(not(present.clone()));
            continue;
        };
        let mut held = Vec::new();
        for (guard, row) in matching {
            let here = and([guard.clone(), literals_eq(tuple, row)]);
            parts.push(implies(here.clone(), tuple_eq(tuple, row)));
            held.push(here);
        }
        parts.push(iff(present.clone(), or(held)));
    }
    for (skeleton, matching) in rows {
        let declared = slots.get(&skeleton).cloned().unwrap_or_default();
        for (guard, row) in matching {
            let stored = or(declared.iter().map(|tuple| literals_eq(tuple, &row)));
            parts.push(implies(guard, stored));
        }
    }
    and(parts)
}

fn has_pick(elem: &Elem) -> bool {
    match elem {
        Elem::Pick(..) => true,
        Elem::Record(_, fields) | Elem::Variant(_, fields) | Elem::Sequence(fields) => {
            fields.iter().any(has_pick)
        }
        _ => false,
    }
}

/// `skeleton` with every element of a sequence left out but its place.
fn coarse(tuple: &[Elem]) -> Vec<Elem> {
    tuple
        .iter()
        .map(|elem| match elem {
            Elem::Sequence(items) => Elem::Sequence(vec![Elem::Atom(String::new()); items.len()]),
            Elem::Record(name, fields) => Elem::Record(name.clone(), coarse(fields)),
            Elem::Variant(tag, payload) => Elem::Variant(tag.clone(), coarse(payload)),
            Elem::Int(_) => Elem::Int(String::new()),
            other => other.clone(),
        })
        .collect()
}

/// The equalities of the literal integers of a declared row with the
/// integers of `row` at the same places: `true` when it has none.
fn literals_eq(declared: &[Elem], row: &[Elem]) -> String {
    let mut parts = Vec::new();
    fn walk(declared: &Elem, row: &Elem, parts: &mut Vec<String>) {
        match (declared, row) {
            (Elem::Int(literal), Elem::Int(term)) => {
                if constant(declared).is_some() {
                    parts.push(format!("(= {literal} {term})"));
                }
            }
            (Elem::Record(_, a), Elem::Record(_, b))
            | (Elem::Variant(_, a), Elem::Variant(_, b))
            | (Elem::Sequence(a), Elem::Sequence(b)) => {
                for (a, b) in a.iter().zip(b) {
                    walk(a, b, parts);
                }
            }
            _ => {}
        }
    }
    for (a, b) in declared.iter().zip(row) {
        walk(a, b, &mut parts);
    }
    and(parts)
}

pub struct Step {
    pub action: String,
    pub args: Vec<(String, Elem)>,
    pub guard: String,
    pub update: String,
    /// When evaluating the guard, or the update once the guard holds,
    /// fails (#320).
    pub fault: String,
    /// The rels the step does not assign.
    pub kept: Vec<String>,
}

fn variant_name(expr: &Expr) -> String {
    let text = format!("{expr:?}");
    text.split(['(', ' ']).next().unwrap_or("?").to_owned()
}

/// The rels `formula` reads, or none when it calls a function, whose
/// body may read others. A bound name equal to a rel's counts as one.
pub fn reads(model: &Model, formula: &Formula) -> Option<Vec<String>> {
    let text = format!("{formula:?}");
    if text.contains("Call(") {
        return None;
    }
    Some(
        model
            .vars()
            .filter(|relation| text.contains(&format!("{:?}", relation.name)))
            .map(|relation| relation.name.clone())
            .collect(),
    )
}

/// The invariants and which of them are assumed (expected to hold).
pub fn invariants(model: &Model) -> Vec<(&str, &Formula, bool)> {
    model
        .checks
        .iter()
        .filter(|check| check.kind == CheckKind::Invariant)
        .map(|check| {
            // Only a property expected to hold is a hypothesis; one expected to
            // be violated, or skipped by the config, is not.
            let assumed = model.expected(&check.name) == Some(idealis_model::Expectation::Holds);
            (check.name.as_str(), &check.formula, assumed)
        })
        .collect()
}
