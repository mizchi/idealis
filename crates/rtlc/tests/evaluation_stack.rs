mod stack_programs;

const REQUIRED_STACK: usize = if cfg!(debug_assertions) {
    8 * 1024 * 1024
} else {
    2 * 1024 * 1024
};
const NESTING_LIMIT: &str = "error protocol: Safety evaluation nesting exceeds 256";
const INITIAL_INVARIANT_BUDGET: &str = "bounded reason=evaluation states=1 generated=1";

fn complete(work: u64) -> String {
    format!("complete reason=- states=1 generated=2 work={work}")
}

fn assert_boundary(kind: &str, accepted: usize, work: u64) {
    assert_eq!(
        stack_programs::on_stack(REQUIRED_STACK, stack_programs::program(kind, accepted)),
        complete(work),
        "{kind} {accepted}"
    );
    assert_eq!(
        stack_programs::on_stack(REQUIRED_STACK, stack_programs::program(kind, accepted + 1)),
        NESTING_LIMIT,
        "{kind} {}",
        accepted + 1
    );
}

#[test]
fn expression_operators_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("operator", 245, 13);
}

#[test]
fn value_operators_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("value", 122, 137);
}

#[test]
fn calls_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("call", 255, 260);
}

#[test]
fn membership_sets_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("membership", 243, 25);
}

#[test]
fn quantifier_bindings_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("binding", 231, 244);
}

#[test]
fn enabled_steps_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("enabled", 239, 259);
}

#[test]
fn unread_binder_locals_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("bind-run", 231, 259);
}

#[test]
fn lazy_functions_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("lazy", 122, 135);
}

#[test]
fn temporal_calls_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("temporal", 255, 775);
}

#[test]
fn forwarded_parameters_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("forward", 254, 1020);
}

#[test]
fn forwarded_captures_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("capture", 254, 1020);
}

#[test]
fn alternating_forwards_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("mixed", 254, 1020);
}

#[test]
fn forwarded_membership_sets_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("forward-set", 250, 1007);
}

#[test]
fn forwarded_function_applications_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("forward-function", 249, 503);
}

#[test]
fn nested_updates_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("update", 243, 260);
}

#[test]
fn function_applications_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("function", 62, 72);
}

#[test]
fn action_steps_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("action", 255, 274);
}

#[test]
fn recorded_nested_records_hit_at_the_nesting_limit_within_the_required_stack() {
    assert_boundary("record-hit", 249, 1_612);
}

fn closed_function_outcome(padding: usize) -> String {
    stack_programs::on_stack(
        REQUIRED_STACK,
        stack_programs::closed_function_references(padding, 100),
    )
}

#[test]
fn a_closed_function_body_keeps_its_nesting_limit_after_an_earlier_reference() {
    assert!(closed_function_outcome(143).starts_with("complete"));
    assert_eq!(closed_function_outcome(144), NESTING_LIMIT);
}

#[test]
fn a_head_warmed_from_a_recursive_caller_keeps_the_recursive_limit_for_later_references() {
    let outcome = |warm: bool| {
        stack_programs::on_stack(
            REQUIRED_STACK,
            stack_programs::recursive_head_references(warm, 150),
        )
    };
    assert_eq!(
        outcome(false),
        "bounded reason=evaluation states=0 generated=0 work=7"
    );
    assert!(
        outcome(true).starts_with("bounded reason=evaluation states=0 generated=0"),
        "{}",
        outcome(true)
    );
}

#[test]
fn let_captures_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("let-capture", 127, 8_259);
}

#[test]
fn closed_constants_read_from_argument_frames_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("closed-operator", 125, 756);
}

#[test]
fn alternating_closed_constants_and_operators_reach_the_nesting_limit_within_the_required_stack() {
    assert_boundary("closed-alternating", 84, 257);
}

#[test]
fn a_recorded_let_succeeds_in_a_position_too_deep_to_evaluate_it() {
    assert_eq!(
        stack_programs::on_stack(REQUIRED_STACK, stack_programs::program("let-single", 24)),
        complete(40)
    );
    assert_eq!(
        stack_programs::on_stack(
            REQUIRED_STACK,
            stack_programs::program("let-hit-shallow-first", 24)
        ),
        complete(42)
    );
}

#[test]
fn a_warmed_head_is_refused_at_the_depths_a_cold_evaluation_refuses() {
    let outcome = |warm: bool, padding: usize| {
        stack_programs::on_stack(
            REQUIRED_STACK,
            stack_programs::domain_head_references(warm, padding),
        )
    };
    assert!(outcome(false, 251).starts_with("complete"));
    assert_eq!(outcome(false, 252), NESTING_LIMIT);
    for padding in 240..=256 {
        let cold = outcome(false, padding);
        let warm = outcome(true, padding);
        assert_eq!(
            warm == NESTING_LIMIT,
            cold == NESTING_LIMIT,
            "{padding}: cold {cold}, warm {warm}"
        );
    }
}

#[test]
fn a_scalar_head_rechecks_its_closed_body_at_a_deeper_position() {
    assert_closed_head_boundary(false);
}

#[test]
fn a_lazy_head_rechecks_its_domain_at_a_deeper_position() {
    assert_closed_head_boundary(true);
}

#[test]
fn closed_heads_are_reused_at_the_same_or_a_shallower_position() {
    for lazy in [false, true] {
        let work =
            |warm, padding| closed_work(stack_programs::closed_head_reads(lazy, warm, padding));
        let once = work(None, 21);
        let expected = if lazy { 2 } else { 1 };
        assert_eq!(work(Some(21), 21) - once, expected, "lazy: {lazy}");
        assert_eq!(work(Some(21), 0) - once, expected, "lazy: {lazy}");
    }
}

