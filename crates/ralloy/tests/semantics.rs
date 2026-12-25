use ralloy::{CheckStatus, Instance, Model, Status};
use std::collections::BTreeMap;

fn analyze(source: &str) -> ralloy::Analysis {
    Model::parse(source).unwrap().analyze(0, 2_000_000).unwrap()
}

#[test]
fn conditional_relations_match_in_the_enumerator_and_sat() {
    let model = Model::parse(
        "one sig A, B {} sig C {}
         check { (some C implies A else B) + A = (some C implies A else A + B) }
           for 1 but 0 Int
         check { (some C implies A -> B else none -> none) = A -> B }
           for 1 but 0 Int
         check { (some C implies A else (no C implies B else A)) = (some C implies A else B) }
           for 1 but 0 Int
         check { (some C implies no C implies A else B else A) = (some C implies B else A) }
           for 1 but 0 Int
         check { (some C implies some A else some B) } for 1 but 0 Int
         check { (some C implies #A else #B) = 1 } for 1 but 3 Int",
    )
    .unwrap();
    for (index, status) in [
        Status::NoCounterexample,
        Status::Counterexample,
        Status::NoCounterexample,
        Status::NoCounterexample,
        Status::NoCounterexample,
        Status::NoCounterexample,
    ]
    .into_iter()
    .enumerate()
    {
        for use_sat in [false, true] {
            let result = model
                .analyze_backend(index, 2_000_000, use_sat)
                .unwrap()
                .unwrap();
            assert_eq!(result.status, status, "command {index}, SAT {use_sat}");
            if let Some(instance) = result.instance {
                assert_eq!(
                    model
                        .check_instance(index, &instance, 2_000_000)
                        .unwrap()
                        .status,
                    CheckStatus::Mismatch
                );
            }
        }
    }
    assert!(Model::parse("sig A {} run { some (some A implies A else A -> A) }").is_err());
}

#[test]
fn directed_cycle_yields_a_concrete_counterexample() {
    let result = analyze(
        "sig Node { edge: set Node } fact { no iden & edge } assert Acyclic { no iden & ^edge } check Acyclic for 2 but exactly 2 Node, 0 Int",
    );
    assert_eq!(result.status, Status::Counterexample);
    let instance = result.instance.unwrap();
    assert_eq!(instance.signatures["Node"].len(), 2);
    assert_eq!(instance.fields["edge"].len(), 2);
}

#[test]
fn exhaustive_checks_distinguish_inconsistent_facts() {
    assert_eq!(analyze("sig N { r: set N } fact { no iden & ^r } assert Safe { all n: N | n not in n.^r } check Safe for 2 but 0 Int").status, Status::NoCounterexample);
    assert_eq!(
        analyze("sig A {} fact { some A no A } assert Safe { no A } check Safe for 2 but 0 Int")
            .status,
        Status::NoInstance
    );
}

#[test]
fn default_field_multiplicity_and_empty_quantifiers_match_alloy() {
    assert_eq!(
        analyze("one sig A { r: A } run { no r } for 0 but 0 Int").status,
        Status::NoInstance
    );
    assert_eq!(
        analyze("sig A {} run { all x: A | x in A } for 0 but 0 Int").status,
        Status::Instance
    );
    assert_eq!(
        analyze("sig A {} run { one x,y: A | x = y } for 1 but exactly 1 A, 0 Int").status,
        Status::Instance
    );
    assert_eq!(
        analyze("sig A {} run { one disj x,y: A | x in A } for 2 but exactly 2 A, 0 Int").status,
        Status::NoInstance
    );
}

#[test]
fn scopes_and_builtin_integers_are_explicit() {
    assert_eq!(
        analyze("sig A {} run { no Int } for 0").status,
        Status::NoInstance
    );
    assert_eq!(
        analyze("sig A {} run { no univ } for 0 but 0 Int").status,
        Status::Instance
    );
    assert_eq!(
        analyze("one sig A {} run { some A } for 0 but 0 Int").status,
        Status::Instance
    );
    assert_eq!(
        analyze("lone sig A {} run { some A } for 0 but 0 Int").status,
        Status::Instance
    );
}

#[test]
fn relation_algebra_and_predicate_calls_work() {
    assert_eq!(analyze("sig N { r: set N } pred P { some r r = ~r r.r in r + iden } run P for 2 but exactly 2 N, 0 Int").status, Status::Instance);
    assert_eq!(
        analyze("sig N { r: set N } assert Id { all n: N | n in n.*r } check Id for 2 but 0 Int")
            .status,
        Status::NoCounterexample
    );
    assert_eq!(
        analyze("sig N { r: set N } assert Empty { no r - (N -> N) } check Empty for 2 but 0 Int")
            .status,
        Status::NoCounterexample
    );
}

#[test]
fn empty_relations_preserve_arity() {
    assert_eq!(
        analyze("sig N { r: set N } run { r = (none -> none) no ^(none -> none) no (none + none) } for 1 but 0 Int")
            .status,
        Status::Instance
    );
}

#[test]
fn budget_and_unsupported_input_never_become_success() {
    let model = Model::parse("sig N { r: set N } run { some r } for 2 but 0 Int").unwrap();
    let result = model.analyze(0, 0).unwrap();
    assert_eq!(result.status, Status::Unknown);
    assert!(result.instance.is_none());
    for source in [
        "var sig A {} run {} for exactly 2 A",
        "open util/ordering[A] sig A {} run {}",
        "sig A {} pred P { P } run {}",
        "sig A {} fact { A } run {}",
        "sig A {} run { unknown in A }",
        "sig A {} run { all x: none | no ^x }",
        "sig A { r: set A } run { r = none }",
        "sig A { r: set A } run { r = none + none }",
        "sig A {} run { no ^none }",
        "one sig A {} run {} for 2 but 2 A",
        "sig A {} run {} for 1 but 1 A, 2 A",
    ] {
        assert!(Model::parse(source).is_err(), "{source}");
    }
}

/// Temporal scopes outside 1..=32 steps are rejected. The past operators
/// are in `tests/past.rs`, the binary ones in `tests/binary_temporal.rs`.
#[test]
fn temporal_scopes_out_of_range_are_errors() {
    assert!(Model::parse("one sig A { var v: set A } run {} for 2 but 0 steps").is_err());
    assert!(Model::parse("one sig A { var v: set A } run {} for 2 but 33 steps").is_err());
}

/// A temporal instance is a lasso of var-field states; static instances
/// carry no trace (plan 0090).
#[test]
fn temporal_instances_are_lassos() {
    let model = Model::parse(
        "sig B {} one sig A { var v: set B } fact { no A.v } run { eventually { some A.v } } for 2 but 3 steps",
    )
    .unwrap();
    assert_eq!(model.commands()[0].scope.steps, Some(3));
    let analysis = model.analyze(0, 1_000_000).unwrap();
    let instance = analysis.instance.unwrap();
    assert!(instance.fields.is_empty());
    assert_eq!(instance.trace.len(), 3);
    assert!(instance.back.is_some_and(|back| back < 3));
    let check = model.check_instance(0, &instance, 1_000_000).unwrap();
    assert_eq!(check.status, CheckStatus::Matched);
    let mut open = Instance {
        signatures: instance.signatures.clone(),
        trace: instance.trace.clone(),
        ..Instance::default()
    };
    assert!(model.check_instance(0, &open, 1_000_000).is_err());
    open.back = Some(3);
    assert!(model.check_instance(0, &open, 1_000_000).is_err());
    // The initial state violates the fact.
    open.back = Some(0);
    open.trace = vec![BTreeMap::from([(
        "v".into(),
        vec![vec!["A$0".into(), "B$0".into()]],
    )])];
    open.signatures = BTreeMap::from([
        ("A".into(), vec!["A$0".into()]),
        ("B".into(), vec!["B$0".into()]),
    ]);
    assert_eq!(
        model.check_instance(0, &open, 1_000_000).unwrap().reason,
        Some(ralloy::CheckReason::Facts)
    );
    let static_model = Model::parse("sig B {} run { some B } for 2").unwrap();
    assert_eq!(static_model.commands()[0].scope.steps, None);
    let static_instance = static_model
        .analyze(0, 1_000_000)
        .unwrap()
        .instance
        .unwrap();
    assert!(static_instance.trace.is_empty() && static_instance.back.is_none());
}

/// The parser admits 62 signatures; with Int and String the type masks need
/// 64 bits (rmodel's enums in plan 0094 overflowed the u16 of 16).
#[test]
fn sixty_two_signatures_type_check() {
    let model = |count: usize, body: &str| {
        let sigs: Vec<String> = (0..count).map(|i| format!("sig S{i} {{}}")).collect();
        format!("{}\nrun {{ {body} }} for 1 but 0 Int", sigs.join("\n"))
    };
    let status = |count: usize, body: &str| {
        Model::parse(&model(count, body))
            .unwrap()
            .analyze(0, 5_000_000)
            .unwrap()
            .status
    };
    for count in [16, 17, 30, 31, 32, 33, 61, 62] {
        let (last, before) = (count - 1, count - 2);
        assert_eq!(
            status(count, &format!("some S{last} and no S0 & S{last}")),
            Status::Instance,
            "{count}"
        );
        // The intersection of two unrelated signatures is still empty.
        assert_eq!(
            status(count, &format!("some S{before} & S{last}")),
            Status::NoInstance,
            "{count}"
        );
        assert_eq!(
            status(count, &format!("S{last} in univ and some S{last} <: iden")),
            Status::Instance,
            "{count}"
        );
    }
    assert_eq!(
        Model::parse(&model(63, "some S0")).err().unwrap().message,
        "Alloy declaration limit: 63 signatures exceed the limit of 62"
    );
}

/// The type of a name is read from its signature's bit, so a field that two
/// signatures declare is picked by the one a join names, however late the
/// signatures are declared.
#[test]
fn late_signatures_pick_an_overloaded_field() {
    let padding: Vec<String> = (0..58).map(|i| format!("one sig P{i} {{}}")).collect();
    let source = format!(
        "{}
         sig A {{ f: one C }} sig B {{ f: one D }} sig C {{}} sig D {{}}
         check {{ all a: A | a.f in C }} for 1 but 0 Int
         run {{ some a: A | a.f in D }} for 1 but 0 Int",
        padding.join("\n")
    );
    let model = Model::parse(&source).unwrap();
    let status = |command| model.analyze(command, 5_000_000).unwrap().status;
    assert_eq!(status(0), Status::NoCounterexample);
    assert_eq!(status(1), Status::NoInstance);
}

/// Review of #102: `for N steps` alone keeps Alloy's default scope of 3.
#[test]
fn steps_alone_keep_the_default_scope() {
    let model = Model::parse("sig A { var v: set A } run { some A } for 2 steps").unwrap();
    assert_eq!(model.commands()[0].scope.steps, Some(2));
    assert_eq!(model.commands()[0].scope.signatures[0].maximum, 3);
    let model = Model::parse("sig A {} run { some A } for 3 Int").unwrap();
    assert_eq!(model.commands()[0].scope.signatures[0].maximum, 3);
}

/// Review of #102: a static command stays static beside a temporal one.
#[test]
fn temporal_is_decided_per_command() {
    let model = Model::parse("sig A {} s: run { some A } t: run { after { some A } }").unwrap();
    assert_eq!(model.commands()[0].scope.steps, None);
    assert_eq!(model.commands()[1].scope.steps, Some(10));
    let instance = model.analyze(0, 1_000_000).unwrap().instance.unwrap();
    assert!(instance.trace.is_empty() && instance.back.is_none());
}

/// Review of #102: SAT support is decided for the selected command, so an
/// unrelated `div` does not reject a temporal one.
#[test]
fn sat_support_follows_the_selected_command() {
    let model = Model::parse(
        "one sig A { var v: set A } good: run { after { some v } } other: run { div[2, 1] = 2 }",
    )
    .unwrap();
    assert_eq!(
        model.analyze(0, 1_000_000).unwrap().status,
        Status::Instance
    );
    assert!(model.analyze(1, 1_000_000).is_err());
}

/// Review of #102: a temporal predicate receives its arguments as values of
/// the calling state, which differs from Alloy's substitution when an
/// argument reads a var field; that call is refused.
#[test]
fn temporal_predicates_with_mutable_arguments_are_refused() {
    let Err(error) = Model::parse(
        "sig A {} one sig S { var v: one A } pred same[x: A] { after { x = S.v } } run { same[S.v] and S.v != S.v' } for 2",
    ) else {
        panic!("accepted a temporal predicate with a mutable argument");
    };
    assert!(error.to_string().contains("temporal predicate"), "{error}");
    // Atoms bound by quantifiers are the same in every state.
    assert!(
        Model::parse(
            "sig A {} one sig S { var v: lone A } pred take[x: A] { S.v' = x } run { some a: A | take[a] } for 2"
        )
        .is_ok()
    );
}

/// Review of #102: the candidate space of every state is charged to the
/// budget before it is built. The public result cannot show the order of
/// charging and allocation; this guards the status and the work reported.
#[test]
fn temporal_candidates_are_charged_before_allocation() {
    let model = Model::parse("sig A { var r: A -> A } run { some r } for 8 but 32 steps").unwrap();
    let start = std::time::Instant::now();
    let analysis = model.analyze(0, 1_000).unwrap();
    assert_eq!(analysis.status, Status::Unknown);
    assert!(analysis.stats.work <= 1_000, "{}", analysis.stats.work);
    assert!(
        start.elapsed() < std::time::Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
}

/// Issue #107: the refusal of temporal predicates with mutable arguments
/// follows predicate and function calls, and respects local bindings.
#[test]
fn temporal_refusal_follows_calls() {
    let base = "sig A {} one sig S { var v: one A } pred same[x: A] { after { x = S.v } }";
    // A temporal predicate behind another predicate.
    assert!(
        Model::parse(&format!(
            "{base} pred wrap[x: A] {{ same[x] }} run {{ wrap[S.v] }} for 2"
        ))
        .is_err()
    );
    // A var read behind a function.
    assert!(
        Model::parse(&format!(
            "{base} fun current: one A {{ S.v }} run {{ same[current] }} for 2"
        ))
        .is_err()
    );
    // A quantified atom named like the field is stable in every state.
    assert!(Model::parse(&format!("{base} run {{ some v: A | same[v] }} for 2")).is_ok());
}

/// Review of #110: a parameter named like a temporal predicate is an atom,
/// not a call of that predicate.
#[test]
fn parameters_shadowing_predicates_are_not_calls() {
    let source = "sig A {} one sig S { var v: one A } pred same { after { some S.v } } pred use[same: A] { some same } run { use[S.v] } for 2";
    assert!(Model::parse(source).is_ok());
}

/// Review of #110: an application always calls the predicate, whatever
/// parameter shares its name; only bare names are shadowed.
#[test]
fn applications_call_predicates_despite_shadowing_parameters() {
    let source = "sig A {} one sig S { var v: one A } pred step[x: A] { after { x = S.v } } pred wrap[step: A] { step[step] } run { wrap[S.v] } for 2";
    assert!(Model::parse(source).is_err());
}

#[test]
fn dot_join_binds_tighter_than_box_join() {
    // Alloy reads `h.right[n]` as `(h.right)[n]`, that is `n.(h.right)`,
    // not `h.(right[n])`. Found by the upstream model marksweepgc.
    let model = ralloy::Model::parse(
        "sig Node {}
         sig H { right: Node -> lone Node }
         check { all h: H, n: Node | h.right[n] = n.(h.right) } for 3 but 0 Int
         check { all h: H, n, m: Node | h.right.right[n] = n.(h.right.right) } for 2 but 0 Int
         run { some h: H, n: Node | some h.right[n] } for 2 but 0 Int",
    )
    .unwrap();
    assert_eq!(
        model.analyze(0, 50_000_000).unwrap().status,
        ralloy::Status::NoCounterexample
    );
    assert_eq!(
        model.analyze(1, 50_000_000).unwrap().status,
        ralloy::Status::NoCounterexample
    );
    assert_eq!(
        model.analyze(2, 50_000_000).unwrap().status,
        ralloy::Status::Instance
    );
}

#[test]
fn override_replaces_the_rows_of_the_left_whose_first_atom_the_right_relates() {
    // a ++ b = b + (a - (dom(b) <: a)), on both backends.
    let binary = ralloy::Model::parse(
        "sig A {}
         sig M { data: A -> lone A }
         check { all m, n: M | m.data ++ n.data = n.data + (m.data - ((n.data).A <: m.data)) } for 3 but 0 Int
         -- binds tighter than + and looser than &
         check { all m, n: M | m.data ++ n.data + m.data = (m.data ++ n.data) + m.data } for 2 but 0 Int
         check { all m, n: M | m.data ++ n.data & m.data = m.data ++ (n.data & m.data) } for 2 but 0 Int
         run { some m: M, a, b: A | m.data ++ (a -> b) != m.data } for 2 but 0 Int",
    )
    .unwrap();
    let ternary = ralloy::Model::parse(
        "sig A {}
         sig M { cube: A -> A -> A }
         check { all m, n: M | m.cube ++ n.cube = n.cube + (m.cube - (((n.cube).A).A <: m.cube)) } for 2 but 2 A, 2 M, 0 Int",
    )
    .unwrap();
    for (model, index) in [(&binary, 0), (&binary, 1), (&binary, 2), (&ternary, 0)] {
        for sat in [false, true] {
            let analysis = model
                .analyze_backend(index, 50_000_000, sat)
                .unwrap()
                .unwrap();
            assert_eq!(
                analysis.status,
                ralloy::Status::NoCounterexample,
                "{index} sat={sat}"
            );
        }
    }
    assert_eq!(
        binary.analyze(3, 50_000_000).unwrap().status,
        ralloy::Status::Instance
    );
}

/// Alloy's own models declare up to 11 fields and 75 preds (the upstream
/// replay); ralloy admits 32 fields and 128 preds and assertions.
#[test]
fn thirty_two_fields_and_a_hundred_twenty_eight_preds_are_admitted() {
    let model = |fields: usize, preds: usize| {
        let fields: Vec<String> = (0..fields).map(|i| format!("f{i}: lone A")).collect();
        let preds: Vec<String> = (0..preds)
            .map(|i| format!("pred p{i} {{ some A }}"))
            .collect();
        format!(
            "sig A {{ {} }}\n{}\nrun {{ some A.f0 and p0 }} for 2 but 0 Int",
            fields.join(", "),
            preds.join("\n")
        )
    };
    // Enumerating 32 fields exhausts the budget; the portfolio hands the
    // command to SAT.
    let admitted = Model::parse(&model(32, 128)).unwrap();
    assert_eq!(
        admitted.analyze(0, 2_000_000).unwrap().status,
        Status::Instance
    );
    let message = |source: String| Model::parse(&source).err().unwrap().message;
    assert_eq!(
        message(model(33, 1)),
        "Alloy declaration limit: 33 fields exceed the limit of 32"
    );
    assert_eq!(
        message(model(1, 129)),
        "Alloy declaration limit: 129 predicates and assertions exceed the limit of 128"
    );
}

#[test]
fn sat_breaks_the_symmetry_of_atoms_when_a_check_is_hard() {
    // Plan 0144a: eight pigeons in seven holes, injectively, has no
    // instance. Without breaking the symmetry of the atoms, SAT does not
    // decide it within this budget.
    let model = Model::parse(
        "sig Pigeon { hole: one Hole }
         sig Hole {}
         fact { all disj p, q: Pigeon | p.hole != q.hole }
         check { #Pigeon <= #Hole } for 8 Pigeon, 7 Hole, 5 Int",
    )
    .unwrap();
    let analysis = model.analyze_backend(0, 2_000_000, true).unwrap().unwrap();
    assert_eq!(
        analysis.status,
        Status::NoCounterexample,
        "{:?}",
        analysis.stats
    );
}

#[test]
fn sat_stops_within_its_budget_when_the_tuples_outnumber_the_first_slice() {
    // Plan 0144a: a check SAT does not decide within the budget, padded
    // with 31 var fields of 8 * 64 tuples in 10 states (158,720 in all):
    // more than the work SAT first spends without symmetry breaking. The
    // budget must still bound it.
    let fields: Vec<String> = (0..31).map(|i| format!("var f{i}: A -> A")).collect();
    let source = format!(
        "sig Pigeon {{ hole: one Hole }} sig Hole {{}} sig A {{ {} }}
         fact {{ all disj p, q: Pigeon | p.hole != q.hole }}
         check {{ #Pigeon <= #Hole }}
         for 8 Pigeon, 7 Hole, exactly 8 A, 5 Int, 10 steps",
        fields.join(", ")
    );
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let model = Model::parse(&source).unwrap();
        sender
            .send(model.analyze_backend(0, 400_000, true).unwrap().unwrap())
            .unwrap();
    });
    let analysis = receiver
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("SAT ran past its budget");
    assert!(analysis.stats.work <= 400_000, "{:?}", analysis.stats);
}

#[test]
fn a_command_may_have_both_a_name_and_a_body() {
    let model =
        Model::parse("sig A {} run example { some A } for 2 check Never { no A } for 2").unwrap();
    assert_eq!(model.commands()[0].label, "example");
    assert_eq!(model.commands()[1].label, "Never");
    assert_eq!(
        model.analyze(0, 1_000_000).unwrap().status,
        Status::Instance
    );
    assert_eq!(
        model.analyze(1, 1_000_000).unwrap().status,
        Status::Counterexample
    );
}

/// A `pred/totalOrder` a model writes over a signature without an exact
/// scope is not fixed to a chain of atoms: SAT, with the symmetry broken or
/// not, answers as the enumerator does (plan 0183). Alloy's Kodkod makes
/// such a signature full instead, an answer ralloy does not follow
/// (SUPPORT.md).
#[test]
fn an_order_over_a_signature_without_an_exact_scope_stays_free() {
    let model = Model::parse(
        "sig Q {}
         one sig Free { qf: set Q, qn: Q -> Q } { pred/totalOrder[Q, qf, qn] }
         run { #Q = 2 } for 3
         run { #Q = 2 and some Free.qn } for 3
         check { some Q implies one Free.qf } for 3",
    )
    .unwrap();
    let expected = [Status::Instance, Status::Instance, Status::NoCounterexample];
    for (index, expected) in expected.into_iter().enumerate() {
        for sat in [false, true] {
            let analysis = model
                .analyze_backend(index, 50_000_000, sat)
                .unwrap()
                .unwrap();
            assert_eq!(analysis.status, expected, "command {index}, sat {sat}");
        }
    }
}
