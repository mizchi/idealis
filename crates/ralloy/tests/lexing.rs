use ralloy::{Model, Status};

#[test]
fn identifiers_may_end_in_double_quotes() {
    // Alloy names the next state `b"` in models written before primes
    // became the temporal operator.
    let model = Model::parse(
        "sig Book { next: lone Book }
         pred step[b, b\": Book] { b\" = b.next }
         run step for 2 but 0 Int",
    )
    .unwrap();
    assert_eq!(
        model.analyze(0, 1_000_000).unwrap().status,
        Status::Instance
    );
}

#[test]
fn a_double_quote_does_not_start_an_identifier() {
    assert!(Model::parse("sig A {}\nrun { some \"A }").is_err());
}
