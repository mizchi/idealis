//! Lemmas that make invariants inductive together (plan 0178). Houdini's
//! method: start from candidate lemmas and the invariants expected to
//! hold, and drop each one that an initial state or a step breaks, until
//! none is broken. What is left holds initially and is kept by every step,
//! whichever candidates it started from, so each invariant left is shown.

use super::encode::{self, Elem, Encoder, and, not, or};
use super::{Solved, header, solve};
use idealis_model::Shape;
use std::collections::BTreeSet;

/// The most rows whose pairs are candidates: the clauses grow with the
/// square of the rows.
const ROWS: usize = 64;

/// The most rows whose single memberships are candidates, when the rows
/// are too many for pairs.
const SINGLE_ROWS: usize = 8192;

/// The most rounds of dropping before giving up.
const ROUNDS: usize = 400;

/// The most rounds with single memberships only: a round over thousands of
/// rows takes seconds, and a step to any of 80 atoms dropped one a round.
const SINGLE_ROUNDS: usize = 4;

/// The most conditions solved to leave out lemmas the others do without.
const REDUCTIONS: usize = 200;

/// The invariants shown with lemmas, and the lemmas each needed, written in
/// the model's syntax.
pub struct Shown {
    pub invariants: BTreeSet<String>,
    pub lemmas: Vec<String>,
}

/// A row of a variable relation: its variable before and after the step,
/// and how the model writes its membership.
struct Row {
    pre: String,
    post: String,
    /// The membership and its absence, such as `Old in stored` and
    /// `Old not in stored`.
    holds: String,
    fails: String,
}

/// A clause in the model's syntax: a membership, an implication, an
/// exclusion or a choice.
fn lemma(rows: &[Row], clause: &Clause) -> String {
    let member = |row: usize, present: bool| {
        let row = &rows[row];
        if present {
            row.holds.clone()
        } else {
            row.fails.clone()
        }
    };
    match clause.as_slice() {
        [(a, pa)] => member(*a, *pa),
        [(a, false), (b, true)] => format!("{} implies {}", member(*a, true), member(*b, true)),
        [(a, true), (b, false)] => format!("{} implies {}", member(*b, true), member(*a, true)),
        [(a, false), (b, false)] => {
            format!("not ({} and {})", member(*a, true), member(*b, true))
        }
        [(a, true), (b, true)] => format!("{} or {}", member(*a, true), member(*b, true)),
        _ => {
            let (present, absent): (Vec<_>, Vec<_>) =
                clause.iter().partition(|(_, present)| *present);
            let all = |part: &[&(usize, bool)], join: &str| {
                part.iter()
                    .map(|(row, _)| member(*row, true))
                    .collect::<Vec<_>>()
                    .join(join)
            };
            // Parentheses only around more than one row.
            let side = |part: &[&(usize, bool)], join: &str| {
                if part.len() > 1 {
                    format!("({})", all(part, join))
                } else {
                    all(part, join)
                }
            };
            match (absent.is_empty(), present.is_empty()) {
                (true, _) => all(&present, " or "),
                (_, true) => format!("not ({})", all(&absent, " and ")),
                _ => format!(
                    "{} implies {}",
                    side(&absent, " and "),
                    side(&present, " or ")
                ),
            }
        }
    }
}

/// The most integers of `scope Int` that an integer variable is compared
/// with.
const INTS: i64 = 4;

/// The most CTIs blocked for one invariant, the most cubes looked at for
/// them, and the most cubes waiting behind one another.
const BLOCKS: usize = 16;
const OBLIGATIONS: usize = 64;
const DEPTH: usize = 8;

/// What a cube of rows is to the frame of the blocking search.
enum Block {
    /// No initial state is in it, and no step enters it.
    Closed,
    /// A step from the state of these rows enters it.
    Entered(Clause),
    /// An initial state is in it, or the solver gave no answer.
    Open,
}

/// A clause of one or two rows, each wanted present or absent.
type Clause = Vec<(usize, bool)>;

