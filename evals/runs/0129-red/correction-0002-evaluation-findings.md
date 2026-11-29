# correction-0002: evaluation findings (plan 0129, sha256 63cda3191c703f4efeee0971edefa0181eeff3e61e310b22baa9056c47f71136, section 「評価の途中で見つけた条件の変更」)

Item 2 (Stage T correction): R8 `a_row_counts_past_the_u32_ceiling_in_one_record` in `crates/rtlc/src/safety_coverage.rs` passed generated 3,000,000,000 (below 2^32), so F9 (`generated as u32`) changed nothing. The generated input of `record` becomes 5,000,000,000 and the expected row generated 4,294,967,295 + 5,000,000,000 = 9,294,967,295. Nothing else in the test changes (attempts/enabled 4,294,967,296, work 9,294,967,295, unattributed_work 0).

Item 1 (type-only edit, not a Stage T file): `crates/rtla-compiler/tests/partial_order.rs:72` `count as u32 + 5` becomes `count as u64 + 5`.

Frozen list: `frozen-pre-0002.txt` keeps the old list; `frozen.txt` carries the new whole-file digest of `crates/rtlc/src/safety_coverage.rs`. The mixed-file rule (compare from `#[cfg(test)]` to the end) uses the updated copy in target/0129-stage-i/frozen-copy/.
