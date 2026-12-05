# 0135-faults-r2

Artificial faults of plan `0135-nullary-function-memo`, planted one at a time in the worktree at the commit `refactor(rtlc): rename locals in the function head reuse` (second pass; the first pass on the commit before the rename is kept unchanged as `0135-faults` and gave the same detections for every fault), run with the three test binaries below, and reverted with `git checkout -- crates` before the next one. None is committed. `F*.diff` is the planted change, `F*.txt` the filtered output of `cargo test --test set_as_fun` (rtla-compiler), `cargo test --test evaluation_stack` and `cargo test --lib safety_definition_tests` (rtlc), in that order.

| Fault | Planted change | Detected by |
| ----- | -------------- | ----------- |
| F1 | drop the `stateful` check of `is_closed_definition` | not detected: every stateful expression also sets `contextual`, so the fault is equivalent (see the plan section 評価の途中で見つけた条件の変更) |
| F1b | drop the `contextual` and `stateful` checks | `closed_function_controls_keep_their_responses_and_work` (state-reading definition), `a_definition_that_reads_state_or_its_frame_is_not_closed` |
| F2 | record lazy functions that hold an argument frame | `closed_function_controls_keep_their_responses_and_work` (`T == G(5)` gives `Invalid lexical reference`) |
| F3 | do not charge the hit | `closed_function_controls_keep_their_responses_and_work`, `function_applications_reach_the_nesting_limit_within_the_required_stack`, `nested_updates_reach_the_nesting_limit_within_the_required_stack` (exact work). The identity and the budget-boundary tests still pass, because they measure W with the same implementation. |
| F4 | materialize the function and record the scalar | `closed_function_controls_keep_their_responses_and_work` (unselected key error), `a_closed_function_body_keeps_its_nesting_limit_after_an_earlier_reference` |
| F5 | evaluate the key body at the recorded absolute depth | `a_closed_function_body_keeps_its_nesting_limit_after_an_earlier_reference` |

F3 through the four TS paths was not run: the Rust tests already detect it.
