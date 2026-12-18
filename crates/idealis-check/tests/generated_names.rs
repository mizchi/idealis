//! Generated Rust bindings of a model whose sorts are named like what the
//! bindings define, import or use (#342). A colliding sort's type is
//! renamed `__idealis_{name}`; a sort that collides with nothing keeps its
//! name, and the atoms keep their names in JSON.
use colliding_names as g;
use idealis_check::conform::{Budget, Status};
use serde_json::json;
use state_names as n;
use std::path::{Path, PathBuf};

#[rustfmt::skip]
#[path = "generated/colliding_names.rs"]
mod colliding_names;

#[rustfmt::skip]
#[path = "generated/state_names.rs"]
mod state_names;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/bindings")
        .join(name)
}

fn generate(name: &str) -> (Option<i32>, String, String) {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .arg("generate")
        .arg(fixture(name))
        .arg("rust")
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The reference behavior of `colliding-names`, or, with `FAULTY`, a
/// `tag` that drops its mode.
struct Implementation<const FAULTY: bool> {
    cap: u64,
    state: g::State,
}

impl<const FAULTY: bool> g::Colliding for Implementation<FAULTY> {
    fn new(config: &g::Config) -> Self {
        Self {
            cap: config.cap,
            state: g::State {
                picked: Default::default(),
                seen: Default::default(),
                last: None,
                marks: Default::default(),
                xs: Default::default(),
                items: Default::default(),
                label: None,
                result: g::Result::Pending,
            },
        }
    }

    fn state(&self) -> g::State {
        self.state.clone()
    }

    fn pick(&mut self, s: g::__idealis_Driver) -> bool {
        if self.state.picked.len() as u64 >= self.cap || self.state.picked.contains(&s) {
            return false;
        }
        self.state.picked.insert(s);
        self.state.result = g::Result::Picked(s);
        true
    }

    fn see(&mut self, v: g::__idealis_Value, d: g::__idealis_Colliding) -> bool {
        self.state.seen.insert(v, d);
        true
    }

    fn keep(
        &mut self,
        o: g::__idealis_Option,
        m: g::__idealis_MODEL,
        a: g::__idealis_x,
        i: g::I,
    ) -> bool {
        self.state.last = Some(o);
        self.state.marks.insert(m);
        self.state.xs.insert(a);
        self.state.items.insert(i);
        true
    }

    fn tag(&mut self, d: g::__idealis_Colliding, c: g::conformance) -> bool {
        let mode = if FAULTY { g::conformance::On } else { c };
        self.state.label = Some(g::__idealis_String { speed: d, mode });
        true
    }
}

#[test]
fn colliding_sorts_are_renamed_and_the_bindings_conform() {
    let (code, generated, stderr) = generate("colliding-names.ideal");
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        generated,
        include_str!("generated/colliding_names.rs"),
        "regenerate tests/generated/colliding_names.rs"
    );
    let budget = Budget::default();
    let report = g::conformance::<Implementation<false>>(budget);
    assert_eq!(report.status, Status::Matched, "{report:?}");
    assert!(report.transitions > 0, "{report:?}");
    let report = g::conformance::<Implementation<true>>(budget);
    assert_eq!(report.status, Status::Mismatch, "{report:?}");
}

/// The renamed types keep the model's names in JSON, in both directions.
#[test]
fn renamed_sorts_keep_their_names_in_json() {
    let command = json!({"kind": "keep", "o": "Option0", "m": "MODEL0", "a": "x0", "i": "I0"});
    assert_eq!(
        g::Command::from_json(&command),
        Ok(g::Command::keep {
            o: g::__idealis_Option(0),
            m: g::__idealis_MODEL(0),
            a: g::__idealis_x(0),
            i: g::I(0),
        })
    );
    let mut implementation = <Implementation<false> as g::Colliding>::new(&g::Config { cap: 1 });
    use g::Colliding as _;
    assert!(implementation.pick(g::__idealis_Driver(1)));
    assert!(implementation.see(g::__idealis_Value(0), g::__idealis_Colliding::Slow));
    assert!(implementation.tag(g::__idealis_Colliding::Fast, g::conformance::Off));
    let state = implementation.state().to_json();
    assert_eq!(state["picked"], json!(["Driver1"]));
    assert_eq!(state["seen"], json!({"Value0": "Slow", "Value1": null}));
    assert_eq!(state["label"], json!({"speed": "Fast", "mode": "Off"}));
    assert_eq!(
        state["result"],
        json!({"tag": "Picked", "value": "Driver1"})
    );
    assert_eq!(g::State::from_json(&state), Ok(implementation.state()));
}

