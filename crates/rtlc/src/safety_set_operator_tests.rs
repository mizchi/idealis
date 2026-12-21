use crate::Value;
use crate::ir::{Expression, Scalar};
use crate::safety_expressions::EvalContext;
use crate::safety_values::{Arena, candidates};
use serde_json::json;

const WIDE: u64 = 1_000_000_000;
const RIGHT: usize = 1023;
const LEFT: usize = 64;
const PROBES: u64 = 10;

fn pair(arena: &mut Arena, first: i32, second: i32) -> Scalar {
    arena
        .tuple(vec![Scalar::Int(first), Scalar::Int(second)])
        .unwrap()
}

fn rows(arena: &mut Arena, from: i32, count: usize) -> Scalar {
    let members: Vec<Scalar> = (from..from + count as i32)
        .map(|index| pair(arena, index, index + 1))
        .collect();
    arena.set(members).unwrap()
}

fn operator(name: &str) -> Expression {
    serde_json::from_value(json!({
        "op": name,
        "left": {"op": "read", "slot": 0, "next": false},
        "right": {"op": "read", "slot": 1, "next": false},
    }))
    .unwrap()
}

fn operators() -> [(&'static str, Expression); 4] {
    ["cap", "difference", "cup", "subset-eq"].map(|name| (name, operator(name)))
}

fn evaluate<'p>(
    arena: &mut Arena<'p>,
    operators: &'p [(&str, Expression)],
    name: &str,
    left: Scalar,
    right: Scalar,
) -> (Scalar, u64) {
    let before = arena.work;
    let slots = [left, right];
    let (_, expression) = operators
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .unwrap();
    let result = expression
        .eval(EvalContext::new(&slots, &[]), arena)
        .unwrap();
    (result, arena.work - before)
}

fn examined_by_contains(arena: &mut Arena, value: Scalar, set: Scalar) -> (bool, u64) {
    candidates::take();
    let found = arena.contains(value, set).unwrap();
    (found, candidates::take())
}

#[test]
fn a_failed_lookup_in_a_perfect_search_tree_examines_one_candidate_per_level() {
    let mut arena = Arena::new(WIDE);
    let set = rows(&mut arena, 100, RIGHT);
    let below = pair(&mut arena, 5, 6);
    let above = pair(&mut arena, 5000, 5001);
    let between = pair(&mut arena, 500, 999);
    for value in [below, above, between] {
        assert_eq!(
            examined_by_contains(&mut arena, value, set),
            (false, PROBES)
        );
    }
}

#[test]
fn a_successful_lookup_examines_at_most_one_candidate_per_level() {
    let mut arena = Arena::new(WIDE);
    let set = rows(&mut arena, 100, RIGHT);
    let mut worst = 0;
    for index in 100..100 + RIGHT as i32 {
        let value = pair(&mut arena, index, index + 1);
        let (found, examined) = examined_by_contains(&mut arena, value, set);
        assert!(found);
        worst = worst.max(examined);
    }
    assert_eq!(worst, PROBES);
}

#[test]
fn strings_and_integers_use_the_same_search() {
    let mut arena = Arena::new(WIDE);
    let strings: Vec<Scalar> = (0..RIGHT)
        .map(|index| arena.string(format!("key-{index:05}")).unwrap())
        .collect();
    let strings = arena.set(strings).unwrap();
    let missing = arena.string("key-99999".into()).unwrap();
    assert_eq!(
        examined_by_contains(&mut arena, missing, strings),
        (false, PROBES)
    );
    let integers = arena
        .set(
            (0..RIGHT as i32)
                .map(|value| Scalar::Int(value * 2))
                .collect(),
        )
        .unwrap();
    assert_eq!(
        examined_by_contains(&mut arena, Scalar::Int(7), integers),
        (false, PROBES)
    );
}

