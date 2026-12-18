//! A `rel` whose value a fact or config pin fixes costs the explicit checker
//! no more than the same constant written with `derive` (issue #244). A var
//! initialised from such a rel (`init { target = base }`) is bound to the
//! rel's value instead of enumerating every subset of its domain.

const BODY: &str = "var target: one Nat
var actual: one Nat
var day: one Nat
init { target = base, actual = 0, day = 0 }
behavior deliver(d: Nat) {
  guard { day < days, d >= 1, d <= step, actual + d <= target }
  update { actual = actual + d }
}
behavior nextDay() {
  guard { day < days }
  update {
    day = day + 1
    target = target + step
  }
}
invariant Bounded { actual <= base + step * day }
invariant Small { target <= 4 }
";

fn derived() -> idealis_model::Model {
    let source = format!(
        "model Pinned {{\nderive base = 2\nderive step = 2\nderive days = 3\n{BODY}\
         config c {{ scope Int = 0..13 }}\n}}\n"
    );
    idealis_model::parse(&source)
        .unwrap()
        .configured("c")
        .unwrap()
}

fn pinned() -> idealis_model::Model {
    let source = format!(
        "model Pinned {{\nrel base: one Nat\nrel step: one Nat\nrel days: one Nat\n{BODY}\
         config c {{ base = 2, step = 2, days = 3, scope Int = 0..13 }}\n}}\n"
    );
    idealis_model::parse(&source)
        .unwrap()
        .configured("c")
        .unwrap()
}

struct Run {
    status: String,
    violated: bool,
    states: usize,
    depth: Option<usize>,
    work: u64,
}

fn explicit(model: &idealis_model::Model, check: &str) -> Run {
    let (source, config) = idealis_model::to_tla(model, check).unwrap();
    let program = idealis_core::compile_tla_with_options(
        &source,
        &config,
        idealis_core::CompileOptions {
            irVersion: idealis_core::IrVersion::V2,
        },
    )
    .unwrap_or_else(|error| panic!("{check}: {error:?}\n{source}"));
    let result = program
        .check(idealis_core::SafetyBounds {
            max_depth: 1_000,
            max_states: 1_000_000,
            max_work: 100_000_000,
            max_temporal_nodes: None,
        })
        .unwrap_or_else(|error| panic!("{check}: {error:?}"));
    Run {
        status: result.status,
        violated: result.violation.is_some(),
        states: result.states,
        depth: result.violation.as_ref().map(|v| v.trace.len()),
        work: result.work,
    }
}

#[test]
fn pinned_constants_cost_no_more_than_derived_ones() {
    let (derived, pinned) = (derived(), pinned());
    for (check, violated) in [("Bounded", false), ("Small", true)] {
        let base = explicit(&derived, check);
        let run = explicit(&pinned, check);
        assert_eq!(base.violated, violated, "{check}");
        assert_eq!(run.violated, violated, "{check}");
        if !violated {
            assert_eq!(
                (base.status.as_str(), run.status.as_str()),
                ("complete", "complete")
            );
        }
        // The pinned rels are state variables that never change, so the
        // reachable states and the counterexample depth are the same.
        assert_eq!(run.states, base.states, "{check}");
        assert_eq!(run.depth, base.depth, "{check}");
        // Enumerating `SUBSET 0..13` for `target` cost about 70 times the
        // derived model's work; allow twice.
        assert!(
            run.work <= base.work * 2,
            "{check}: pinned {} work, derived {}",
            run.work,
            base.work
        );
    }
}

#[test]
fn a_var_initialised_from_a_pinned_rel_is_not_enumerated() {
    let (source, _) = idealis_model::to_tla(&pinned(), "Bounded").unwrap();
    let init = source
        .lines()
        .find(|line| line.starts_with("Init =="))
        .unwrap();
    assert!(!init.contains("SUBSET"), "{init}");
    assert!(init.contains("r_target = {2}"), "{init}");
    // The pin itself is still checked.
    assert!(init.contains("(r_target = r_base)"), "{init}");
}

