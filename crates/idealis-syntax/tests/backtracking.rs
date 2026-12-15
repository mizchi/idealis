//! Parenthesized comparisons are read speculatively and read again when
//! the first reading does not fit (#323). The work thrown away is bounded,
//! so deep nesting is rejected instead of taking exponential time.

use std::sync::mpsc;
use std::time::Duration;

fn nested(levels: usize) -> String {
    let mut expression = "flag".to_owned();
    for _ in 0..levels {
        expression = format!("({expression}) = true");
    }
    format!("({expression})")
}

fn model(declaration: &str) -> String {
    format!(
        "model Nested\nvar flag: one Bool\ninit {{ flag = false }}\n{declaration}\nscope steps = 1\n"
    )
}

fn parse_within(source: String, limit: Duration) -> Result<(), String> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(
            idealis_syntax::parse(&source)
                .map(|_| ())
                .map_err(|e| e.to_string()),
        );
    });
    receiver
        .recv_timeout(limit)
        .unwrap_or_else(|_| panic!("parsing took longer than {limit:?}"))
}

fn positions(levels: usize) -> [String; 3] {
    let value = nested(levels);
    [
        model(&format!("derive d = {value}")),
        model(&format!("invariant I {{ {value} }}")),
        model(&format!("behavior t() {{ update {{ flag = {value} }} }}")),
    ]
}

#[test]
fn deeply_nested_parenthesized_comparisons_are_rejected_quickly() {
    for source in positions(30) {
        let message = parse_within(source.clone(), Duration::from_secs(5)).unwrap_err();
        assert!(message.contains("read again"), "{message}\n{source}");
    }
}

#[test]
fn moderately_nested_parenthesized_comparisons_still_parse() {
    for source in positions(8) {
        parse_within(source.clone(), Duration::from_secs(5))
            .unwrap_or_else(|message| panic!("{message}\n{source}"));
    }
}
