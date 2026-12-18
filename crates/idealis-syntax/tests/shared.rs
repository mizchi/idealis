//! Types written before the `model` header (issue #248). A file with several
//! models shares them; the checker hands the parser the shared types and one
//! model's block, so the parser reads a source whose header follows them.
use idealis_syntax::{ErrorKind, parse_diagnostic};

#[test]
fn types_before_the_header_belong_to_the_model() {
    let model = parse_diagnostic(
        "enum Light = Red | Green\nmodel Switch {\n  var lamp: one Light\n  init { lamp = Red }\n}\n",
    )
    .unwrap();
    assert_eq!(model.name, "Switch");
    assert!(model.enums.iter().any(|(name, _)| name == "Light"));
}

#[test]
fn other_declarations_before_the_header_are_errors_at_their_position() {
    let source =
        "enum Light = Red | Green\nvar lamp: one Light\nmodel Switch {\n  init { lamp = Red }\n}\n";
    let diagnostic = parse_diagnostic(source).unwrap_err();
    assert_eq!(diagnostic.error.kind, ErrorKind::Syntax);
    assert!(
        diagnostic
            .error
            .message
            .starts_with("var before the first model"),
        "{diagnostic}"
    );
    assert_eq!(diagnostic.offset, source.find("var"));
}

#[test]
fn a_second_header_is_still_an_error() {
    let diagnostic =
        parse_diagnostic("model A {\n  var x: one Bool\n  init { x = false }\n  model B\n}\n")
            .unwrap_err();
    assert!(diagnostic.error.message.contains("model"), "{diagnostic}");
}
