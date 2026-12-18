use idealis_semantics::reference::{Data, Outcome, witness};
use idealis_syntax::parse_located_checked;

#[test]
fn reference_evaluation_uses_the_checked_model_directly() {
    let source = "model Library {
  entity Copy
  var held: lone Copy
  init { no held }
  behavior borrow(c: Copy) {
    guard { no held }
    update { held = c }
  }
  reachable Borrowed { some held }
  scope Copy = 1
}";
    let model = parse_located_checked(source).unwrap().model;
    let result = witness(&model, "Borrowed", 100).unwrap();
    assert_eq!(result.outcome, Outcome::Reachable { depth: 1 });
    let trace = result.witness.unwrap();
    assert_eq!(trace.commands[0].action, "borrow");
    assert_eq!(
        trace.commands[0].args,
        vec![("c".into(), Data::Atom("Copy0".into()))]
    );
    assert_eq!(
        trace.final_state,
        vec![("held".into(), vec![vec![Data::Atom("Copy0".into())]])]
    );
}

fn first_escape(source: &str) -> Vec<idealis_semantics::reference::Fault> {
    use idealis_semantics::reference::{Machine, Next};
    let model = parse_located_checked(source).unwrap().model;
    let machine = Machine::new(&model).unwrap();
    let configuration = machine.configurations().next().unwrap();
    let mut frontier = machine.initial(&configuration);
    for _ in 0..4 {
        let mut next = Vec::new();
        for state in &frontier {
            for step in machine.steps(&configuration, state) {
                match step.next {
                    Some(Next::Broken(escaped) | Next::Outside(escaped)) => {
                        return machine.faults(&escaped);
                    }
                    Some(Next::State(reached)) => next.push(reached),
                    None => {}
                }
            }
        }
        frontier = next;
    }
    panic!("no escape within four steps");
}

#[test]
fn faults_name_the_var_and_the_broken_declaration() {
    use idealis_semantics::reference::{Fault, FaultKind};
    use idealis_syntax::Mult;
    let lone = "model Lend {
  enum Book = B1
  enum Member = M1 | M2
  var loans: Book -> lone Member
  init { no loans }
  behavior lend(b: Book, m: Member) { update { loans = loans + b -> m } }
  scope steps = 3
}";
    assert_eq!(
        first_escape(lone),
        vec![Fault {
            var: "loans".into(),
            kind: FaultKind::Multiplicity(Mult::Lone)
        }]
    );
    let below = "model Stock {
  var n: one Nat
  init { n = 0 }
  behavior take() { update { n = n - 1 } }
  scope Int = 0..2, steps = 3
}";
    assert_eq!(
        first_escape(below),
        vec![Fault {
            var: "n".into(),
            kind: FaultKind::OutsideScope
        }]
    );
    let refined = "model Shift {
  data Hour = Nat where { value <= 1 }
  var end: one Hour
  init { end = Hour(1) }
  behavior extend() { update { end = Hour(end.value + 1) } }
  scope Int = 0..2, steps = 3
}";
    assert_eq!(
        first_escape(refined),
        vec![Fault {
            var: "end".into(),
            kind: FaultKind::Domain("Hour".into())
        }]
    );
}
