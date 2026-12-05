//! `enum`, and preds and funs that share a name with a different number of
//! parameters.
use ralloy::{ErrorKind, Model, Status};

fn status(source: &str, index: usize) -> Status {
    Model::parse(source)
        .unwrap()
        .analyze(index, 20_000_000)
        .unwrap()
        .status
}

const COLORS: &str = "
enum Color { Red, Green, Blue }
sig Pixel { color: one Color }
check { #Color = 3 } for 3 but 3 Int
check { Color = Red + Green + Blue and no Red & Green } for 3 but 3 Int
run { some p: Pixel | p.color = Blue } for 3 but 3 Int
check { all p: Pixel | p.color in Red + Green } for 3 but 3 Int
";

#[test]
fn an_enum_is_an_abstract_signature_of_one_signatures() {
    assert_eq!(status(COLORS, 0), Status::NoCounterexample);
    assert_eq!(status(COLORS, 1), Status::NoCounterexample);
    assert_eq!(status(COLORS, 2), Status::Instance);
    assert_eq!(status(COLORS, 3), Status::Counterexample);
}

const EVENTS: &str = "
enum Event { Send, Compute }
sig Node { inbox: set Node }
pred send [n: Node] { some n.inbox }
fun send : Event -> Node { Send -> { n: Node | send[n] } }
pred compute [n: Node] { no n.inbox }
fun compute : Event -> Node { Compute -> { n: Node | compute[n] } }
fun events : set Event { (send + compute).Node }
check { all n: Node | send[n] iff n in Send.send } for 3 but 0 Int
check { Send in events iff (some n: Node | some n.inbox) } for 3 but 0 Int
check { events = Send } for 3 but 0 Int
";

#[test]
fn a_pred_and_a_fun_may_share_a_name_with_different_parameters() {
    assert_eq!(status(EVENTS, 0), Status::NoCounterexample);
    assert_eq!(status(EVENTS, 1), Status::NoCounterexample);
    assert_eq!(status(EVENTS, 2), Status::Counterexample);
}

#[test]
fn the_outline_shows_both_definitions_under_their_name() {
    let outline = Model::parse(EVENTS).unwrap().outline();
    let sends: Vec<bool> = outline
        .predicates
        .iter()
        .filter(|predicate| predicate.name == "send")
        .map(|predicate| predicate.function)
        .collect();
    assert_eq!(sends.len(), 2);
    assert!(sends.contains(&true) && sends.contains(&false));
    assert!(outline.predicates.iter().all(|p| !p.name.contains('#')));
    assert!(
        outline
            .commands
            .iter()
            .flat_map(|command| &command.references.predicates)
            .all(|name| !name.contains('#'))
    );
}

#[test]
fn definitions_of_one_name_with_the_same_parameters_stay_refused() {
    let error = Model::parse("sig A {} pred p[a: A] {} pred p[b: A] {} run {} for 2")
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::Type, "{}", error.message);
}
