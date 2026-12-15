//! The TLA+ lowering of `closure` and `reachableFrom` builds each level of
//! the fixpoint from the one before it. rtlc evaluates a LET definition each
//! time it is referenced, so a level must read the previous one once: a
//! level that reads it once per element costs exponential work in the number
//! of levels (issue #287).

/// A chain over eight nodes: three doublings for `closure`, eight levels for
/// `reachableFrom`, and states whose relations grow along the chain.
const CHAIN: &str = "model ChainCost
enum Node = N1 | N2 | N3 | N4 | N5 | N6 | N7 | N8
rel next: Node -> lone Node
fact { next = (N1 -> N2) + (N2 -> N3) + (N3 -> N4) + (N4 -> N5) + (N5 -> N6) + (N6 -> N7) + (N7 -> N8) }
var seen: set Node
var edges: Node -> set Node
init { seen = N1, no edges }
behavior grow(node: Node) {
  guard { node in seen.closure(next) - seen }
  update {
    seen = seen + node
    edges = edges + (node -> node.next)
  }
}
invariant SeenFollowsTheChain {
  seen in reachableFrom(N1, next)
}
invariant EdgesStayOnTheChain {
  seen.closure(edges) in seen.closure(next)
}
reachable AllSeen {
  seen = Node
}
scope steps = 9";

/// rtlc's verdict and work on the lowering of one check.
fn explicit(model: &idealis_model::Model, check: &str, max_work: u64) -> (bool, String, u64) {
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
            max_states: 100_000,
            max_work,
            max_temporal_nodes: None,
        })
        .unwrap_or_else(|error| panic!("{check}: {error:?}"));
    (result.violation.is_some(), result.status, result.work)
}

#[test]
fn closure_levels_cost_work_linear_in_their_number() {
    let model = idealis_model::parse(CHAIN).unwrap();
    let reference = idealis_model::reference::analyze(&model, 100_000);
    for (check, verdict) in model.checks.iter().zip(&reference.verdicts) {
        use idealis_model::reference::Outcome;
        let reachable = check.kind == idealis_model::CheckKind::Reachable;
        let expected = if reachable {
            Outcome::Reachable { depth: 7 }
        } else {
            Outcome::Holds
        };
        assert_eq!(verdict.outcome, expected, "{}", check.name);
        // Each level reading the previous one per element spent 2^30 work on
        // 24 of the 128 states; read once, the whole search takes under 2^21.
        let (found, status, work) = explicit(&model, &check.name, 1 << 21);
        assert_eq!(
            found, reachable,
            "{}: {status} after {work} work",
            check.name
        );
        if !reachable {
            assert_eq!(status, "complete", "{}: {work} work", check.name);
        }
    }
}