#[test]
fn set_operators_examine_one_candidate_per_level_for_each_left_member() {
    let operators = operators();
    let mut arena = Arena::new(WIDE);
    let right = rows(&mut arena, 100, RIGHT);
    let left = rows(&mut arena, 5000, LEFT);
    for name in ["cap", "difference", "cup"] {
        candidates::take();
        evaluate(&mut arena, &operators, name, left, right);
        assert_eq!(candidates::take(), LEFT as u64 * PROBES, "{name}");
    }
    candidates::take();
    let (result, _) = evaluate(&mut arena, &operators, "subset-eq", left, right);
    assert_eq!(result, Scalar::Bool(false));
    assert_eq!(candidates::take(), PROBES);
}

#[test]
fn set_operators_charge_their_own_work_and_each_differing_comparison() {
    let operators = operators();
    let mut arena = Arena::new(WIDE);
    let right = rows(&mut arena, 100, RIGHT);
    let left = rows(&mut arena, 5000, LEFT);
    let overlapping = rows(&mut arena, 100 + 900, LEFT);
    let cells: Vec<(&str, Scalar, Scalar, u64)> = vec![
        ("cap", left, right, WORK_CAP_DISJOINT),
        ("difference", left, right, WORK_DIFFERENCE_DISJOINT),
        ("cup", left, right, WORK_CUP_DISJOINT),
        ("subset-eq", left, right, WORK_SUBSET_DISJOINT),
        ("cap", overlapping, right, WORK_CAP_OVERLAPPING),
        ("subset-eq", overlapping, right, WORK_SUBSET_OVERLAPPING),
    ];
    for (name, left, right, work) in cells {
        assert_eq!(
            evaluate(&mut arena, &operators, name, left, right).1,
            work,
            "{name}"
        );
    }
}

// Each probe that meets a different pair spends one step for the first
// position, where the pairs differ, on top of the operator's own work (65, 64,
// 65, 1, 64, 64 before comparisons were counted).
const WORK_CAP_DISJOINT: u64 = 65 + LEFT as u64 * PROBES;
const WORK_DIFFERENCE_DISJOINT: u64 = 64 + LEFT as u64 * PROBES;
const WORK_CUP_DISJOINT: u64 = 65 + LEFT as u64 * PROBES;
const WORK_SUBSET_DISJOINT: u64 = 1 + PROBES;
const WORK_CAP_OVERLAPPING: u64 = 577;
const WORK_SUBSET_OVERLAPPING: u64 = 577;

#[test]
fn a_model_value_in_the_value_store_keeps_the_linear_scan() {
    let mut arena = Arena::new(WIDE);
    arena.data(&Value::ModelValue("M1".into())).unwrap();
    let set = rows(&mut arena, 100, RIGHT);
    let missing = pair(&mut arena, 5, 6);
    assert_eq!(
        examined_by_contains(&mut arena, missing, set),
        (false, RIGHT as u64)
    );
}

#[test]
fn a_model_value_in_the_base_store_keeps_the_linear_scan_in_a_fork() {
    use crate::safety_work::WorkBudget;
    let mut base = Arena::new(WIDE);
    base.data(&Value::ModelValue("M1".into())).unwrap();
    let budget = WorkBudget::new(WIDE, 1);
    let mut fork = base.fork(&budget, 0);
    let set = rows(&mut fork, 100, RIGHT);
    let missing = pair(&mut fork, 5, 6);
    assert_eq!(
        examined_by_contains(&mut fork, missing, set),
        (false, RIGHT as u64)
    );
}

#[test]
fn a_value_of_another_rank_is_refused_at_the_first_candidate() {
    let mut arena = Arena::new(WIDE);
    let set = rows(&mut arena, 100, RIGHT);
    let text = arena.string("a".into()).unwrap();
    for value in [text, Scalar::Int(3), Scalar::Bool(true)] {
        candidates::take();
        let error = arena.contains(value, set).unwrap_err();
        assert_eq!(error.message, "Incomparable TLA values");
        assert_eq!(candidates::take(), 1);
    }
}

