//! `ordered enum`: its members compared in declaration order (#388).

const RANK: &str = "ordered enum Rank = Bronze | Silver | Gold";

fn check(types: &str, body: &str) -> Result<(), String> {
    idealis_syntax::parse(&format!(
        "{types}\nmodel Order {{\n{body}\nscope Int = 0..3\n}}\n"
    ))
    .map(|_| ())
    .map_err(|error| error.message)
}

fn invariant(types: &str, formula: &str) -> Result<(), String> {
    check(
        types,
        &format!(
            "var rank: one Rank var spare: lone Rank var seen: set Rank var n: one Nat \
             init {{ rank = Bronze, no spare, no seen, n = 0 }} invariant I {{ {formula} }}"
        ),
    )
}

#[test]
fn members_of_an_ordered_enum_are_compared() {
    for formula in [
        "rank < Gold",
        "Bronze <= rank < Gold",
        "some spare implies spare >= rank",
        "some seen implies max(seen) >= min(seen)",
        "max(Rank) = Gold",
        "all r: Rank | r > rank or r <= rank",
        "no select(r: Rank | r < Bronze)",
    ] {
        assert_eq!(invariant(RANK, formula), Ok(()), "{formula}");
    }
}

#[test]
fn a_comparison_without_an_order_or_without_one_member_is_refused() {
    let plain = "enum Rank = Bronze | Silver | Gold";
    let other = format!("{RANK} ordered enum Size = Small | Large");
    for (types, formula, expected) in [
        (
            plain,
            "rank < Gold",
            "declare it as `ordered enum Rank = …`",
        ),
        (
            plain,
            "no max(seen)",
            "declare it as `ordered enum Rank = …`",
        ),
        (
            RANK,
            "spare < Gold",
            "This value may be empty. Check presence",
        ),
        (
            RANK,
            "seen < Gold",
            "may be empty or contain several members",
        ),
        (RANK, "max(seen) < Gold", "This value may be empty"),
        (RANK, "rank < 2", "got Rank and an integer"),
        (RANK, "#seen < rank", "got an integer and Rank"),
        (&other, "rank < Large", "got Rank and Size"),
        (RANK, "true < false", "an integer comparison needs integers"),
    ] {
        let message = invariant(types, formula).unwrap_err();
        assert!(message.contains(expected), "{formula}: {message}");
    }
}

#[test]
fn a_member_of_several_enums_takes_the_order_of_the_other_side() {
    let types = "ordered enum Rank = Bronze | Gold ordered enum Medal = Gold | Bronze";
    let body = |formula: &str| {
        format!(
            "var rank: one Rank var medal: one Medal \
             init {{ rank = Bronze, medal = Gold }} invariant I {{ {formula} }}"
        )
    };
    assert_eq!(
        check(types, &body("rank < Gold, Gold > rank, medal < Bronze")),
        Ok(())
    );
    let message = check(types, &body("Bronze < Gold")).unwrap_err();
    assert!(message.contains("a member of both"), "{message}");
}

#[test]
fn ordered_is_a_word_only_before_enum() {
    let body = "var ordered: one Rank init { ordered = Low } invariant I { ordered < High }";
    assert_eq!(check("ordered enum Rank = | Low | High |", body), Ok(()));
    let types = "ordered enum Rank = Low | ordered | High | ordered enum Size = Small";
    let body = "var x: one Rank init { x = ordered } invariant I { x < High, max(Size) = Small }";
    assert_eq!(check(types, body), Ok(()));
    let message = check("ordered type Rank = Low", "").unwrap_err();
    assert!(message.contains("expected enum"), "{message}");
}

#[test]
fn a_set_read_through_a_total_relation_is_known_nonempty() {
    let body = |update: &str| {
        format!(
            "enum Unit = Ann | Ben var rank: Unit -> one Rank var lent: Unit -> lone Rank \
             var held: set Unit var top: one Rank \
             init {{ rank = Unit -> Bronze, no lent, no held, top = Bronze }} \
             invariant I {{ {update} <= Gold }}"
        )
    };
    assert_eq!(check(RANK, &body("max(Unit.rank)")), Ok(()));
    for set in ["max(Unit.lent)", "max(held.rank)"] {
        assert!(check(RANK, &body(set)).is_err(), "{set}");
    }
}
