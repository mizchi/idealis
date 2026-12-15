//! Pins of `const` declarations (#319): which facts fix a const to one
//! value, and the substitution that lets a pin read consts pinned before it.

use super::{Compare, Expr, Formula, Int, IntCompare, Model, SetOp, Shape};
use std::collections::{BTreeMap, BTreeSet};

/// Why a const is not pinned to one value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unpinned {
    /// No fact pins the const.
    Missing(String),
    /// Facts pin some members of the enum a binary const starts at.
    Partial {
        name: String,
        pinned: Vec<String>,
        missing: Vec<String>,
        from: String,
    },
    /// The pins of these consts read each other, so none has a value.
    Cycle(Vec<String>),
}

impl Unpinned {
    /// The const whose declaration the error points at.
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Missing(name) | Self::Partial { name, .. } => name,
            Self::Cycle(names) => &names[0],
        }
    }
    /// The message, given how a model without a pin should pin `name`.
    pub(crate) fn message(&self, missing: impl Fn(&str) -> String) -> String {
        match self {
            Self::Missing(name) => missing(name),
            Self::Partial {
                name,
                pinned,
                missing,
                from,
            } => format!(
                "{name} pins {} but not {}; pin every member of {from}",
                pinned.join(", "),
                missing.join(", ")
            ),
            Self::Cycle(names) => format!(
                "the pins of {} read each other in a cycle; pin one of them to a fixed value",
                names.join(", ")
            ),
        }
    }
}

/// The value side of a pin: an expression or an integer.
enum Value<'a> {
    Expr(&'a mut Expr),
    Int(&'a mut Int),
}

/// Where a conjunct of a fact pins a const: the whole const, or one member
/// of the enum a binary const starts at.
struct Site<'a> {
    name: String,
    member: Option<String>,
    value: Option<Value<'a>>,
}

impl Model {
    /// Substitute into each pin the values of the consts it reads, in
    /// dependency order, then check that every const is pinned (#319). A pin
    /// is a conjunct of a fact: `c = value`, `value = c`, `no c`, or
    /// `M.c = value` for every member `M` of the enum a binary const starts
    /// at. Its value is closed once the consts it reads are substituted;
    /// free rels and vars never are. A config's pins are facts of the model
    /// it lowers to.
    pub(crate) fn pin_constants(&mut self) -> Result<(), Unpinned> {
        let constants: BTreeSet<String> = self
            .relations
            .iter()
            .filter(|relation| relation.constant)
            .map(|relation| relation.name.clone())
            .collect();
        if constants.is_empty() {
            return Ok(());
        }
        let mut facts = std::mem::take(&mut self.facts);
        loop {
            let values = self.pinned_values(&mut facts, &constants);
            let mut changed = false;
            for formula in &mut facts {
                for site in sites(formula, &constants) {
                    let Some(value) = site.value else { continue };
                    changed |= self.substitute(value, &values);
                }
            }
            if !changed {
                break;
            }
        }
        let values = self.pinned_values(&mut facts, &constants);
        let result = self.unpinned(&mut facts, &constants, &values);
        self.facts = facts;
        result.map_or(Ok(()), Err)
    }

    /// Replace the pinned consts a value reads with their values, when it
    /// reads at least one and reads no other rel. Whether it did.
    fn substitute(&self, value: Value, values: &BTreeMap<String, Expr>) -> bool {
        let expression = match &value {
            Value::Expr(expression) => &**expression,
            Value::Int(Int::Value(expression) | Int::LocatedValue(expression, _)) => expression,
            Value::Int(_) => return false,
        };
        if self.closed_value(expression, None) {
            return false;
        }
        let mut read = BTreeSet::new();
        if !self.reads(expression, &mut read)
            || read.is_empty()
            || !read.iter().all(|name| values.contains_key(name))
        {
            return false;
        }
        let substituted = replace(expression, values);
        match value {
            Value::Expr(expression) => *expression = substituted,
            Value::Int(int) => {
                *int = match substituted {
                    Expr::Literal(literal) => Int::Literal(literal),
                    other => Int::Value(other),
                }
            }
        }
        true
    }

    /// The rels a value reads, when it has the shape of a closed value but
    /// for rel names. `false` for any other shape.
    fn reads(&self, expression: &Expr, read: &mut BTreeSet<String>) -> bool {
        match expression {
            Expr::Name(name) => {
                if self.relation(name).is_some() {
                    read.insert(name.clone());
                }
                true
            }
            _ => children(expression)
                .is_some_and(|children| children.into_iter().all(|child| self.reads(child, read))),
        }
    }