/// A model whose `total` update reads one `select` through a `let` binding,
/// `uses` times. The bindings are substituted before lowering.
fn repeated(uses: usize) -> idealis_model::Model {
    let total = vec!["#s"; uses].join(" + ");
    let correction = (uses > 1).then(|| format!(" - {}", vec!["#s"; uses - 1].join(" - ")));
    let source = format!(
        "model Repeated {{
  enum Item = A | B | C | D
  rel weight: Item -> one Nat
  fact {{ A.weight = 1, B.weight = 2, C.weight = 3, D.weight = 4 }}
  var pub: set Item
  var total: one Nat
  init {{ no pub, total = 0 }}
  behavior publish(m: Item) {{
    guard {{ m not in pub }}
    update {{
      let s = select(k: Item | k.weight < m.weight and k in pub)
      pub = pub + m
      total = {total}{correction}
    }}
  }}
  invariant Bounded {{ total <= 3 }}
  scope Int = 0..8
}}\n",
        correction = correction.unwrap_or_default()
    );
    idealis_model::parse(&source).unwrap()
}

#[test]
fn an_expression_an_update_repeats_is_evaluated_once() {
    let once = explicit(&repeated(1), "Bounded");
    let thrice = explicit(&repeated(3), "Bounded");
    assert_eq!((once.status.as_str(), once.violated), ("complete", false));
    assert_eq!(
        (thrice.status.as_str(), thrice.violated),
        ("complete", false)
    );
    assert_eq!(thrice.states, once.states);
    // Substituted three times, the select cost about three times the work.
    assert!(
        thrice.work * 10 <= once.work * 13,
        "three uses {} work, one use {}",
        thrice.work,
        once.work
    );
}

#[test]
fn an_expression_that_reads_a_bound_variable_is_not_shared() {
    // `k.weight` repeats inside the select, but `k` is bound there.
    let (source, _) = idealis_model::to_tla(&repeated(3), "Bounded").unwrap();
    let action = source
        .lines()
        .skip_while(|line| !line.starts_with("a_publish"))
        .take_while(|line| !line.starts_with("TypeOK"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(action.contains("LET "), "{action}");
    let definitions = action.split(" IN ").next().unwrap();
    // `m.weight` is shared; `k.weight` stays inside the select.
    assert!(
        definitions
            .lines()
            .any(|line| line.contains(" == {t") && line.contains("{p_m}")),
        "{definitions}"
    );
    assert!(
        !definitions
            .lines()
            .any(|line| line.contains(" == {t") && line.contains("{v_k}")),
        "{definitions}"
    );
    assert_eq!(
        definitions.matches("{v_k \\in s_Item").count(),
        1,
        "{definitions}"
    );
}

/// A `const` (#319) is a rel that every config pins: TLA+ binds the pinned
/// value in `Init` and Alloy states it as a fact, as for a pinned rel.
#[test]
fn a_const_lowers_with_its_pinned_value() {
    let source = "model Limited {
  const limit: one Nat
  var n: one Nat
  init { n = 0 }
  behavior step() { guard { n < limit } update { n = n + 1 } }
  invariant Within { n <= limit }
  config two { limit = 2, scope Int = 0..2 }
}\n";
    let constant = idealis_model::parse(source)
        .unwrap()
        .configured("two")
        .unwrap();
    let rel = idealis_model::parse(&source.replace("const limit", "rel limit"))
        .unwrap()
        .configured("two")
        .unwrap();
    let (tla, _) = idealis_model::to_tla(&constant, "Within").unwrap();
    assert!(tla.contains("r_limit = {2}"), "{tla}");
    assert_eq!(tla, idealis_model::to_tla(&rel, "Within").unwrap().0);
    // Alloy has no integers here; a const of atoms is a pinned fact.
    let atoms = "model Owned {
  enum Actor = A1 | A2
  const owner: one Actor
  var held: set Actor
  init { no held }
  behavior take(a: Actor) { guard { a = owner } update { held = held + a } }
  invariant OnlyOwner { held in owner }
  config first { owner = A1 }
}\n";
    let constant = idealis_model::parse(atoms)
        .unwrap()
        .configured("first")
        .unwrap();
    let rel = idealis_model::parse(&atoms.replace("const owner", "rel owner"))
        .unwrap()
        .configured("first")
        .unwrap();
    let alloy = idealis_model::to_alloy(&constant);
    assert!(
        alloy.contains("fact { ((World.r_owner) = e_A1) }"),
        "{alloy}"
    );
    assert_eq!(alloy, idealis_model::to_alloy(&rel));
}