#[test]
fn a_typed_model_value_is_refused_at_the_first_candidate() {
    let mut arena = Arena::new(WIDE);
    let typed = arena.data(&Value::ModelValue("t_1".into())).unwrap();
    let set = arena.set(vec![Scalar::Int(1), Scalar::Int(2)]).unwrap();
    candidates::take();
    let error = arena.contains(typed, set).unwrap_err();
    assert_eq!(error.message, "Incomparable typed model values");
    assert_eq!(candidates::take(), 1);
}

fn reference(arena: &mut Arena, value: Scalar, set: Scalar) -> Result<bool, String> {
    let members = arena.members(set).map_err(|error| error.message)?;
    for member in members {
        if arena.equal(value, member).map_err(|error| error.message)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn every_lookup_matches_the_linear_scan(
    arena: &mut Arena,
    pool: &[Scalar],
) -> (usize, usize, usize) {
    let (mut hits, mut misses, mut refusals) = (0, 0, 0);
    for mask in 0u32..(1 << pool.len()) {
        let members: Vec<Scalar> = pool
            .iter()
            .enumerate()
            .filter(|(index, _)| mask >> index & 1 == 1)
            .map(|(_, value)| *value)
            .collect();
        let Ok(set) = arena.set(members) else {
            continue;
        };
        for value in pool {
            let expected = reference(arena, *value, set);
            let observed = arena.contains(*value, set).map_err(|error| error.message);
            assert_eq!(observed, expected, "mask {mask:#b}");
            match expected {
                Ok(true) => hits += 1,
                Ok(false) => misses += 1,
                Err(_) => refusals += 1,
            }
        }
    }
    (hits, misses, refusals)
}

#[test]
fn lookups_in_every_comparable_set_of_tuples_match_the_linear_scan() {
    let mut arena = Arena::new(WIDE);
    let a = arena.string("a".into()).unwrap();
    let b = arena.string("b".into()).unwrap();
    let one = arena.tuple(vec![Scalar::Int(1)]).unwrap();
    let text = arena.tuple(vec![a]).unwrap();
    let mut pool = vec![a, Scalar::Int(5), arena.tuple(vec![]).unwrap()];
    for (first, second) in [(1, 2), (2, 3), (3, 1), (0, 0)] {
        pool.push(pair(&mut arena, first, second));
    }
    for (first, second) in [(1, a), (2, a), (1, b)] {
        pool.push(arena.tuple(vec![Scalar::Int(first), second]).unwrap());
    }
    pool.push(arena.tuple(vec![one, Scalar::Int(2)]).unwrap());
    pool.push(arena.tuple(vec![text, Scalar::Int(2)]).unwrap());
    pool.push(
        arena
            .tuple(vec![Scalar::Int(1), Scalar::Int(2), Scalar::Int(3)])
            .unwrap(),
    );
    let (hits, misses, refusals) = every_lookup_matches_the_linear_scan(&mut arena, &pool);
    assert_eq!((hits, misses, refusals), (898, 898, 1454));
}

#[test]
fn lookups_in_every_comparable_set_of_sets_match_the_linear_scan() {
    let mut arena = Arena::new(WIDE);
    let a = arena.string("a".into()).unwrap();
    let b = arena.string("b".into()).unwrap();
    let mut pool = vec![arena.set(vec![]).unwrap(), a, Scalar::Bool(false)];
    for members in [
        vec![Scalar::Int(1)],
        vec![Scalar::Int(2)],
        vec![Scalar::Int(1), Scalar::Int(2)],
        vec![Scalar::Int(1), Scalar::Int(3)],
        vec![a],
        vec![b],
        vec![a, b],
    ] {
        pool.push(arena.set(members).unwrap());
    }
    let nested = arena.set(vec![pool[3], pool[4]]).unwrap();
    pool.push(nested);
    let text = arena.set(vec![pool[7]]).unwrap();
    pool.push(text);
    let (hits, misses, refusals) = every_lookup_matches_the_linear_scan(&mut arena, &pool);
    assert_eq!((hits, misses, refusals), (254, 254, 668));
}

#[test]
fn lookups_with_model_values_match_the_linear_scan() {
    let mut arena = Arena::new(WIDE);
    let mut pool = vec![Scalar::Int(1), Scalar::Int(2)];
    for name in ["a_1", "b", "d", "t_1", "u_1"] {
        let value = arena.data(&Value::ModelValue(name.into())).unwrap();
        pool.push(value);
        pool.push(arena.tuple(vec![value]).unwrap());
    }
    pool.push(arena.tuple(vec![Scalar::Int(1)]).unwrap());
    let (hits, misses, refusals) = every_lookup_matches_the_linear_scan(&mut arena, &pool);
    assert_eq!((hits, misses, refusals), (4532, 2492, 20848));
}

#[cfg(not(target_arch = "wasm32"))]
mod worker_record_sets {
    use super::{Arena, EvalContext, Expression, Scalar, WIDE, json};
    use crate::safety_work::WorkBudget;

    fn record(arena: &mut Arena, field: &str, number: i32, value: Scalar) -> Scalar {
        let a = arena.string("a".into()).unwrap();
        let b = arena.string(field.into()).unwrap();
        arena
            .function(vec![(a, Scalar::Int(number)), (b, value)])
            .unwrap()
    }

    #[test]
    fn union_membership_checks_the_later_field_in_parent_and_worker_records() {
        let expression: Expression = serde_json::from_value(json!({
            "op": "function-in",
            "left": {"op": "read", "slot": 0, "next": false},
            "right": {
                "op": "cup",
                "left": {"op": "read", "slot": 1, "next": false},
                "right": {"op": "read", "slot": 2, "next": false},
            },
        }))
        .unwrap();
        let mut root = Arena::new(WIDE);
        let first = record(&mut root, "b", 1, Scalar::Int(7));
        let left = root.set(vec![first]).unwrap();
        let budget = WorkBudget::new(WIDE, 2);
        let mut worker = root.fork(&budget, 0);
        let second = record(&mut worker, "b", 2, Scalar::Bool(true));
        let right = worker.set(vec![second]).unwrap();
        let slots = [first, left, right];
        for _ in 0..2 {
            let error = expression
                .eval(EvalContext::new(&slots, &[]), &mut worker)
                .expect_err("union accepted inconsistent field kinds");
            assert_eq!(error.message, "Incomparable TLA values in record fields");
        }
    }

    #[test]
    fn a_different_layout_first_does_not_hide_a_later_conflict() {
        let mut root = Arena::new(WIDE);
        let other = record(&mut root, "c", 0, Scalar::Bool(true));
        let first = record(&mut root, "b", 1, Scalar::Int(7));
        let budget = WorkBudget::new(WIDE, 2);
        let mut worker = root.fork(&budget, 1);
        let second = record(&mut worker, "b", 2, Scalar::Bool(true));
        let error = worker
            .set(vec![second, first, other])
            .expect_err("set accepted inconsistent field kinds");
        assert_eq!(error.message, "Incomparable TLA values in record fields");
    }

    #[test]
    fn consistent_records_can_mix_with_a_different_layout() {
        let mut root = Arena::new(WIDE);
        let other = record(&mut root, "c", 0, Scalar::Bool(true));
        let first = record(&mut root, "b", 1, Scalar::Int(7));
        let budget = WorkBudget::new(WIDE, 2);
        let mut worker = root.fork(&budget, 0);
        let second = record(&mut worker, "b", 2, Scalar::Int(9));
        let result = worker.set(vec![second, first, other]).unwrap();
        assert_eq!(worker.members(result).unwrap(), vec![other, first, second]);
    }

    #[test]
    fn conflicting_fields_are_rejected_when_both_records_are_local() {
        let mut root = Arena::new(WIDE);
        let first = record(&mut root, "b", 1, Scalar::Int(7));
        let second = record(&mut root, "b", 2, Scalar::Bool(true));
        let error = root.set(vec![second, first]).unwrap_err();
        assert_eq!(error.message, "Incomparable TLA values in record fields");
    }
}