    /// The closed value of each const that a fact pins whole, or member by
    /// member for every member.
    fn pinned_values(
        &self,
        facts: &mut [Formula],
        constants: &BTreeSet<String>,
    ) -> BTreeMap<String, Expr> {
        let mut values = BTreeMap::new();
        let mut members: BTreeMap<String, BTreeMap<String, Expr>> = BTreeMap::new();
        for formula in facts.iter_mut() {
            for site in sites(formula, constants) {
                let value = match site.value {
                    None => Expr::None,
                    Some(Value::Expr(expression)) => expression.clone(),
                    Some(Value::Int(Int::Literal(literal))) => Expr::Literal(*literal),
                    Some(Value::Int(Int::Value(expression) | Int::LocatedValue(expression, _))) => {
                        expression.clone()
                    }
                    Some(Value::Int(Int::Count(expression))) => {
                        Expr::Count(Box::new(expression.clone()))
                    }
                };
                if !self.closed_value(&value, None) {
                    continue;
                }
                match site.member {
                    None => {
                        values.entry(site.name).or_insert(value);
                    }
                    Some(member) => {
                        members
                            .entry(site.name)
                            .or_default()
                            .entry(member)
                            .or_insert(value);
                    }
                }
            }
        }
        for (name, pinned) in members {
            let Some(all) = self.start_members(&name) else {
                continue;
            };
            if values.contains_key(&name) || !all.iter().all(|m| pinned.contains_key(*m)) {
                continue;
            }
            let value = all
                .iter()
                .map(|member| {
                    Expr::Binary(
                        SetOp::Product,
                        Box::new(Expr::Name((*member).to_owned())),
                        Box::new(pinned[*member].clone()),
                    )
                })
                .reduce(|left, right| Expr::Binary(SetOp::Union, Box::new(left), Box::new(right)));
            if let Some(value) = value {
                values.insert(name, value);
            }
        }
        values
    }

    /// The members of the enum a binary const starts at.
    fn start_members(&self, name: &str) -> Option<Vec<&str>> {
        let Some(Shape::Binary { from, .. }) = self.relation(name).map(|r| &r.shape) else {
            return None;
        };
        self.enums
            .iter()
            .find(|(enumeration, _)| enumeration == from)
            .map(|(_, members)| members.iter().map(String::as_str).collect())
    }

    /// The first const without a value, in declaration order: one that no
    /// fact pins before one whose pins read unpinned consts.
    fn unpinned(
        &self,
        facts: &mut [Formula],
        constants: &BTreeSet<String>,
        values: &BTreeMap<String, Expr>,
    ) -> Option<Unpinned> {
        let mut whole: BTreeMap<String, Vec<BTreeSet<String>>> = BTreeMap::new();
        let mut members: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for formula in facts.iter_mut() {
            for site in sites(formula, constants) {
                let mut read = BTreeSet::new();
                let shaped = match &site.value {
                    None => true,
                    Some(Value::Expr(expression)) => self.reads(expression, &mut read),
                    Some(Value::Int(Int::Value(expression) | Int::LocatedValue(expression, _))) => {
                        self.reads(expression, &mut read)
                    }
                    Some(Value::Int(_)) => true,
                };
                match site.member {
                    None if shaped => whole.entry(site.name).or_default().push(read),
                    None => {}
                    Some(member) => {
                        members.entry(site.name).or_default().insert(member);
                    }
                }
            }
        }
        let declared: Vec<_> = self
            .relations
            .iter()
            .filter(|relation| relation.constant && !values.contains_key(&relation.name))
            .collect();
        // A const that no conjunct pins at all comes first: a pin that reads
        // it waits for it.
        if let Some(relation) = declared
            .iter()
            .find(|r| !whole.contains_key(&r.name) && !members.contains_key(&r.name))
        {
            return Some(Unpinned::Missing(relation.name.clone()));
        }
        let mut waiting = Vec::new();
        for relation in declared {
            let name = &relation.name;
            let reads_pinned_consts = |read: &BTreeSet<String>| {
                read.iter()
                    .all(|other| constants.contains(other) && whole.contains_key(other))
            };
            if whole
                .get(name)
                .is_some_and(|pins| pins.iter().any(reads_pinned_consts))
            {
                waiting.push(name.clone());
                continue;
            }
            if let (Some(pinned), Some(all), Shape::Binary { from, .. }) =
                (members.get(name), self.start_members(name), &relation.shape)
            {
                let listed = |wanted: bool| {
                    all.iter()
                        .filter(|member| pinned.contains(**member) == wanted)
                        .map(|member| self.source_member(member))
                        .collect()
                };
                return Some(Unpinned::Partial {
                    name: name.clone(),
                    pinned: listed(true),
                    missing: listed(false),
                    from: from.clone(),
                });
            }
            return Some(Unpinned::Missing(name.clone()));
        }
        // Every const left reads only consts whose pins wait too: a cycle.
        if waiting.is_empty() {
            None
        } else {
            waiting.sort();
            Some(Unpinned::Cycle(waiting))
        }
    }

    /// The name a member is written with in the source: a member shared by
    /// several enums is checked as `Enum_Member`.
    fn source_member(&self, member: &str) -> String {
        self.shared_members
            .iter()
            .find(|(_, owners)| owners.iter().any(|(_, internal)| internal == member))
            .map_or_else(|| member.to_owned(), |(source, _)| source.clone())
    }
}

