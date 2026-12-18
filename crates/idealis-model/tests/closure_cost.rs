//! The TLA+ lowering of `closure` and `reachableFrom` builds each level of
//! the fixpoint from the one before it. rtlc evaluates a LET definition each
//! time it is referenced, so a level must read the previous one once: a
//! level that reads it once per element costs work exponential in the
//! number of levels (issue #287).

/// Two states over `nodes` nodes, of which four are linked: the relation and
/// the answers stay the same while the number of levels grows with the
/// enum (one level per node for `reachableFrom`, one doubling per power of
/// two for `closure`).
fn levels(nodes: usize) -> idealis_model::Model {
    let names: Vec<String> = (1..=nodes).map(|node| format!("N{node}")).collect();
    idealis_model::parse(&format!(
        "model Levels {{
         enum Node = {}
         var r: Node -> lone Node
         init {{ r = (N1 -> N2) + (N2 -> N3) }}
         behavior toggle() {{
           update {{ r = if {{ (N3 -> N4) in r }} then r - (N3 -> N4) else r + (N3 -> N4) }}
         }}
         invariant Reach {{ reachableFrom(N1, r) in N1 + N2 + N3 + N4 }}
         invariant Closure {{ N1.closure(r) in N2 + N3 + N4 }}
         invariant Plain {{ N1.r in N2 + N3 + N4 }}\n}}",
        names.join(" | ")
    ))
    .unwrap()
}

/// rtlc's status and work on the lowering of one check.
fn explicit(model: &idealis_model::Model, check: &str, max_work: u64) -> (String, u64) {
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
            max_states: 1_000,
            max_work,
            max_temporal_nodes: None,
        })
        .unwrap_or_else(|error| panic!("{check}: {error:?}"));
    (result.status, result.work)
}

/// The work a check spends on its fixpoint: its search's work less that of
/// `Plain`, which reads the relation without one. Both searches visit the
/// same two states, and the rest of their work (the type invariant over
/// every pair of nodes) grows with the enum alike.
fn fixpoint_work(model: &idealis_model::Model, check: &str) -> u64 {
    let (status, work) = explicit(model, check, BUDGET);
    assert_eq!(status, "complete", "{check}: {work} work");
    let (status, plain) = explicit(model, "Plain", BUDGET);
    assert_eq!(status, "complete", "Plain: {plain} work");
    work - plain
}

const BUDGET: u64 = 1 << 24;

/// Read once per level, doubling the levels doubles the fixpoint's work
/// (for `reachableFrom`, one level per node) or adds one doubling (for
/// `closure`): 203 to 403 and 280 to 385 work. Read once per element (the
/// lowering before #287), `closure` went from 3,355 to 24,759 and
/// `reachableFrom` from 294,255 to more than 2^24.
#[test]
fn doubling_the_levels_at_most_triples_the_fixpoint_work() {
    let (small, large) = (levels(8), levels(16));
    for check in ["Reach", "Closure"] {
        let (before, after) = (fixpoint_work(&small, check), fixpoint_work(&large, check));
        assert!(
            after <= 3 * before,
            "{check}: {before} work for 8 nodes, {after} for 16"
        );
        assert!(after <= 1 << 14, "{check}: {after} work for 16 nodes");
    }
}
