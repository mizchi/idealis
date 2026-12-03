use crate::Value;
use crate::ir::Scalar;
use crate::safety_values::{Arena, comparisons};
use std::cmp::Ordering;

const WIDE: u64 = 1_000_000_000;
const NARROW_WIDTH: usize = 16;
const WIDE_WIDTH: usize = 1024;
const INCOMPARABLE: &str = "Incomparable TLA values";

fn pair(arena: &mut Arena, first: i32, second: i32) -> Scalar {
    arena
        .tuple(vec![Scalar::Int(first), Scalar::Int(second)])
        .unwrap()
}

fn rows(arena: &mut Arena, from: i32, width: usize) -> Scalar {
    let members: Vec<Scalar> = (from..from + width as i32)
        .map(|index| pair(arena, index, index + 1))
        .collect();
    arena.set(members).unwrap()
}

fn tail(arena: &mut Arena, shared: Scalar, last: i32) -> Scalar {
    arena.tuple(vec![shared, Scalar::Int(last)]).unwrap()
}

fn calls<T>(operation: impl FnOnce() -> T) -> (T, (u64, u64)) {
    comparisons::take();
    let result = operation();
    (result, comparisons::take())
}

#[test]
fn total_of_two_tuples_sharing_a_wide_component_visits_five_values() {
    for width in [NARROW_WIDTH, WIDE_WIDTH] {
        let mut arena = Arena::new(WIDE);
        let shared = rows(&mut arena, 0, width);
        let (left, right) = (tail(&mut arena, shared, 1), tail(&mut arena, shared, 2));
        let (ordering, observed) = calls(|| arena.total(left, right));
        assert_eq!(ordering, Ordering::Less);
        assert_eq!(observed, (5, 0), "width {width}");
    }
}

#[test]
fn comparable_of_two_tuples_sharing_a_wide_component_visits_a_constant_number_of_values() {
    for width in [NARROW_WIDTH, WIDE_WIDTH] {
        let mut arena = Arena::new(WIDE);
        let shared = rows(&mut arena, 0, width);
        let (left, right) = (tail(&mut arena, shared, 1), tail(&mut arena, shared, 2));
        let (verdict, observed) = calls(|| arena.comparable(left, right));
        assert!(verdict.is_ok());
        assert_eq!(observed, (4, 5), "width {width}");
    }
}

fn building_a_set(width: usize) -> (u64, u64) {
    let mut arena = Arena::new(WIDE);
    let shared = rows(&mut arena, 0, width);
    let members: Vec<Scalar> = (1..=8)
        .rev()
        .map(|last| tail(&mut arena, shared, last))
        .collect();
    let (set, observed) = calls(|| arena.set(members));
    assert_eq!(arena.members(set.unwrap()).unwrap().len(), 8);
    observed
}

#[test]
fn building_a_set_of_tuples_sharing_a_wide_component_costs_the_same_at_any_width() {
    let narrow = building_a_set(NARROW_WIDTH);
    assert!(narrow.0 > 0 && narrow.1 > 0);
    assert_eq!(building_a_set(WIDE_WIDTH), narrow);
}

fn searching(width: usize, last: i32) -> (bool, (u64, u64)) {
    let mut arena = Arena::new(WIDE);
    let shared = rows(&mut arena, 0, width);
    let members: Vec<Scalar> = (1..=63)
        .map(|index| tail(&mut arena, shared, index * 2))
        .collect();
    let set = arena.set(members).unwrap();
    let value = tail(&mut arena, shared, last);
    calls(|| arena.contains(value, set).unwrap())
}

#[test]
fn searching_tuples_sharing_a_wide_component_costs_the_same_at_any_width() {
    for (last, expected) in [(40, true), (41, false)] {
        let (found, narrow) = searching(NARROW_WIDTH, last);
        assert_eq!(found, expected);
        assert!(narrow.0 > 0);
        assert_eq!(searching(WIDE_WIDTH, last), (expected, narrow), "{last}");
    }
}

#[test]
fn an_identical_value_is_equal_and_comparable_to_itself() {
    let mut arena = Arena::new(WIDE);
    let text = arena.string("a".into()).unwrap();
    let model = arena.data(&Value::ModelValue("M1".into())).unwrap();
    let shared = rows(&mut arena, 0, NARROW_WIDTH);
    let empty = arena.set(vec![]).unwrap();
    let nested = arena.set(vec![shared, empty]).unwrap();
    let record_keys = [
        arena.string("x".into()).unwrap(),
        arena.string("y".into()).unwrap(),
    ];
    let record = arena
        .function(vec![(record_keys[0], shared), (record_keys[1], text)])
        .unwrap();
    let with_tail = tail(&mut arena, shared, 1);
    let pool = [
        Scalar::Int(7),
        Scalar::Bool(true),
        text,
        model,
        empty,
        shared,
        nested,
        record,
        with_tail,
    ];
    for value in pool {
        assert_eq!(arena.total(value, value), Ordering::Equal);
        assert!(arena.comparable(value, value).is_ok());
    }
}

#[test]
fn a_difference_after_a_shared_component_is_still_ordered_and_refused() {
    let mut arena = Arena::new(WIDE);
    let shared = rows(&mut arena, 0, NARROW_WIDTH);
    let other = rows(&mut arena, 1, NARROW_WIDTH);
    let text = arena.string("a".into()).unwrap();
    let (one, two) = (tail(&mut arena, shared, 1), tail(&mut arena, shared, 2));
    assert_eq!(arena.total(one, two), Ordering::Less);
    assert_eq!(arena.total(two, one), Ordering::Greater);
    let (before, after) = (tail(&mut arena, shared, 1), tail(&mut arena, other, 1));
    assert_eq!(arena.total(shared, other), Ordering::Less);
    assert_eq!(arena.total(before, after), Ordering::Less);
    assert_eq!(arena.total(after, before), Ordering::Greater);

    let word = arena.tuple(vec![shared, text]).unwrap();
    assert_eq!(arena.total(one, word), Ordering::Less);
    let refused = arena.comparable(one, word).unwrap_err();
    assert_eq!(refused.message, INCOMPARABLE);
    let refused = arena.set(vec![one, word]).unwrap_err();
    assert_eq!(refused.message, INCOMPARABLE);
    let members = arena.set(vec![one, two]).unwrap();
    let refused = arena.contains(word, members).unwrap_err();
    assert_eq!(refused.message, INCOMPARABLE);
}