/// With `structured`, the rows whose values are records or sequences are
/// candidates too; without, only their relations' emptiness is.
///
/// With `block`, each invariant that the clauses do not show is shown, if
/// it can be, by blocking its CTIs: the rows of a CTI's state, less each
/// row whose absence keeps the blocked set closed, give one more clause.
pub fn strengthen(
    model: &idealis_model::Model,
    work: u32,
    structured: bool,
    block: bool,
) -> Option<Shown> {
    let mut encoder = Encoder::new(model);
    let pre = encoder.state("pre", None).ok()?;
    let post = encoder.state("post", Some(&pre)).ok()?;
    let (mut rows, groups, mut extra) = rows(model, &pre, &post, structured);
    // A relation, or a key's image, equal to a variable of the same atoms,
    // such as `First.pending = generation`: as rows it needs a clause of
    // three letters for each atom.
    for (index, left) in groups.iter().enumerate() {
        for right in &groups[index + 1..] {
            let (Some(left_cells), Some(right_cells)) = (&left.cells, &right.cells) else {
                continue;
            };
            if left.sort != right.sort
                || left.sort == idealis_model::BOOL
                || (left.keyed && right.keyed)
            {
                continue;
            }
            let (left, right) = if left.keyed {
                (left, right)
            } else {
                (right, left)
            };
            let values: BTreeSet<&String> = left_cells
                .iter()
                .chain(right_cells)
                .map(|cell| &cell.0)
                .collect();
            let side = |cells: &[(String, String, String)], value: &String, post: bool| {
                cells
                    .iter()
                    .find(|cell| &cell.0 == value)
                    .map_or("false".to_owned(), |cell| {
                        if post { cell.2.clone() } else { cell.1.clone() }
                    })
            };
            let equal = |post: bool| {
                and(values.iter().map(|value| {
                    format!(
                        "(= {} {})",
                        side(left_cells, value, post),
                        side(right_cells, value, post)
                    )
                }))
            };
            extra.push(Row {
                pre: equal(false),
                post: equal(true),
                holds: format!("{} = {}", left.text, right.text),
                fails: format!("{} != {}", left.text, right.text),
            });
        }
    }
    // Whether a relation, or a key's image, is empty: a lemma such as
    // `notified = true implies some favored` needs it as one letter, where
    // its rows would need a clause as long as the atoms are many.
    let memberships = rows.len();
    for group in groups {
        if group.pre.len() < 2 || group.sort == idealis_model::BOOL {
            continue;
        }
        rows.push(Row {
            pre: encoder.name(or(group.pre)),
            post: encoder.name(or(group.post)),
            holds: format!("some {}", group.text),
            fails: format!("no {}", group.text),
        });
    }
    // Single memberships are tried once: a later pass only repeats the
    // search, at seconds a round.
    let singles_only = rows.len() > ROWS;
    if rows.is_empty() || rows.len() > SINGLE_ROWS || (singles_only && (structured || block)) {
        return None;
    }
    // Comparisons only while they fit, so that a model searched before
    // without them is not given up.
    for row in extra
        .into_iter()
        .take_while(|_| !singles_only)
        .filter(|row| !block || !row.holds.contains(" = ") || row.holds.ends_with(char::is_numeric))
    {
        if rows.len() == ROWS {
            break;
        }
        // A solution gives values by name, so a comparison is named first.
        rows.push(Row {
            pre: encoder.name(row.pre),
            post: encoder.name(row.post),
            ..row
        });
    }
    let mut facts = Vec::new();
    for fact in &model.facts {
        facts.push(encoder.holds(fact, &pre).ok()?);
    }
    let mut init = Vec::new();
    for formula in &model.init {
        init.push(encoder.holds(formula, &pre).ok()?);
    }
    // The invariants expected to hold, each named before and after so that
    // a solution says which one broke.
    let mut invariants: Vec<(String, String, String)> = Vec::new();
    for (name, formula, assumed) in encode::invariants(model) {
        if !assumed {
            continue;
        }
        let (Ok(before), Ok(after)) = (encoder.holds(formula, &pre), encoder.holds(formula, &post))
        else {
            continue;
        };
        let before = encoder.name(before);
        let after = encoder.name(after);
        invariants.push((name.to_owned(), before, after));
    }
    let steps = encoder.steps(&pre, &post).ok()?;
    // Lemmas are sought for models whose evaluation cannot fail (#320).
    if encoder.faults() != "false" || steps.iter().any(|step| step.fault != "false") {
        return None;
    }
    let pre_mult = encoder.multiplicities(&pre);
    let post_mult = encoder.multiplicities(&post);
    let base = and([and(encoder.decls.facts.clone()), and(facts), pre_mult]);
    let step = or(steps
        .iter()
        .map(|step| and([step.guard.clone(), step.update.clone()])));
    let header = header(&encoder.decls.bools, &encoder.decls.ints);
    let script = |goal: String| format!("{header}(assert {goal})\n(check-sat)\n");

    let mut clauses = candidates(rows.len(), if singles_only { 1 } else { 2 });
    let mut kept: Vec<bool> = vec![true; invariants.len()];
    let holds = |clause: &Clause, after: bool| {
        or(clause.iter().map(|(row, present)| {
            let name = if after {
                &rows[*row].post
            } else {
                &rows[*row].pre
            };
            if *present {
                name.clone()
            } else {
                not(name.clone())
            }
        }))
    };
    let value = |solution: &rusmt::Solution, name: &str| {
        let bare = name.trim_matches('|');
        solution
            .booleans
            .get(bare)
            .or_else(|| solution.booleans.get(name))
            .copied()
    };
    // A clause or invariant whose variable the solution leaves out cannot
    // be judged; giving up keeps the answers sound.
    let satisfied = |solution: &rusmt::Solution, clause: &Clause, after: bool| {
        clause.iter().try_fold(false, |any, (row, present)| {
            let name = if after {
                &rows[*row].post
            } else {
                &rows[*row].pre
            };
            Some(any || value(solution, name)? == *present)
        })
    };
    for phase in [false, true] {
        let mut settled = false;
        for _ in 0..if singles_only { SINGLE_ROUNDS } else { ROUNDS } {
            let all = |after: bool| {
                and(clauses.iter().map(|clause| holds(clause, after)).chain(
                    invariants.iter().zip(&kept).filter(|(_, kept)| **kept).map(
                        |((_, before, after_name), _)| {
                            if after {
                                after_name.clone()
                            } else {
                                before.clone()
                            }
                        },
                    ),
                ))
            };
            let goal = if phase {
                and([
                    base.clone(),
                    all(false),
                    step.clone(),
                    post_mult.clone(),
                    not(all(true)),
                ])
            } else {
                and([base.clone(), and(init.clone()), not(all(false))])
            };
            let solution = match solve(&script(goal), work) {
                Solved::Unsat => {
                    settled = true;
                    break;
                }
                Solved::Sat(solution) => solution,
                Solved::Budget | Solved::Rejected(_) => return None,
            };
            let before = clauses.len() + kept.iter().filter(|kept| **kept).count();
            let mut judged = Vec::new();
            for clause in &clauses {
                judged.push(satisfied(&solution, clause, phase)?);
            }
            let mut index = 0;
            clauses.retain(|_| {
                index += 1;
                judged[index - 1]
            });
            for ((_, before_name, after_name), kept) in invariants.iter().zip(kept.iter_mut()) {
                if *kept {
                    *kept = value(&solution, if phase { after_name } else { before_name })?;
                }
            }
            if clauses.len() + kept.iter().filter(|kept| **kept).count() == before {
                return None;
            }
        }
        if !settled {
            return None;
        }
    }
    if block && !singles_only {
        let state = |cube: &Clause, after: bool| {
            and(cube.iter().map(|(row, present)| {
                let name = if after {
                    &rows[*row].post
                } else {
                    &rows[*row].pre
                };
                if *present {
                    name.clone()
                } else {
                    not(name.clone())
                }
            }))
        };
        let negated = |cube: &Clause| -> Clause {
            cube.iter().map(|(row, present)| (*row, !present)).collect()
        };
        // Once one is shown, its clauses may show one tried before.
        let mut progress = true;
        while progress {
            progress = false;
            for target in 0..invariants.len() {
                if kept[target] {
                    continue;
                }
                // The clauses and invariants assumed with the target, before or
                // after a step.
                let frame = |added: &[Clause], after: bool| {
                    and(clauses
                        .iter()
                        .chain(added)
                        .map(|clause| holds(clause, after))
                        .chain(
                            invariants
                                .iter()
                                .zip(&kept)
                                .enumerate()
                                .filter(|(index, (_, kept))| **kept || *index == target)
                                .map(|(_, ((_, before, after_name), _))| {
                                    if after {
                                        after_name.clone()
                                    } else {
                                        before.clone()
                                    }
                                }),
                        ))
                };
                // Whether no initial state is in the cube, and no step from the
                // frame outside the cube enters it; if one does, the rows of the
                // state it leaves.
                let blocks = |added: &[Clause], cube: &Clause| -> Block {
                    let initial = and([base.clone(), and(init.clone()), state(cube, false)]);
                    match solve(&script(initial), work) {
                        Solved::Unsat => {}
                        Solved::Sat(_) | Solved::Budget | Solved::Rejected(_) => {
                            return Block::Open;
                        }
                    }
                    let goal = and([
                        base.clone(),
                        frame(added, false),
                        not(state(cube, false)),
                        step.clone(),
                        post_mult.clone(),
                        state(cube, true),
                    ]);
                    match solve(&script(goal), work) {
                        Solved::Unsat => Block::Closed,
                        Solved::Sat(solution) => (0..rows.len())
                            .map(|row| Some((row, value(&solution, &rows[row].pre)?)))
                            .collect::<Option<Clause>>()
                            .map_or(Block::Open, Block::Entered),
                        Solved::Budget | Solved::Rejected(_) => Block::Open,
                    }
                };
                // The clauses hold initially, the target may not.
                let initial = and([
                    base.clone(),
                    and(init.clone()),
                    not(invariants[target].1.clone()),
                ]);
                if !matches!(solve(&script(initial), work), Solved::Unsat) {
                    continue;
                }
                let mut added: Vec<Clause> = Vec::new();
                let mut shown = false;
                let mut obligations = 0;
                'search: for _ in 0..BLOCKS {
                    let goal = and([
                        base.clone(),
                        frame(&added, false),
                        step.clone(),
                        post_mult.clone(),
                        not(frame(&added, true)),
                    ]);
                    let solution = match solve(&script(goal), work) {
                        Solved::Unsat => {
                            shown = true;
                            break;
                        }
                        Solved::Sat(solution) => solution,
                        Solved::Budget | Solved::Rejected(_) => break,
                    };
                    let Some(cube) = (0..rows.len())
                        .map(|row| Some((row, value(&solution, &rows[row].pre)?)))
                        .collect::<Option<Clause>>()
                    else {
                        break;
                    };
                    // A cube that a state outside enters is blocked after that
                    // state's cube, as in IC3; an initial one ends the search.
                    let mut stack = vec![cube];
                    while let Some(top) = stack.last() {
                        // A cube that a clause added since excludes is blocked.
                        if added.iter().any(|clause| {
                            clause
                                .iter()
                                .all(|(row, present)| top.contains(&(*row, !present)))
                        }) {
                            stack.pop();
                            continue;
                        }
                        obligations += 1;
                        if obligations > OBLIGATIONS {
                            break 'search;
                        }
                        match blocks(&added, top) {
                            Block::Closed => {
                                let mut cube = stack.pop().expect("a top");
                                // From the last rows, the emptiness and comparisons, so that
                                // the memberships, plainer to read, are what is left.
                                for index in (0..cube.len()).rev() {
                                    let mut trial = cube.clone();
                                    trial.remove(index);
                                    if matches!(blocks(&added, &trial), Block::Closed) {
                                        cube = trial;
                                    }
                                }
                                added.push(negated(&cube));
                            }
                            Block::Entered(before) if stack.len() < DEPTH => stack.push(before),
                            Block::Entered(_) | Block::Open => break 'search,
                        }
                    }
                }
                if shown {
                    clauses.extend(added);
                    kept[target] = true;
                    progress = true;
                }
            }
        }
    }
    // Most clauses left hold for reasons such as the multiplicities, and
    // would bury the few that the proof needs. Leaving out halves, then
    // quarters, down to single clauses keeps the set inductive; a subset
    // still holds initially. Unsure answers end the reduction early.
    let shown_after: Vec<String> = invariants
        .iter()
        .zip(&kept)
        .filter(|(_, kept)| **kept)
        .map(|((_, _, after), _)| after.clone())
        .collect();
    let shown_before: Vec<String> = invariants
        .iter()
        .zip(&kept)
        .filter(|(_, kept)| **kept)
        .map(|((_, before, _), _)| before.clone())
        .collect();
    let closed = |set: &[Clause]| {
        let before = and(set
            .iter()
            .map(|clause| holds(clause, false))
            .chain(shown_before.iter().cloned()));
        let after = and(set
            .iter()
            .map(|clause| holds(clause, true))
            .chain(shown_after.iter().cloned()));
        let goal = and([
            base.clone(),
            before,
            step.clone(),
            post_mult.clone(),
            not(after),
        ]);
        match solve(&script(goal), work) {
            Solved::Unsat => Some(true),
            Solved::Sat(_) => Some(false),
            Solved::Budget | Solved::Rejected(_) => None,
        }
    };
    // Two-row clauses are reduced first with the single memberships kept,
    // then the single memberships: what is left prefers single ones, which
    // read as plainer facts. Reducing both at once dropped the single ones
    // with the second half and kept two-row clauses that say the same.
    let (mut wide, rest): (Vec<Clause>, Vec<Clause>) =
        clauses.into_iter().partition(|clause| clause.len() > 2);
    let (mut pairs, mut singles): (Vec<Clause>, Vec<Clause>) =
        rest.into_iter().partition(|clause| clause.len() == 2);
    let mut solved = 0;
    let mut reduce = |removable: &mut Vec<Clause>, fixed: &[Clause]| {
        let mut chunk = removable.len().div_ceil(2).max(1);
        loop {
            let mut start = 0;
            while start < removable.len() {
                if solved == REDUCTIONS {
                    return;
                }
                solved += 1;
                let end = (start + chunk).min(removable.len());
                let trial: Vec<Clause> = removable[..start]
                    .iter()
                    .chain(&removable[end..])
                    .cloned()
                    .collect();
                let all: Vec<Clause> = trial.iter().chain(fixed).cloned().collect();
                match closed(&all) {
                    Some(true) => *removable = trial,
                    Some(false) => start = end,
                    None => return,
                }
            }
            if chunk == 1 {
                return;
            }
            chunk = chunk.div_ceil(2);
        }
    };
    let fixed: Vec<Clause> = singles.iter().chain(&pairs).cloned().collect();
    reduce(&mut wide, &fixed);
    let fixed: Vec<Clause> = singles.iter().chain(&wide).cloned().collect();
    reduce(&mut pairs, &fixed);
    let fixed: Vec<Clause> = pairs.iter().chain(&wide).cloned().collect();
    // Among thousands of rows, few are present, and removing the absent
    // ones a half at a time ran out of conditions before any went.
    if singles_only {
        let (absent, present): (Vec<Clause>, Vec<Clause>) = singles
            .iter()
            .cloned()
            .partition(|clause| matches!(clause.as_slice(), [(row, false)] if *row < memberships));
        if !absent.is_empty() {
            let all: Vec<Clause> = present.iter().chain(&fixed).cloned().collect();
            if closed(&all) == Some(true) {
                singles = present;
            }
        }
    }
    reduce(&mut singles, &fixed);
    let clauses: Vec<Clause> = singles.into_iter().chain(pairs).chain(wide).collect();
    let shown: BTreeSet<String> = invariants
        .iter()
        .zip(&kept)
        .filter(|(_, kept)| **kept)
        .map(|((name, _, _), _)| name.clone())
        .collect();
    if shown.is_empty() {
        return None;
    }
    let lemmas = clauses.iter().map(|clause| lemma(&rows, clause)).collect();
    Some(Shown {
        invariants: shown,
        lemmas,
    })
}