fn assert_closed_head_boundary(lazy: bool) {
    for warm in [None, Some(0)] {
        let run = |padding| {
            stack_programs::on_stack(
                REQUIRED_STACK,
                stack_programs::closed_head_reads(lazy, warm, padding),
            )
        };
        let accepted = run(21);
        assert!(accepted.starts_with("complete "), "{warm:?}: {accepted}");
        assert_eq!(run(22), NESTING_LIMIT, "warm padding {warm:?}");
    }
}

#[test]
fn a_forwarded_lazy_head_rechecks_its_domain_at_greater_total_nesting() {
    let run = |same_head, padding| {
        stack_programs::on_stack(
            REQUIRED_STACK,
            stack_programs::forwarded_head_reads(
                stack_programs::ForwardedHeadDepth::Domain,
                same_head,
                padding,
            ),
        )
    };
    for same_head in [false, true] {
        assert_eq!(without_work(&run(same_head, 4)), without_work(&complete(0)));
        assert_eq!(without_work(&run(same_head, 5)), INITIAL_INVARIANT_BUDGET);
    }
}

#[test]
fn a_reused_lazy_head_applies_its_body_at_the_callers_forwarded_depth() {
    let program = |same_head, padding| {
        stack_programs::forwarded_head_reads(
            stack_programs::ForwardedHeadDepth::Body,
            same_head,
            padding,
        )
    };
    let cold = closed_work(program(false, 3));
    let reused = closed_work(program(true, 3));
    assert!(reused < cold, "reused work {reused}, cold work {cold}");

    for same_head in [false, true] {
        let rejected = stack_programs::on_stack(REQUIRED_STACK, program(same_head, 4));
        assert_eq!(without_work(&rejected), INITIAL_INVARIANT_BUDGET);
    }
}

#[test]
fn a_let_first_referenced_in_a_too_deep_position_keeps_its_refusal() {
    assert_eq!(
        stack_programs::on_stack(
            REQUIRED_STACK,
            stack_programs::program("let-hit-deep-first", 24)
        ),
        NESTING_LIMIT
    );
}

fn closed_work(program: rtlc::SafetyProgram) -> i128 {
    let outcome = stack_programs::on_stack(REQUIRED_STACK, program);
    outcome
        .strip_prefix("complete reason=- states=1 generated=2 work=")
        .and_then(|work| work.parse().ok())
        .unwrap_or_else(|| panic!("expected a complete check, observed `{outcome}`"))
}

fn without_work(outcome: &str) -> &str {
    outcome
        .rsplit_once(" work=")
        .map_or(outcome, |(head, _)| head)
}

#[test]
fn closed_constants_are_reused_at_the_same_or_a_shallower_position() {
    for caller in stack_programs::CLOSED_CALLERS {
        let work = |first: Option<usize>, second: usize| {
            closed_work(stack_programs::closed_reads(caller, first, second))
        };
        let once = work(None, 10);
        assert_eq!(
            work(Some(10), 10) - once,
            1,
            "{caller:?}: a second reference at the recorded position"
        );
        assert_eq!(
            work(Some(10), 0) - once,
            1,
            "{caller:?}: a second reference above the recorded position"
        );
    }
}

#[test]
fn a_closed_constant_recorded_at_the_deepest_accepted_position_is_refused_one_level_deeper() {
    for caller in stack_programs::CLOSED_CALLERS {
        let run = |first: Option<usize>, second: usize| {
            stack_programs::on_stack(
                REQUIRED_STACK,
                stack_programs::closed_reads(caller, first, second),
            )
        };
        let boundary = (0..=40)
            .find(|&wrapping| run(None, wrapping) == NESTING_LIMIT)
            .unwrap_or_else(|| panic!("{caller:?}: one reference is accepted up to 40 levels"));
        assert!(
            boundary > 0,
            "{caller:?}: one reference is refused without wrapping"
        );
        let accepted = boundary - 1;
        let again = run(Some(accepted), accepted);
        assert!(
            again.starts_with("complete "),
            "{caller:?}: recorded and referenced again at {accepted}: {again}"
        );
        assert_eq!(
            run(Some(accepted), boundary),
            NESTING_LIMIT,
            "{caller:?}: recorded at {accepted}, referenced at {boundary}"
        );
    }
}

#[test]
fn a_closed_constant_recorded_outside_recursion_is_refused_where_recursion_makes_it_too_deep() {
    let run = |levels: i32, outside: Option<usize>| {
        stack_programs::on_stack(
            REQUIRED_STACK,
            stack_programs::closed_inside_recursion(levels, outside),
        )
    };
    let outside = Some(stack_programs::OUTSIDE_RECURSION_WRAPPING);
    let boundary = (1..=40)
        .find(|&levels| run(levels, None).starts_with("bounded reason=evaluation "))
        .expect("a fresh evaluation at the bottom of 40 levels of recursion is refused");
    assert!(
        boundary > 1,
        "the reference is refused at the first level of recursion"
    );
    let below = run(boundary - 1, outside);
    assert!(
        below.starts_with("complete "),
        "recorded outside, referenced {} levels deep: {below}",
        boundary - 1
    );
    assert_eq!(
        without_work(&run(boundary, outside)),
        without_work(&run(boundary, None)),
        "recorded outside, referenced {boundary} levels deep"
    );
}
