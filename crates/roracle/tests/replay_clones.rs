use roracle::{CheckReport, Observation, OracleGroup, Status};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Debug)]
struct Counted(Rc<Cell<usize>>, u32);
impl Clone for Counted {
    fn clone(&self) -> Self {
        self.0.set(self.0.get() + 1);
        Self(self.0.clone(), self.1)
    }
}
impl PartialEq for Counted {
    fn eq(&self, other: &Self) -> bool {
        self.1 == other.1
    }
}

fn setup<'a>(clones: &Rc<Cell<usize>>) -> OracleGroup<'a, Counted, Counted> {
    let mut group = OracleGroup::new("clones");
    for index in 0..10 {
        group.case(index.to_string(), Counted(clones.clone(), index));
    }
    group
        .reference("oracle", |input| {
            Observation::value(Counted(input.0.clone(), input.1))
        })
        .test_function("target", |input| {
            Observation::value(Counted(input.0.clone(), input.1))
        });
    group
}

#[test]
fn replay_clones_each_payload_once_for_the_returned_report() {
    let clones = Rc::new(Cell::new(0));
    let mut group = setup(&clones);
    let saved = group.check().unwrap();
    clones.set(0);
    let replayed = group.replay(&saved).unwrap();
    // One input and one reference observation for each case.
    assert_eq!(clones.get(), 20);
    assert_eq!(replayed, saved);
}

#[test]
fn rejected_records_are_not_cloned() {
    let clones = Rc::new(Cell::new(0));
    let mut group = setup(&clones);
    let saved = group.check().unwrap();
    let edits: [fn(&mut CheckReport<Counted, Counted>); 4] = [
        |saved| saved.status = Status::Mismatch,
        |saved| saved.cases.swap(0, 1),
        |saved| {
            saved.cases.pop();
        },
        |saved| saved.cases[9].case.input.1 = 0,
    ];
    for edit in edits {
        let mut broken = saved.clone();
        edit(&mut broken);
        clones.set(0);
        assert!(group.replay(&broken).is_err());
        assert_eq!(clones.get(), 0);
    }
}