/// The pins among the conjuncts of a fact.
fn sites<'a>(formula: &'a mut Formula, constants: &BTreeSet<String>) -> Vec<Site<'a>> {
    let mut out = Vec::new();
    collect(formula, constants, &mut out);
    out
}

fn collect<'a>(formula: &'a mut Formula, constants: &BTreeSet<String>, out: &mut Vec<Site<'a>>) {
    let target = |expression: &Expr| -> Option<(String, Option<String>)> {
        match expression {
            Expr::Name(name) if constants.contains(name) => Some((name.clone(), None)),
            Expr::Binary(SetOp::Join, member, relation) => match (&**member, &**relation) {
                (Expr::Name(member), Expr::Name(name)) if constants.contains(name) => {
                    Some((name.clone(), Some(member.clone())))
                }
                _ => None,
            },
            _ => None,
        }
    };
    let int_target = |int: &Int| match int {
        Int::Value(expression) | Int::LocatedValue(expression, _) => target(expression),
        _ => None,
    };
    match formula {
        Formula::And(parts) => {
            for part in parts {
                collect(part, constants, out);
            }
        }
        Formula::Compare(Compare::Equal, left, right) => {
            if let Some((name, member)) = target(left) {
                out.push(Site {
                    name,
                    member,
                    value: Some(Value::Expr(right)),
                });
            } else if let Some((name, member)) = target(right) {
                out.push(Site {
                    name,
                    member,
                    value: Some(Value::Expr(left)),
                });
            }
        }
        Formula::Ints(IntCompare::Equal, left, right) => {
            if let Some((name, member)) = int_target(left) {
                out.push(Site {
                    name,
                    member,
                    value: Some(Value::Int(right)),
                });
            } else if let Some((name, member)) = int_target(right) {
                out.push(Site {
                    name,
                    member,
                    value: Some(Value::Int(left)),
                });
            }
        }
        Formula::Empty(expression) => {
            if let Some((name, None)) = target(expression) {
                out.push(Site {
                    name,
                    member: None,
                    value: None,
                });
            }
        }
        _ => {}
    }
}

/// The subexpressions of an expression that has the shape of a closed
/// value (`Model::closed_value`); `None` for any other expression.
fn children(expression: &Expr) -> Option<Vec<&Expr>> {
    Some(match expression {
        Expr::None | Expr::Literal(_) | Expr::Name(_) => Vec::new(),
        Expr::Binary(_, left, right)
        | Expr::Arith(_, left, right)
        | Expr::Range(left, right)
        | Expr::Append(left, right)
        | Expr::Take(left, right)
        | Expr::RemoveAt(left, right)
        | Expr::RemoveAll(left, right)
        | Expr::ReachableFrom(left, right)
        | Expr::Index(left, right) => vec![left, right],
        Expr::Count(inner)
        | Expr::Extremum(_, inner)
        | Expr::Tail(inner)
        | Expr::Keys(inner)
        | Expr::Closure(inner)
        | Expr::Length(inner)
        | Expr::Elements(inner)
        | Expr::Field(inner, _)
        | Expr::Payload(inner, _) => vec![inner],
        Expr::Record(_, fields) | Expr::Sequence(_, fields) | Expr::SetLiteral(fields) => {
            fields.iter().collect()
        }
        Expr::Variant(_, payload) => payload.iter().map(|p| &**p).collect(),
        Expr::If(..) | Expr::Select(..) | Expr::Sum(..) | Expr::At(..) | Expr::Call(..) => {
            return None;
        }
    })
}

/// The expression with each name in `values` replaced by its value.
fn replace(expression: &Expr, values: &BTreeMap<String, Expr>) -> Expr {
    let mut out = expression.clone();
    replace_in(&mut out, values);
    out
}

fn replace_in(expression: &mut Expr, values: &BTreeMap<String, Expr>) {
    if let Expr::Name(name) = expression
        && let Some(value) = values.get(name)
    {
        *expression = value.clone();
        return;
    }
    match expression {
        Expr::Binary(_, left, right)
        | Expr::Arith(_, left, right)
        | Expr::Range(left, right)
        | Expr::Append(left, right)
        | Expr::Take(left, right)
        | Expr::RemoveAt(left, right)
        | Expr::RemoveAll(left, right)
        | Expr::ReachableFrom(left, right)
        | Expr::Index(left, right) => {
            replace_in(left, values);
            replace_in(right, values);
        }
        Expr::Count(inner)
        | Expr::Extremum(_, inner)
        | Expr::Tail(inner)
        | Expr::Keys(inner)
        | Expr::Closure(inner)
        | Expr::Length(inner)
        | Expr::Elements(inner)
        | Expr::Field(inner, _)
        | Expr::Payload(inner, _) => replace_in(inner, values),
        Expr::Record(_, fields) | Expr::Sequence(_, fields) | Expr::SetLiteral(fields) => {
            for field in fields {
                replace_in(field, values);
            }
        }
        Expr::Variant(_, Some(payload)) => replace_in(payload, values),
        _ => {}
    }
}
