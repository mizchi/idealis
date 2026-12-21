//! An integer literal where a `data` wrapping a number is expected reads as
//! that value (plan 0172, the user's decision): `Claim { paid: 2 }` is
//! `Claim { paid: Amount(2) }`. Order comparisons and arithmetic still read
//! the number with `.value`, and a literal never fits a different type.

const BASE: &str = "model Refund {
  data Amount = Nat where { value <= 2 }
  data Fee = Nat where { value <= 2 }
  data Claim = { paid: Amount, refund: Amount }
  var claim: lone Claim
  var last: one Amount
  init { no claim, last = INIT }
  behavior submit(p: Amount) {
    guard { no claim }
    update { claim = Claim { paid: p, refund: REFUND }, last = LAST }
  }
  invariant Small { no claim or claim.paid PAID }
  scope Int = 0..2, steps = 2
}\n";

fn model(init: &str, refund: &str, last: &str, paid: &str) -> String {
    BASE.replace("INIT", init)
        .replace("REFUND", refund)
        .replace("LAST", last)
        .replace("PAID", paid)
}

fn debug(source: &str) -> String {
    format!(
        "{:?}",
        idealis_syntax::parse(source).unwrap_or_else(|error| panic!("{error}\n{source}"))
    )
}

#[test]
fn a_literal_where_a_wrapped_number_is_expected_reads_as_that_value() {
    assert_eq!(
        debug(&model("0", "1", "2", "!= 2")),
        debug(&model(
            "Amount(0)",
            "Amount(1)",
            "Amount(2)",
            "!= Amount(2)"
        ))
    );
    assert_eq!(
        debug(&model("0", "1", "2", "= 2")),
        debug(&model("Amount(0)", "Amount(1)", "Amount(2)", "= Amount(2)"))
    );
}

#[test]
fn order_comparisons_and_other_types_still_need_the_number_or_the_constructor() {
    let error = |source: &str| idealis_syntax::parse(source).unwrap_err().message;
    assert!(error(&model("0", "1", "2", "<= 2")).contains("Amount wraps Nat"));
    let mixed = error(&model("0", "1", "Fee(2)", "= 2"));
    assert!(mixed.contains("Amount") && mixed.contains("Fee"), "{mixed}");
}

const AMEND: &str = "model Amend {
  data Amount = Nat where { value <= 2 }
  data Claim = { paid: Amount, refund: Amount, fee: Amount }
  var claim: lone Claim
  init { no claim }
  behavior submit(p: Amount) {
    guard { no claim }
    update { claim = Claim { paid: p, refund: p, fee: 0 } }
  }
  behavior amend() {
    guard { some claim, claim.refund.value > 0 }
    update { claim = UPDATE }
  }
  transition Keeps on amend { TRANSITION }
  scope Int = 0..2, steps = 2
}\n";

fn amend(update: &str, transition: &str) -> String {
    AMEND
        .replace("UPDATE", update)
        .replace("TRANSITION", transition)
}

#[test]
fn with_rebuilds_a_record_from_the_fields_it_does_not_name() {
    assert_eq!(
        debug(&amend(
            "claim with { refund: Amount(claim.refund.value - 1) }",
            "some claim implies after(claim) = before(claim) with { refund: Amount(before(claim).refund.value - 1) }"
        )),
        debug(&amend(
            "Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1), fee: claim.fee }",
            "some claim implies after(claim) = Claim { paid: before(claim).paid, refund: Amount(before(claim).refund.value - 1), fee: before(claim).fee }"
        ))
    );
}

#[test]
fn with_names_known_fields_once() {
    let error = |update: &str| {
        idealis_syntax::parse(&amend(update, "some claim"))
            .unwrap_err()
            .message
    };
    assert!(error("claim with { cost: 1 }").contains("Claim has no field cost"));
    assert!(error("claim with { fee: 1, fee: 0 }").contains("names fee twice"));
}