/// Whether a sort collides depends on what the bindings emit: the API
/// bindings embed no `MODEL` and have no `Driver`, so the sigs of those
/// names keep them there.
#[test]
fn a_sort_is_renamed_only_where_the_bindings_use_its_name() {
    let source = std::fs::read_to_string(fixture("colliding-names.ideal")).unwrap();
    let model = idealis_model::parse(&source).unwrap();
    let full = idealis_model::bindings::rust(&model, &source);
    let api = idealis_model::bindings::rust_api(&model);
    for sig in ["MODEL", "Driver"] {
        assert!(
            full.contains(&format!("pub struct __idealis_{sig}(pub u8);")),
            "{sig}: {full}"
        );
        assert!(
            api.contains(&format!("pub struct {sig}(pub u8);")),
            "{sig}: {api}"
        );
    }
    for generated in [&full, &api] {
        for renamed in ["Value", "Option", "x"] {
            assert!(
                generated.contains(&format!("pub struct __idealis_{renamed}(pub u8);")),
                "{renamed}: {generated}"
            );
        }
        assert!(
            generated.contains("pub enum __idealis_Colliding {"),
            "{generated}"
        );
        assert!(
            generated.contains("pub trait Colliding: Sized {"),
            "{generated}"
        );
        assert!(
            generated.contains("pub struct __idealis_String {"),
            "{generated}"
        );
        assert!(generated.contains("pub struct I(pub u8);"), "{generated}");
        assert!(generated.contains("pub enum conformance {"), "{generated}");
        assert!(generated.contains("pub enum Result {"), "{generated}");
        for kept in ["I", "conformance", "Result"] {
            assert!(
                !generated.contains(&format!("__idealis_{kept}")),
                "{kept}: {generated}"
            );
        }
    }
}

/// Sorts named like the config, the state and the command: their types are
/// renamed and read and write the model's names. Their JSON Schema
/// definitions are renamed too (#345), so the conformance check reads them.
#[test]
fn sorts_named_like_the_state_types_are_renamed() {
    let (code, generated, stderr) = generate("state-names.ideal");
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        generated,
        include_str!("generated/state_names.rs"),
        "regenerate tests/generated/state_names.rs"
    );
    let config = n::Config {
        size: n::__idealis_Config::Large,
    };
    assert_eq!(config.to_json(), json!({"size": "Large"}));
    assert_eq!(n::Config::from_json(&config.to_json()), Ok(config));
    let state = n::State {
        held: [n::__idealis_State(1)].into(),
        last: Some(n::__idealis_Command {
            size: n::__idealis_Config::Small,
        }),
    };
    assert_eq!(
        state.to_json(),
        json!({"held": ["State1"], "last": {"size": "Small"}})
    );
    assert_eq!(n::State::from_json(&state.to_json()), Ok(state));
    assert_eq!(
        n::Command::from_json(&json!({"kind": "hold", "s": "State0"})),
        Ok(n::Command::hold {
            s: n::__idealis_State(0)
        })
    );
    let report = n::conformance::<Held<false>>(Budget::default());
    assert_eq!(report.status, Status::Matched, "{report:?}");
    assert!(report.transitions > 0, "{report:?}");
    let report = n::conformance::<Held<true>>(Budget::default());
    assert_eq!(report.status, Status::Mismatch, "{report:?}");
}

/// The reference behavior of `state-names`, or, with `FAULTY`, an `order`
/// that drops its size.
struct Held<const FAULTY: bool>(n::State);

impl<const FAULTY: bool> n::Names for Held<FAULTY> {
    fn new(_: &n::Config) -> Self {
        Self(n::State {
            held: Default::default(),
            last: None,
        })
    }

    fn state(&self) -> n::State {
        self.0.clone()
    }

    fn hold(&mut self, s: n::__idealis_State) -> bool {
        self.0.held.insert(s);
        true
    }

    fn order(&mut self, c: n::__idealis_Config) -> bool {
        let size = if FAULTY {
            n::__idealis_Config::Small
        } else {
            c
        };
        self.0.last = Some(n::__idealis_Command { size });
        true
    }
}
