# 0135-red

Red run of plan `0135-nullary-function-memo` against the base 258733c28 (commit a24d7932f holds only the tests). Host: Darwin arm64, Apple M5 Pro, rustc 1.100.0, node 24.22.3. Paths are replaced by placeholders (`<after>` the worktree, `<scratch>` the private working directory, `<home>`, `<user>`).

Files hold the failing output (`compiler.txt` is the whole `set_as_fun` test binary, the others keep the lines that matter):

- `compiler.txt`: three tests of `crates/rtla-compiler/tests/set_as_fun.rs` fail for the intended reason.
  - `the_head_of_a_closed_function_is_charged_once`: left 930, right 310. The growth of the work with the head size is three times larger with three references than with one.
  - `a_nullary_set_as_fun_in_function_position_is_built_once`: `Repro` N=400 is `bounded/work` at 10,000,000 after 8 states and 16 generated instead of complete with 403 states and 1,201 generated.
  - `a_nullary_set_as_fun_in_function_position_is_built_once_per_parallel_worker`: with 2 workers `Repro` N=100 is `bounded` after 82 states and 238 generated instead of complete with 103 and 301.
- `rtlc-lib.txt`: `a_definition_with_only_its_own_bindings_is_closed` fails because the definition is classified as not closed. The other new unit tests (`a_definition_that_reads_state_or_its_frame_is_not_closed`, `bindings_keep_an_expression_from_being_context_free`) are controls and pass.
- `rtlc-evaluation-stack.txt`: 19 tests pass. `a_closed_function_body_keeps_its_nesting_limit_after_an_earlier_reference` is a control (padding 143 completes, 144 is `Safety evaluation nesting exceeds 256`).
- `ts-contract.txt`: 7 of 236 contract tests fail: the closed-head identity on each of the four paths (actual 930, expected 310), the cross-path comparison (never reached because the earlier tests fail), and `Repro` N=100 on the two Rust frontends (the work exceeds one twentieth of 12,624,582). The cross-path comparison for `Repro` passes because both paths produce the same, large work.

`closed_function_controls_keep_their_responses_and_work` (ten inputs, responses and work taken from the base) and `the_work_of_a_closed_function_head_is_exact_at_the_budget` pass on the base by design.
