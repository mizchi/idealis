//! The rows that different parts of a step assign to one relation (#416).
//! `count[a] = e` in one part and `count[b] = f` in another, or in the arm of
//! a conditional, are one assignment of both rows, as they are in one block
//! (plan 0172).

use super::{Expr, Model, SetOp, Shape};
use crate::UpdateBranch;

/// Whether an assignment, as parsed, changes rows of its relation and
/// nothing else.
pub(super) fn only(value: &Expr) -> bool {
    match value {
        Expr::Row(..) => true,
        Expr::If(_, yes, no) => only(yes) && only(no),
        Expr::Match(_, arms) => arms.iter().all(|arm| only(&arm.value)),
        _ => false,
    }
}

/// Whether an assignment, as parsed, may change several rows in one step.
pub(super) fn several(value: &Expr) -> bool {
    match value {
        Expr::Row(_, rows) => rows.len() > 1,
        Expr::If(_, yes, no) => several(yes) || several(no),
        Expr::Match(_, arms) => arms.iter().any(|arm| several(&arm.value)),
        _ => false,
    }
}

/// The value of an arm that does not assign `relation`, where `others` do.
pub(super) fn unchanged<'a>(
    relation: &str,
    mut others: impl Iterator<Item = Option<&'a Expr>>,
) -> Expr {
    if others.all(|value| value.is_none_or(only)) {
        Expr::Row(relation.to_owned(), Vec::new())
    } else {
        Expr::Name(relation.to_owned())
    }
}

/// How the keys of two rows of `relation` are joined: `k1 + k2`, but as in
/// `{k1, k2}` where they are integers, which `+` adds (#430).
pub(super) fn key_union(model: &Model, relation: &str) -> SetOp {
    match model.relation(relation).map(|relation| &relation.shape) {
        Some(Shape::Binary { from, .. }) if model.is_integer_sort(from) => SetOp::SetUnion,
        _ => SetOp::Union,
    }
}

/// `withoutKeys(r, k1 + k2) + k1 -> e1 + k2 -> e2` with the `key_union` of
/// `r`, and `r` for no rows.
pub(super) fn lowered(relation: &str, rows: Vec<(Expr, Expr)>, key_union: SetOp) -> Expr {
    let binary = |operator, left, right| Expr::Binary(operator, Box::new(left), Box::new(right));
    let all = Expr::Name(relation.to_owned());
    let keys = (rows.iter())
        .map(|(key, _)| key.clone())
        .reduce(|left, right| binary(key_union, left, right));
    let Some(keys) = keys else {
        return all;
    };
    rows.into_iter().fold(
        binary(SetOp::WithoutKeys, all, keys),
        |rest, (key, value)| binary(SetOp::Union, rest, binary(SetOp::Product, key, value)),
    )
}

/// The rows of a checked assignment whose source is `only` rows. A row that
/// one arm of a conditional changes has no key and no value in the other.
fn rows(value: &Expr) -> Vec<(Expr, Expr)> {
    match value {
        Expr::If(condition, yes, no) => {
            let count = count(value);
            let arm = |arm: &Expr| {
                let mut rows = rows(arm);
                if rows.is_empty() && count > 0 {
                    rows.push((Expr::None, no_value(arm)));
                }
                rows.resize(count, (Expr::None, Expr::None));
                rows
            };
            let (yes, no) = (arm(yes), arm(no));
            let either = |yes, no| Expr::If(condition.clone(), Box::new(yes), Box::new(no));
            (yes.into_iter().zip(no))
                .map(|(yes, no)| (either(yes.0, no.0), either(yes.1, no.1)))
                .collect()
        }
        Expr::Binary(SetOp::Union, rest, row) => {
            let Expr::Binary(SetOp::Product, key, value) = row.as_ref() else {
                unreachable!("a row is a key and its value")
            };
            let mut rows = rows(rest);
            rows.push((key.as_ref().clone(), value.as_ref().clone()));
            rows
        }
        _ => Vec::new(),
    }
}

/// The value where `arm` changes no row, with the conditionals in it, which a
/// branch may point at: a `match` has one between two arms that change none.
fn no_value(arm: &Expr) -> Expr {
    match arm {
        Expr::If(condition, yes, no) => Expr::If(
            condition.clone(),
            Box::new(no_value(yes)),
            Box::new(no_value(no)),
        ),
        _ => Expr::None,
    }
}

/// The rows that a checked assignment of `relation` changes at most in one
/// step: those of one arm of a conditional. `None` for an assignment of
/// another form than `lowered` gives, which may come from any source.
pub(super) fn changed(relation: &str, value: &Expr) -> Option<usize> {
    match value {
        Expr::Name(name) => (name == relation).then_some(0),
        Expr::If(_, yes, no) => Some(changed(relation, yes)?.max(changed(relation, no)?)),
        _ => Some(chain(relation, value)?.0.len()),
    }
}

