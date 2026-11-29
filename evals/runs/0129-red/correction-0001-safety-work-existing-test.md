# correction-0001: one type-only edit the plan listed but Stage T missed

Plan 0129 (sha256 158378cf…0b0cc) lists "safety_work.rs の既存の 3 件" among the type-only test edits. Stage T widened the two new R2 tests but left the existing `concurrent_workers_consume_exactly_the_global_budget` with `let consumed: u32`, which cannot compile once `WorkBudget::consume` returns u64 (E0277 / E0308 at the sum and the assert_eq).

Change: `let consumed: u32 = ...` becomes `let consumed: u64 = ...` in that test. Nothing else. The assertion (consumed equals maximum) is unchanged.

Frozen check for files that hold product and test code (`safety_work.rs`, `safety_values.rs`, `safety_coverage.rs`, `idealis-check/src/checkers.rs`): the plan requires product edits in them, so their whole-file digests cannot hold. From here on the frozen check for these four compares only the text from `#[cfg(test)]` (the test module) to the end of the file against the Stage T copy in `target/0129-stage-i/frozen-copy/`; the other 17 entries keep the whole-file digest.
