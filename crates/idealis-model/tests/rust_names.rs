//! The Rust type a sort gets in the bindings (#342): `__idealis_{name}`
//! when the name collides with what the module defines, imports or uses,
//! and the sort's own name otherwise. `crates/idealis-check/tests/
//! generated_names.rs` compiles the bindings of colliding models.
use idealis_model::bindings;

/// A model whose one sort `NAME` is declared by `declaration`, with a set
/// relation and an action of it.
fn model(declaration: &str, name: &str, extra: &str) -> String {
    format!(
        "model Probe {{
  {declaration}
  var picked: set {name}
  {extra}init {{ no picked }}
  behavior pick(a: {name}) {{ update {{ picked = picked + a }} }}
  scope Int = 0..2, steps = 2
}}\n"
    )
}

fn sig(name: &str) -> String {
    model(&format!("entity {name}"), name, "")
        .replace("scope Int", &format!("scope {name} = 2, Int"))
}

fn rust(source: &str) -> String {
    bindings::rust(&idealis_model::parse(source).unwrap(), source)
}

#[test]
fn a_sig_named_like_a_local_variable_is_renamed() {
    for name in ["x", "v", "s", "state", "config", "budget"] {
        let generated = rust(&sig(name));
        assert!(
            generated.contains(&format!("pub struct __idealis_{name}(pub u8);")),
            "{name}: {generated}"
        );
        // The atoms keep their names.
        assert!(
            generated.contains(&format!("Value::String(format!(\"{name}{{}}\", x.0))")),
            "{name}: {generated}"
        );
    }
}

/// An enum's type is not a value: a local variable of its name does not
/// collide with it.
#[test]
fn an_enum_named_like_a_local_variable_keeps_its_name() {
    for name in ["x", "v", "s", "state", "config", "budget"] {
        let generated = rust(&model(&format!("enum {name} = A1 | A2"), name, ""));
        assert!(
            generated.contains(&format!("pub enum {name} {{")),
            "{name}: {generated}"
        );
        assert!(!generated.contains("__idealis_"), "{name}: {generated}");
    }
}

/// Methods, associated constants, macros, path segments and the generic
/// parameter `I` are not in the module's scope.
#[test]
fn names_outside_the_module_scope_do_not_rename_a_sig() {
    for name in [
        "new",
        "apply",
        "reset",
        "ALL",
        "to_json",
        "from_json",
        "I",
        "iter",
        "json",
    ] {
        let generated = rust(&sig(name));
        assert!(
            generated.contains(&format!("pub struct {name}(pub u8);")),
            "{name}: {generated}"
        );
        assert!(!generated.contains("__idealis_"), "{name}: {generated}");
    }
}

/// `Vec` collides only with bindings that name it, as those of a model
/// with a sequence do.
#[test]
fn a_prelude_type_collides_only_where_the_bindings_name_it() {
    let without = rust(&sig("Vec"));
    assert!(without.contains("pub struct Vec(pub u8);"), "{without}");
    let with = rust(
        &model(
            "entity Vec\nenum Color = Red | Blue\nsequence Colors = Color, max = 2",
            "Vec",
            "var colors: one Colors\n",
        )
        .replace(
            "init { no picked }",
            "init { no picked, colors = Colors[] }",
        )
        .replace("scope Int", "scope Vec = 2, Int"),
    );
    assert!(with.contains("pub struct __idealis_Vec(pub u8);"), "{with}");
    assert!(with.contains("pub type Colors = Vec<Color>;"), "{with}");
}

/// The generated items, the imports and the crates collide with a sort of
/// any kind.
#[test]
fn a_type_named_like_an_item_or_an_import_is_renamed() {
    for name in [
        "State",
        "Config",
        "Command",
        "Driver",
        "Probe",
        "Value",
        "Map",
        "BTreeSet",
        "Option",
        "String",
        "std",
        "serde_json",
        "idealis_check",
        "i64",
        "bool",
    ] {
        let generated = rust(&model(&format!("enum {name} = A1 | A2"), name, ""));
        assert!(
            generated.contains(&format!("pub enum __idealis_{name} {{")),
            "{name}: {generated}"
        );
    }
}

/// A value-only item does not collide with an enum, and the API bindings,
/// which have no `MODEL` or `conformance`, leave an entity of those names as it
/// is.
#[test]
fn a_value_item_collides_with_a_sig_only_where_it_is_emitted() {
    for name in ["MODEL", "conformance"] {
        let enumeration = rust(&model(&format!("enum {name} = A1 | A2"), name, ""));
        assert!(
            enumeration.contains(&format!("pub enum {name} {{")),
            "{name}: {enumeration}"
        );
        let source = sig(name);
        let model = idealis_model::parse(&source).unwrap();
        let full = bindings::rust(&model, &source);
        assert!(
            full.contains(&format!("pub struct __idealis_{name}(pub u8);")),
            "{name}: {full}"
        );
        let api = bindings::rust_api(&model);
        assert!(
            api.contains(&format!("pub struct {name}(pub u8);")),
            "{name}: {api}"
        );
    }
}

/// A sort named `Result` keeps its name: the bindings name
/// `std::result::Result` wherever they mean the standard one, the decoders
/// of a set included.
#[test]
fn a_sort_named_result_keeps_its_name_and_the_bindings_qualify_theirs() {
    for (declaration, source) in [
        ("entity Result", sig("Result")),
        ("enum Result", model("enum Result = A1 | A2", "Result", "")),
    ] {
        let generated = rust(&source);
        let definitions = &generated[generated.find("fn to_Int").unwrap()..];
        assert!(
            definitions.contains(".collect::<std::result::Result<BTreeSet<_>, _>>()"),
            "{declaration}: {generated}"
        );
        let bare = definitions
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .flat_map(|line| {
                line.match_indices("Result<")
                    .map(move |(at, _)| &line[..at])
            })
            .filter(|before| !before.ends_with("std::result::"))
            .count();
        assert_eq!(bare, 0, "{declaration}: {generated}");
        assert!(
            !generated.contains("__idealis_Result"),
            "{declaration}: {generated}"
        );
    }
}

/// In a model named `Result` the module defines the model's trait
/// `Result`, so a sort of that name is renamed like any other sort that
/// collides with an item of the module.
#[test]
fn a_sort_named_result_is_renamed_in_a_model_named_result() {
    for (declaration, source) in [
        ("entity Result", sig("Result")),
        ("enum Result", model("enum Result = A1 | A2", "Result", "")),
    ] {
        let source = source.replace("model Probe", "model Result");
        let parsed = idealis_model::parse(&source).unwrap();
        for (output, generated) in [
            ("rust", bindings::rust(&parsed, &source)),
            ("rust_api", bindings::rust_api(&parsed)),
        ] {
            let items = generated
                .lines()
                .filter(|line| {
                    ["pub enum Result", "pub struct Result", "pub trait Result"]
                        .iter()
                        .any(|item| line.starts_with(item))
                })
                .count();
            assert!(items <= 1, "{declaration} {output}: {generated}");
        }
        assert!(
            bindings::rust(&parsed, &source).contains("__idealis_Result"),
            "{declaration}"
        );
    }
}
