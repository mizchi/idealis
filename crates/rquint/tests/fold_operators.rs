use idealis_core::{CompileOptions, IrVersion, SafetyBounds};
use rquint::{FoldOperators, Options, translate_entry, translate_entry_with_folds};

const IR: &str = include_str!("fixtures/long-fold.json");

#[test]
fn strings_naming_fold_symbols_keep_the_same_tlc_input_in_both_modes() {
    let roots = Options {
        init: "q::init".into(),
        step: "q::step".into(),
        invariants: vec!["q::inv".into()],
    };
    for symbol in [
        "q_nativeFold_1",
        "q_fold_1",
        "q_qlocal1_3",
        "ApaFoldSet",
        "ApaFoldSeqLeft",
        "Apalache",
    ] {
        let ir = include_str!("fixtures/fold-names.json").replace("q_nativeFold_1", symbol);
        let standard = translate_entry(&ir, &roots).unwrap();
        let alternative = translate_entry_with_folds(&ir, &roots, FoldOperators::Apalache).unwrap();
        assert_eq!(standard.source, alternative.source, "{symbol}");
        assert_eq!(standard.config, alternative.config);
    }
}

const SYMBOLS: &str = include_str!("fixtures/fold-symbols.json");

fn assert_standard_fold(ir: &str) {
    let roots = Options {
        invariants: vec!["good".into(), "bad".into()],
        ..Default::default()
    };
    let standard = translate_entry(ir, &roots).unwrap();
    let optional = translate_entry_with_folds(ir, &roots, FoldOperators::Apalache).unwrap();
    assert_eq!(optional.source, standard.source);
    assert_eq!(optional.config, standard.config);
    let result = idealis_core::compile_tla_with_options(
        &optional.source,
        &optional.config,
        CompileOptions {
            irVersion: IrVersion::V2,
        },
    )
    .unwrap()
    .check(SafetyBounds {
        max_depth: 4,
        max_states: 4,
        max_work: 10_000,
        max_temporal_nodes: None,
    })
    .unwrap();
    assert_eq!(
        (result.status.as_str(), result.states, result.depth),
        ("invariant-violation", 2, 1)
    );
    assert_eq!(result.violation.unwrap().name, "bad");
}

#[test]
fn model_declarations_do_not_shadow_the_apalache_module_exports() {
    for symbol in [
        "Guess",
        "Gen",
        "SetAsFun",
        "MkSeq",
        "FunAsSeq",
        "Skolem",
        "Expand",
        "ConstCardinality",
        "ApaFoldSet",
        "ApaFoldSeqLeft",
        "Repeat",
    ] {
        assert_standard_fold(&SYMBOLS.replace("Guess", symbol));
    }
}

#[test]
fn a_module_named_apalache_does_not_import_itself() {
    let ir = SYMBOLS.replace("FoldSymbols", "Apalache");
    let error =
        translate_entry_with_folds(&ir, &Options::default(), FoldOperators::Apalache).unwrap_err();
    assert_eq!(
        error.0,
        "unsupported Quint construct: a module named Apalache cannot import Apalache fold operators"
    );
}

#[test]
fn apalache_folds_do_not_spend_evaluation_depth_on_iteration() {
    for (name, status) in [("good", "complete"), ("bad", "invariant-violation")] {
        let roots = Options {
            invariants: vec![name.to_owned()],
            ..Default::default()
        };
        let ordinary = translate_entry(IR, &roots).unwrap();
        let explicit = translate_entry_with_folds(IR, &roots, FoldOperators::Standard).unwrap();
        assert_eq!(ordinary.source, explicit.source);
        assert!(!ordinary.source.contains("Apalache"));
        let linked = translate_entry_with_folds(IR, &roots, FoldOperators::Apalache).unwrap();
        assert_eq!(linked.config, ordinary.config);
        assert!(linked.source.contains("ApaFoldSet(") && linked.source.contains("ApaFoldSeqLeft("));
        let r = idealis_core::compile_tla_with_options(
            &linked.source,
            &linked.config,
            CompileOptions {
                irVersion: IrVersion::V2,
            },
        )
        .unwrap()
        .check(SafetyBounds {
            max_depth: 8,
            max_states: 20,
            max_work: 2_000_000,
            max_temporal_nodes: None,
        })
        .unwrap();
        assert_eq!((r.status.as_str(), r.states, r.depth), (status, 2, 1));
        if name == "bad" {
            assert_eq!(r.violation.unwrap().name, "bad");
        }
    }
}
