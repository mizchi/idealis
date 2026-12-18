//! The TLA+ lowering of membership in an integer range (#267).

fn guard_of(guard: &str, derive: &str) -> String {
    let model = idealis_model::parse(&format!(
        "model P {{
  rel k: one Nat
  var x: one Int
  {derive}
  fact {{ k = 6 }}
  init {{ x = 0 }}
  behavior step(d: Int) {{
    guard {{ {guard} }}
    update {{ x = d }}
  }}
  invariant Bound {{ x <= 33 }}
  scope Int = -1..33
}}\n"
    ))
    .unwrap();
    let (source, _) = idealis_model::to_tla(&model, "Bound").unwrap();
    source
        .lines()
        .find(|line| line.starts_with("a_step("))
        .unwrap()
        .to_owned()
}

/// Membership compares each element with the range's ends instead of
/// building every integer of the range on each evaluation.
#[test]
fn membership_in_a_range_compares_with_its_ends() {
    for (guard, derive) in [
        ("d in -k..k", ""),
        ("d in delta", "derive delta = -k..k"),
        ("d not in 0..k", ""),
        ("union(d, x) in -k..k", ""),
    ] {
        let action = guard_of(guard, derive);
        assert!(!action.contains(".."), "{guard}: {action}");
        assert!(action.contains("\\A v"), "{guard}: {action}");
    }
}

/// A range used as a set is still built.
#[test]
fn a_range_compared_as_a_set_is_built() {
    let action = guard_of("#(-k..k) = 13", "");
    assert!(action.contains(".."), "{action}");
}