/// The rows of the variable relations between atoms whose membership is a
/// variable before and after the step.
/// The rows of a relation, or of one key of it, whose disjunction says it
/// is not empty.
struct Group {
    pre: Vec<String>,
    post: Vec<String>,
    text: String,
    /// The sort of its values, and whether it is a key's image.
    sort: String,
    keyed: bool,
    /// Each value's atom and its guards before and after, if every value
    /// is an atom.
    cells: Option<Vec<(String, String, String)>>,
}

/// Whether two values are the same row of a relation in two states: an
/// integer inside a value is a term of its state, `|pre.x.revision|` before
/// and `|post.x.revision|` after, and stands for the same slot.
fn same_slot(a: &Elem, b: &Elem) -> bool {
    match (a, b) {
        // The integers of a record key are literals, one key per value
        // (#385); other integers are terms of their state.
        (Elem::Int(_), Elem::Int(_)) => match (encode::constant(a), encode::constant(b)) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        },
        (Elem::Record(x, xs), Elem::Record(y, ys))
        | (Elem::Variant(x, xs), Elem::Variant(y, ys)) => {
            x == y && xs.len() == ys.len() && xs.iter().zip(ys).all(|(a, b)| same_slot(a, b))
        }
        (Elem::Sequence(xs), Elem::Sequence(ys)) => {
            xs.len() == ys.len() && xs.iter().zip(ys).all(|(a, b)| same_slot(a, b))
        }
        _ => a == b,
    }
}

