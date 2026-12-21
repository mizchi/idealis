//! Symbolic values for the inductive check (plans 0170, 0171). Atoms of finite sorts are
//! expanded; integers are unbounded `Int` terms. A set is a list of guarded
//! tuples; a guard is a Bool term and an element is an atom name or an Int
//! term. Terms are SMT-LIB text.
use idealis_model::{
    Arith, CheckKind, Compare, Expr, Formula, Int, IntCompare, Model, Mult, Quantifier, SetOp,
    Shape,
};
use std::collections::BTreeMap;

pub type Unsupported = String;

/// The most `and` terms a closure may build (plan 0176).
const CLOSURE_TERMS: usize = 1_000_000;
type R<T> = Result<T, Unsupported>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Elem {
    Atom(String),
    Int(String),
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

fn int_literal(value: i64) -> String {
    if value < 0 {
        format!("(- {})", -(value as i128))
    } else {
        value.to_string()
    }
}

fn elem_eq(a: &Elem, b: &Elem) -> String {
    match (a, b) {
        (Elem::Atom(x), Elem::Atom(y)) => if x == y { "true" } else { "false" }.into(),
        (Elem::Int(x), Elem::Int(y)) => int_eq(x, y),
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
    fn normalize(self) -> Self {
        let mut atoms: BTreeMap<Vec<Elem>, Vec<String>> = BTreeMap::new();
        let mut order = Vec::new();
        let mut ints = Vec::new();
        for (guard, tuple) in self.0 {
            if guard == "false" {
                continue;
            }
            if tuple.iter().all(|e| matches!(e, Elem::Atom(_))) {
                if !atoms.contains_key(&tuple) {
                    order.push(tuple.clone());
                }
                atoms.entry(tuple).or_default().push(guard);
            } else {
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
        and(self
            .0
            .iter()
            .map(|(guard, tuple)| implies(guard.clone(), other.member(tuple))))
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
}

impl Universe {
    pub fn new(model: &Model) -> Self {
        let mut atoms = BTreeMap::new();
        let mut sorts: Vec<String> = model.sigs.clone();
        sorts.extend(model.enums.iter().map(|(name, _)| name.clone()));
        sorts.extend(model.sums.iter().map(|(name, _)| name.clone()));
        sorts.push(idealis_model::BOOL.into());
        for sort in sorts {
            if model.range_bounds(&sort).is_some() {
                continue;
            }
            atoms.insert(sort.clone(), idealis_model::bindings::keys(model, &sort));
        }
        Universe { atoms }
    }

    fn finite(&self, sort: &str) -> bool {
        self.atoms.contains_key(sort)
    }

    fn atom(&self, name: &str) -> bool {
        self.atoms
            .values()
            .any(|atoms| atoms.iter().any(|a| a == name))
    }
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
}

impl Decls {
    fn bool(&mut self, name: String) -> String {
        let quoted = format!("|{name}|");
        self.bools.push(quoted.clone());
        quoted
    }
    fn int(&mut self, name: String, nat: bool) -> String {
        let quoted = format!("|{name}|");
        self.ints.push(quoted.clone());
        if nat {
            self.facts.push(format!("(>= {quoted} 0)"));
        }
        quoted
    }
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
                _ => return Err(format!("{name}: a set of integers")),
            };
            Ok(Set(vec![(
                present,
                vec![Elem::Int(decls.int(var(&["value"]), nat))],
            )]))
        }
        Shape::Binary { from, to, .. } if universe.finite(from) && universe.finite(to) => {
            let mut out = Vec::new();
            for a in &universe.atoms[from] {
                for b in &universe.atoms[to] {
                    out.push((
                        decls.bool(var(&[a, b])),
                        vec![Elem::Atom(a.clone()), Elem::Atom(b.clone())],
                    ));
                }
            }
            Ok(Set(out))
        }
        Shape::Binary { from, to, mult } if universe.finite(from) && is_int(to) => {
            let nat = to == idealis_model::NAT;
            let mut out = Vec::new();
            for a in &universe.atoms[from] {
                let present = match mult {
                    Mult::One => "true".to_owned(),
                    Mult::Lone => decls.bool(var(&[a, "present"])),
                    _ => return Err(format!("{name}: a set of integers per key")),
                };
                out.push((
                    present,
                    vec![
                        Elem::Atom(a.clone()),
                        Elem::Int(decls.int(var(&[a, "value"]), nat)),
                    ],
                ));
            }
            Ok(Set(out))
        }
        _ => Err(format!("{name}: a relation of an unsupported shape")),
    }
}

/// The declarations' multiplicities of a state.
fn multiplicities(model: &Model, universe: &Universe, state: &State) -> String {
    let mut parts = Vec::new();
    for relation in &model.relations {
        let set = &state.relations[&relation.name];
        match &relation.shape {
            Shape::Unary { mult, .. } => parts.push(set.mult(*mult)),
            Shape::Binary { from, mult, .. } => {
                for key in &universe.atoms[from] {
                    let row = Set(set
                        .0
                        .iter()
                        .filter(|(_, tuple)| tuple[0] == Elem::Atom(key.clone()))
                        .map(|(guard, tuple)| (guard.clone(), tuple[1..].to_vec()))
                        .collect());
                    parts.push(row.mult(*mult));
                }
            }
        }
    }
    and(parts)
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
            fresh: 0,
        }
    }

    /// The one integer of a set, with whether it has one. A set with several
    /// rows gets an auxiliary integer equal to the present row's value: an
    /// `ite` in each comparison would make rusmt split on it every time.
    fn scalar(&mut self, set: &Set) -> R<(String, String)> {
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

    /// A Bool variable equal to `term`, so a term used again in a
    /// closure or a count is not copied into every later one.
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
    /// the matrix builds `n^3` per round, and a closure whose terms exceed
    /// `CLOSURE_TERMS` is left outside the fragment, since encoding is not
    /// counted against the solver's work.
    fn closure(&mut self, edges: Set) -> R<Set> {
        let edges = edges.normalize();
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
        if n.pow(3).saturating_mul(rounds as usize) > CLOSURE_TERMS {
            return Err(format!("a closure over {n} nodes"));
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

    /// The number of rows of a set of atom tuples, as an auxiliary integer
    /// equal to `j` when exactly `j` rows are present (plan 0176). A sum of
    /// `ite` terms would leave difference logic; "at least j" is a
    /// sequential counter of Bool variables instead.
    fn count(&mut self, set: Set) -> R<String> {
        let set = set.normalize();
        if set
            .0
            .iter()
            .any(|(_, tuple)| tuple.iter().any(|elem| matches!(elem, Elem::Int(_))))
        {
            return Err("# of a set with integers".into());
        }
        let key = format!("{:?}", set.0);
        if let Some(found) = self.counts.get(&key) {
            return Ok(found.clone());
        }
        let mut least: Vec<String> = vec!["true".into()];
        for (guard, _) in &set.0 {
            let mut next = vec!["true".to_string()];
            for j in 1..=least.len() {
                let kept = least.get(j).cloned().unwrap_or_else(|| "false".into());
                let added = and([guard.clone(), least[j - 1].clone()]);
                next.push(self.name_bool(or([kept, added])));
            }
            least = next;
        }
        let count = self.decls.int(format!("count.{}", self.counts.len()), true);
        for (j, at_least) in least.iter().enumerate() {
            let more = least.get(j + 1).cloned().unwrap_or_else(|| "false".into());
            let exactly = and([at_least.clone(), not(more)]);
            self.decls
                .facts
                .push(implies(exactly, int_eq(&count, &int_literal(j as i64))));
        }
        self.counts.insert(key, count.clone());
        Ok(count)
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
                } else if let Some(atoms) = self.universe.atoms.get(name) {
                    Set(atoms
                        .iter()
                        .map(|a| ("true".into(), vec![Elem::Atom(a.clone())]))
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
                for (guard, tuple) in self.expr(then, env)?.0 {
                    out.push((and([cond.clone(), guard]), tuple));
                }
                for (guard, tuple) in self.expr(other, env)?.0 {
                    out.push((and([not(cond.clone()), guard]), tuple));
                }
                Set(out).normalize()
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
                let value = match op {
                    Arith::Add => format!("(+ {va} {vb})"),
                    Arith::Sub => format!("(- {va} {vb})"),
                    Arith::Mul => format!("(* {va} {vb})"),
                };
                Set(vec![(and([pa, pb]), vec![Elem::Int(value)])])
            }
            Expr::Binary(op, a, b) => {
                let a = self.expr(a, env)?;
                let b = self.expr(b, env)?;
                self.binary(*op, a, b)?
            }
            Expr::Select(var, sort, bound, pred) => {
                let atoms = self
                    .universe
                    .atoms
                    .get(sort)
                    .ok_or_else(|| format!("select over {sort}"))?
                    .clone();
                let bound = match bound {
                    Some(bound) => Some(self.expr(bound, env)?),
                    None => None,
                };
                let mut out = Vec::new();
                for atom in atoms {
                    let elem = Elem::Atom(atom);
                    let mut inner = env.clone();
                    inner.bound.insert(var.clone(), elem.clone());
                    let within = bound
                        .as_ref()
                        .map_or("true".into(), |set| set.member(std::slice::from_ref(&elem)));
                    out.push((and([within, self.formula(pred, &inner)?]), vec![elem]));
                }
                Set(out)
            }
            Expr::Closure(edges) => {
                let edges = self.expr(edges, env)?;
                self.closure(edges)?
            }
            Expr::ReachableFrom(roots, edges) => {
                let roots = self.expr(roots, env)?;
                let edges = self.expr(edges, env)?;
                let closure = self.closure(edges)?;
                let reached = self.binary(SetOp::Join, roots.clone(), closure)?;
                self.binary(SetOp::Union, roots, reached)?
            }
            Expr::Count(e) => {
                let set = self.expr(e, env)?;
                Set::single(Elem::Int(self.count(set)?))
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
            SetOp::Union => {
                let mut out = a.0;
                out.extend(b.0);
                Set(out).normalize()
            }
            SetOp::Difference => Set(a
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
            Formula::Mult(mult, e) => self.expr(e, env)?.mult(*mult),
            Formula::Empty(e) => not(self.expr(e, env)?.some()),
            Formula::Not(inner) => not(self.formula(inner, env)?),
            Formula::And(parts) => {
                let mut out = Vec::new();
                for part in parts {
                    out.push(self.formula(part, env)?);
                }
                and(out)
            }
            Formula::Or(a, b) => or([self.formula(a, env)?, self.formula(b, env)?]),
            Formula::Implies(a, b) => implies(self.formula(a, env)?, self.formula(b, env)?),
            Formula::Quantified(quantifier, var, sort, bound, body) => {
                let atoms = self
                    .universe
                    .atoms
                    .get(sort)
                    .ok_or_else(|| format!("a quantifier over {sort}"))?
                    .clone();
                let bound = match bound {
                    Some(bound) => Some(self.expr(bound, env)?),
                    None => None,
                };
                let mut parts = Vec::new();
                for atom in atoms {
                    let elem = Elem::Atom(atom);
                    let mut inner = env.clone();
                    inner.bound.insert(var.clone(), elem.clone());
                    let within = bound
                        .as_ref()
                        .map_or("true".into(), |set| set.member(std::slice::from_ref(&elem)));
                    let body = self.formula(body, &inner)?;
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
            Formula::HasTag(..) => return Err("variant tags".into()),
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

    pub fn holds(&mut self, formula: &Formula, state: &State) -> R<String> {
        let env = Env {
            state,
            bound: BTreeMap::new(),
        };
        self.formula(formula, &env)
    }

    pub fn multiplicities(&self, state: &State) -> String {
        multiplicities(self.model, &self.universe, state)
    }

    /// Every action instance: finite parameters expanded, integer ones
    /// fresh. Each with its guard and the next state's constraints.
    pub fn steps(&mut self, pre: &State, post: &State) -> R<Vec<Step>> {
        let mut out = Vec::new();
        for action in &self.model.actions {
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
                } else if is_int(sort) {
                    for (index, instance) in instances.iter().enumerate() {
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
            for args in instances {
                let env = Env {
                    state: pre,
                    bound: args.iter().cloned().collect(),
                };
                let mut guard = Vec::new();
                for formula in &action.guards {
                    guard.push(self.formula(formula, &env)?);
                }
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
                out.push(Step {
                    action: action.name.clone(),
                    args,
                    guard: and(guard),
                    update: and(frame),
                });
            }
        }
        Ok(out)
    }

    /// The declared set `after` holds exactly the tuples of `value`.
    fn equal(&self, shape: &Shape, after: &Set, value: &Set) -> R<String> {
        let ints = match shape {
            Shape::Unary { sig, .. } => is_int(sig),
            Shape::Binary { to, .. } => is_int(to),
        };
        if !ints {
            // Every value tuple is a declared one, and each declared tuple
            // is present exactly when the value has it.
            let mut parts = Vec::new();
            for (guard, tuple) in &value.0 {
                if !after.0.iter().any(|(_, t)| t == tuple) {
                    parts.push(not(guard.clone()));
                }
            }
            for (present, tuple) in &after.0 {
                parts.push(iff(present.clone(), value.member(tuple)));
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

pub struct Step {
    pub action: String,
    pub args: Vec<(String, Elem)>,
    pub guard: String,
    pub update: String,
}

fn variant_name(expr: &Expr) -> String {
    let text = format!("{expr:?}");
    text.split(['(', ' ']).next().unwrap_or("?").to_owned()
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