/// `value` without the row `row` of each arm that has as many.
pub(super) fn without(relation: &str, value: &Expr, row: usize) -> Expr {
    if let Expr::If(condition, yes, no) = value {
        let arm = |arm| Box::new(without(relation, arm, row));
        return Expr::If(condition.clone(), arm(yes), arm(no));
    }
    match chain(relation, value) {
        Some((mut rows, key_union)) if row < rows.len() => {
            rows.remove(row);
            lowered(relation, rows, key_union)
        }
        _ => value.clone(),
    }
}

/// The rows of `withoutKeys(r, k1 + k2) + k1 -> e1 + k2 -> e2`, and how it
/// joins the keys.
fn chain(relation: &str, value: &Expr) -> Option<(Vec<(Expr, Expr)>, SetOp)> {
    let (mut rows, mut rest) = (Vec::new(), value);
    let (all, removed) = loop {
        match rest {
            Expr::Binary(SetOp::Union | SetOp::SetUnion, left, row) => {
                let Expr::Binary(SetOp::Product, key, value) = row.as_ref() else {
                    return None;
                };
                rows.push((key.as_ref().clone(), value.as_ref().clone()));
                rest = left;
            }
            Expr::Binary(SetOp::WithoutKeys, all, removed) => break (all, removed),
            _ => return None,
        }
    };
    rows.reverse();
    let (mut keys, mut key_union) = (removed.as_ref(), SetOp::Union);
    for (key, _) in rows.iter().skip(1).rev() {
        let Expr::Binary(union @ (SetOp::Union | SetOp::SetUnion), left, last) = keys else {
            return None;
        };
        key_union = *union;
        if last.as_ref() != key {
            return None;
        }
        keys = left;
    }
    let same = keys == &rows.first()?.0;
    (same && matches!(all.as_ref(), Expr::Name(name) if name == relation))
        .then_some((rows, key_union))
}

/// How many rows a checked assignment has at most, those of one arm.
fn count(value: &Expr) -> usize {
    match value {
        Expr::If(_, yes, no) => count(yes).max(count(no)),
        Expr::Binary(SetOp::Union, rest, _) => count(rest) + 1,
        _ => 0,
    }
}

/// The assignments of rows to one relation, and the one they become.
pub(super) struct Combined {
    pub value: Expr,
    relation: String,
    /// Each assignment with the number of rows before its own.
    parts: Vec<(Expr, usize)>,
    rows: usize,
}

impl Combined {
    pub fn new(relation: &str, values: impl IntoIterator<Item = Expr>, key_union: SetOp) -> Self {
        let mut all = Vec::new();
        let parts = (values.into_iter())
            .map(|value| {
                let before = all.len();
                all.extend(rows(&value));
                (value, before)
            })
            .collect();
        Self {
            relation: relation.to_owned(),
            parts,
            rows: all.len(),
            value: lowered(relation, all, key_union),
        }
    }

    /// Where the operand at `path` of the assignment `part` is in `value`. A
    /// conditional that holds rows is around the value of each of them; its
    /// first row stands for it.
    pub fn place(&self, part: usize, path: &[usize]) -> Vec<usize> {
        let (mut value, before) = (&self.parts[part].0, self.parts[part].1);
        let mut arms = Vec::new();
        let mut rest = path;
        let (mut row, mut side) = (0, 1);
        while let Expr::If(_, yes, no) = value {
            let Some((&arm, inner)) = rest.split_first() else {
                break;
            };
            value = if arm == 0 { yes } else { no };
            arms.push(arm);
            rest = inner;
        }
        if !rest.is_empty() {
            // Row `i` of `n` is under `n - 1 - i` left operands.
            let lefts = rest.iter().take_while(|step| **step == 0).count();
            row = count(value) - 1 - lefts;
            side = rest[lefts + 1];
            rest = &rest[lefts + 2..];
        }
        let mut place = vec![0; self.rows - 1 - (before + row)];
        place.extend([1, side]);
        place.extend(arms);
        place.extend(rest);
        place
    }

    /// Points a branch of the update that made the assignment `part` at the
    /// same conditional in `value`.
    pub fn move_branch(&self, part: usize, branch: &mut UpdateBranch) {
        if branch.sites.is_empty() && branch.assignee == self.relation {
            let arms = std::mem::take(&mut branch.ancestors);
            let path = arms.into_iter().map(|yes| usize::from(!yes)).collect();
            branch.sites.push((self.relation.clone(), path));
        }
        for (assignee, path) in &mut branch.sites {
            if *assignee == self.relation {
                *path = self.place(part, path);
            }
        }
    }
}

/// Why two assignments of one relation are not `Combined`, after `assigned
/// twice`.
pub(super) fn uncombined(rows: [bool; 2]) -> &'static str {
    match rows {
        [true, true] => {
            ": rows that meet would merge without notice in a relation with a set on its right; change them in one assignment"
        }
        [false, false] => "",
        _ => ": one assignment is of the whole relation, the other of a row",
    }
}