fn rows(
    model: &idealis_model::Model,
    pre: &encode::State,
    post: &encode::State,
    structured: bool,
) -> (Vec<Row>, Vec<Group>, Vec<Row>) {
    let mut out = Vec::new();
    let mut extra = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    for relation in model.vars() {
        let (Some(before), Some(after)) = (
            pre.relations.get(&relation.name),
            post.relations.get(&relation.name),
        ) else {
            continue;
        };
        // An integer variable equal to each integer of `scope Int`, such as
        // `releaseCount = 0`: no comparison between two variables, whose
        // pairs would outnumber the rows.
        if let ([(_, before)], [(_, after)], Some((low, high))) =
            (before.0.as_slice(), after.0.as_slice(), model.scope.ints)
            && let ([Elem::Int(before)], [Elem::Int(after)]) = (before.as_slice(), after.as_slice())
            && high - low < INTS
        {
            for value in low..=high {
                let literal = encode::int_literal(value);
                extra.push(Row {
                    pre: format!("(= {before} {literal})"),
                    post: format!("(= {after} {literal})"),
                    holds: format!("{} = {value}", relation.name),
                    fails: format!("{} != {value}", relation.name),
                });
            }
            continue;
        }
        for (guard, tuple) in &before.0 {
            if !guard.starts_with('|') {
                continue;
            }
            let sorts: Vec<&str> = match &relation.shape {
                Shape::Unary { sig, .. } => vec![sig.as_str()],
                Shape::Binary { from, to, .. } => vec![from.as_str(), to.as_str()],
            };
            let Some((after_guard, _)) = after.0.iter().find(|(_, other)| {
                other.len() == tuple.len() && other.iter().zip(tuple).all(|(a, b)| same_slot(a, b))
            }) else {
                continue;
            };
            if !after_guard.starts_with('|') || after_guard == guard {
                continue;
            }
            let name = &relation.name;
            // Emptiness reads no value, so a relation of values with an
            // integer, which no membership can name, still has its letter.
            let group_text = match sorts.as_slice() {
                [_] => Some(name.clone()),
                [key, _] => text(model, key, &tuple[0]).map(|key| format!("{key}.{name}")),
                _ => None,
            };
            if let Some(text) = group_text {
                let cell = match tuple.last() {
                    Some(Elem::Atom(atom)) => {
                        Some((atom.clone(), guard.clone(), after_guard.clone()))
                    }
                    _ => None,
                };
                let group = match groups.iter().position(|group| group.text == text) {
                    Some(index) => &mut groups[index],
                    None => {
                        groups.push(Group {
                            pre: Vec::new(),
                            post: Vec::new(),
                            text,
                            sort: sorts[sorts.len() - 1].to_owned(),
                            keyed: sorts.len() == 2,
                            cells: Some(Vec::new()),
                        });
                        groups.last_mut().expect("pushed")
                    }
                };
                group.pre.push(guard.clone());
                group.post.push(after_guard.clone());
                match (cell, &mut group.cells) {
                    (Some(cell), Some(cells)) => cells.push(cell),
                    _ => group.cells = None,
                }
            }
            let atoms: Option<Vec<String>> = sorts
                .iter()
                .zip(tuple)
                .map(|(sort, elem)| text(model, sort, elem))
                .collect();
            let Some(atoms) = atoms else { continue };
            if !structured && tuple.iter().any(|elem| !matches!(elem, Elem::Atom(_))) {
                continue;
            }
            let (holds, fails) = if sorts == [idealis_model::BOOL] {
                // A Bool is a formula, not a set to be a member of; a comparison
                // beside `and` or `implies` would need parentheses.
                let (yes, no) = (name.clone(), format!("(not {name})"));
                if atoms[0] == "true" {
                    (yes, no)
                } else {
                    (no, yes)
                }
            } else {
                let member = if atoms.len() == 1 {
                    atoms[0].to_owned()
                } else {
                    format!("({})", atoms.join(" -> "))
                };
                (
                    format!("{member} in {name}"),
                    format!("{member} not in {name}"),
                )
            };
            out.push(Row {
                pre: guard.clone(),
                post: after_guard.clone(),
                holds,
                fails,
            });
        }
    }
    (out, groups, extra)
}

