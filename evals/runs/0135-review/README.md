# 0135-review

Review round of PR #161 for plan `0135-nullary-function-memo` (see the plan section 評価の途中で見つけた条件の変更 item 4 and the section レビューの回 of the iteration).

`red.txt` is `cargo test --test evaluation_stack a_head_warmed_from_a_recursive_caller_keeps_the_recursive_limit_for_later_references` on the pushed head fa5c82fc1 (the new test with the previous implementation): the reference after a recursive warm-up is `complete reason=- states=1 generated=2 work=38`, where the same reference without the warm-up is `bounded reason=evaluation states=0 generated=0 work=7`. The test is in the commit before the fix.

After the fix: `evaluation_stack` 20 of 20 pass; the other rtlc and rtla-compiler tests are unchanged. `gate-summary.txt` lists the exit codes of the full pass (fmt, clippy for idealis-core, `just rtlc-test`, `compiler-test`, `portable-test`, `safety-test`, `wasm-test`, `check`, `support-check`, `evaluate`, `replay-evaluation`), all 0.

The first fault pass `0135-faults` is restored unchanged from its original commit; the second pass is `0135-faults-r2`.

`0135-faults` is the first pass as first committed, with one exception: in `F2.diff` and `F5.diff` the identifier of the pre-rename local variable (a word the publication scan refuses) was replaced by `captured` in the context lines, . Nothing else in the run changed. `0135-faults-r2` was produced after the local variables were renamed and needs no such edit.