/// A value of `sort` in the model's syntax: an atom, a literal integer as a
/// record key holds (#385), or a record or a sequence of such values.
/// Values with other integers are not rows of finitely many.
fn text(model: &idealis_model::Model, sort: &str, elem: &Elem) -> Option<String> {
    match elem {
        Elem::Atom(atom) => Some(atom.clone()),
        Elem::Int(_) => encode::constant(elem).map(|value| value.to_string()),
        Elem::Record(name, values) => {
            let record = model.record(name)?;
            let fields: Option<Vec<String>> = record
                .fields
                .iter()
                .zip(values)
                .map(|((field, field_sort), value)| {
                    Some(format!("{field}: {}", text(model, field_sort, value)?))
                })
                .collect();
            Some(format!("{name} {{ {} }}", fields?.join(", ")))
        }
        Elem::Sequence(items) => {
            let sequence = model.sequence(sort)?;
            let items: Option<Vec<String>> = items
                .iter()
                .map(|item| text(model, &sequence.element, item))
                .collect();
            Some(format!("{sort}[{}]", items?.join(", ")))
        }
        _ => None,
    }
}

/// Every clause of one row, and with `width` 2 of two rows, with each
/// polarity.
fn candidates(rows: usize, width: usize) -> Vec<Clause> {
    let mut out: Vec<Clause> = vec![Vec::new()];
    let mut start = 0;
    for _ in 0..width {
        let end = out.len();
        for index in start..end {
            let first = out[index].last().map_or(0, |(row, _)| row + 1);
            for row in first..rows {
                for present in [true, false] {
                    let mut clause = out[index].clone();
                    clause.push((row, present));
                    out.push(clause);
                }
            }
        }
        start = end;
    }
    out.remove(0);
    out
}
