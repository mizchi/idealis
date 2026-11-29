# 0129 Stage T: Red on before (base 39f7fbfb5, product untouched)

Plan sha256 158378cf639f288bc192f6b7469a19ef00ad158f0a6444ed1e2e1afa7209b0cc (unchanged at start and end).
Logs: target/0129-stage-t/*.log. Release builds and runs use private target dirs under target/0129-stage-t/.
Native and Wasm binaries of before (built into core-bin) were copied to the git-ignored default paths that tests/ci/tlc-build.ts names, for R5.

## Rust, idealis-core (R1, R6)

| Test | Command | Exit | Observed on before | Predicted | Match |
|---|---|---|---|---|---|
| whole `work_width.rs` (real file) | cargo test --test work_width | 101 | compile error `literal out of range for u32` at the 2^53 and u64-max literals of REFUSED_BOUNDS (r1-before-compile.log) | Rust API cells: u32 literal compile error | yes |
| R1 wire cells (scratch copy of the file without the Rust API cells: REFUSED_BOUNDS and `the_rust_api_refuses_the_same_widths_as_the_wire`; scratch deleted) | cargo test --test work_width_scratch | 101 (2 control-style pass groups below) | `widths::*` (8 kinds) and `worker_side_cost_*` (3): width 4294977296 gives ``invalid value: integer `4294977296`, expected u32`` (4294967295 passes first); `refusals::*` (8 kinds), `a_refused_job_is_reported_at_its_position_in_a_batch`: 2^53 gives ``expected u32`` instead of the refusal text (batch: whole request refused instead of job-position error); `decode_errors_for_a_malformed_maxwork_name_u64`: `-1` gives ``expected u32`` | 2^32+10000 and 2^53-1 refused with `expected u32`; 2^53 and u64 max wording differs | yes (r1-before-wire.log) |
| R1 `small_inputs_match_the_fixed_tlc_counts` | scratch | pass | complete 1331 / 3631 / depth 30, work 86449 (WorkBudget) and 204978 (WorkBudgetNext) | plan's probe values | yes (control) |
| R1 `a_zero_budget_keeps_its_wording` | scratch | pass | `Invalid safety program or bounds` | today's wording | yes (control) |
| R1 `two_to_the_64_is_a_protocol_error_at_decode` | scratch | pass | protocol error, next request completes | protocol at decode | yes (control) |
| R1 `an_engine_keeps_answering_after_a_refusal` | scratch | pass | protocol refusal (whole request for the batch kind), next request completes | pass | yes (control) |
| R6 `work_width_sequential_check_completes_with_the_fixed_tlc_counts` | cargo test --release --test work_width_scratch -- --ignored (RSS cap 8 GiB, by PID) | 101 | ``invalid value: integer `8589934592`, expected u32`` | `expected u32` | yes |
| R6 `work_width_four_workers_complete_with_the_fixed_tlc_counts` | same | 101 | same `expected u32` | `expected u32` | yes |
| R6 `work_width_the_old_ceiling_still_stops_at_its_budget` | same | pass | exact bounded / work 3263873 / 9723148, depth 349, work 4294967295 | passes on before | yes (control) |

The three R6 tests live in the real file (compile error on before, as above); they were run through the scratch copy for this record. 57.75 s for the run.

## Rust, idealis-check (R7, R7b)

| Test | Command | Exit | Observed | Predicted | Match |
|---|---|---|---|---|---|
| R7b `work_width_budget_beyond_the_wire_range_is_an_error_not_a_truncation` | cargo test --lib work_width | 101 | verdict Holds (budget silently truncated to u32 max); expected Error | Holds instead of Error | yes |
| R7 `work_width_budget_beyond_u32_completes_the_search` (ignored; release) | cargo test --release --lib -- --ignored work_width (RSS cap 8 GiB, by PID) | 101 | verdict Unknown, detail bounded, diagnostics [Budget work]; 83.98 s | Unknown / Diagnostic::Budget work | yes |

## Rust, rtlc unit tests (R2, R3, R8) and type-only changes

| Test | Command | Exit | Observed | Predicted | Match |
|---|---|---|---|---|---|
| R2 two tests in safety_work.rs, R3 two tests in safety_values.rs, R8 two tests in safety_coverage.rs | cargo test --lib | 101 | In the real tree the lib test target fails first on E0308 from the type-only edits in safety_definition_tests.rs (u64 returns) and masks lints (r2r3r8-before.log). With safety_definition_tests.rs temporarily at its base content (restored after, diff intact): 19 errors, all `literal out of range for u32` at safety_work.rs 131/142/149, safety_values.rs 1601-1623, safety_coverage.rs 115-143 (r2r3r8-before-literals.log) | compile error, u32 literal range | yes |
| operators, recursive_actions, fold_order, coverage, dead_bindings (type-only edits) | cargo test --test X | 101 each | E0308/E0277 type mismatches u32 vs u64 | compile break until the widening | yes (expected for type-only edits) |
| evaluation_stack (type-only edit) | cargo test --test evaluation_stack | 0 | 17 passed | passes (format-only use) | yes |
| idealis-core tests/safety.rs (type-only edit) | cargo test --test safety | 0 | 6 passed | passes | yes |

## TypeScript (R4, R5)

| Test | Command | Exit | Observed | Predicted | Match |
|---|---|---|---|---|---|
| R4 `safety results accept work-proportional counts ...` | node --test dist/tests/node.test.js (name pattern) | 1 | PortableCoreError `Invalid safety result count` | `Invalid safety result count` | yes |
| R4 `coverage accepts work-proportional counts ...` | same | 1 | PortableCoreError `Invalid safety coverage count` (first case: wide attempts with a narrow result, ordered first so the coverage count fires before the result decoder) | `Invalid safety coverage count` | yes |
| R4 `backend explicit bounds and progress ...` | same | 1 | BackendContractError `Invalid backend count` | BackendContractError Invalid backend count | yes |
| changed row `{ ...row, work: Number.MAX_SAFE_INTEGER + 1 }` in `coverage validates counts ...` | same file | pass | still refused | passes | yes |
| R5 `... keeps its response across maxWork values` (Wasm and native; Rust frontend check-tla, TS frontend check-safety, prepared check, coverage: 8 tests) | node --test dist/tests/work-width/contract-test.js | 1 | ``PortableCoreError: invalid value: integer `4294977296`, expected u32`` (4294967295 passes first) | `expected u32` | yes |
| R5 `... refuses maxWork 2^53 with a typed protocol error` (8 tests) and `answers the TLC counts and keeps working after a refusal` (2 tests) | same | 1 | PortableCoreError protocol with ``invalid value: integer `9007199254740992`, expected u32`` instead of the refusal text | wording differs | yes |
| R5 `refuses a JSON-unsafe maxWork as a protocol error at decode` (Wasm, native) | same | pass | protocol error | control | yes |

R5 totals: 20 tests, 2 pass (controls), 18 fail for the predicted reasons.

## Fixture facts
fixtures/work-width/: WorkBudget.tla, WorkBudgetNext.tla (quantifier guard placed after the `x < N` bound check; this is the placement for which before gives work 204978, the plan's probe value; with the quantifier first the work is 223491), cfgs for (10,50), (150,1300), Next (10,50). Closed forms asserted: states (N+1)^3, generated 1+3N(N+1)^2, depth 3N; TLC depth is 3N+1 and not asserted by rtlc tests.

## Checks
cargo fmt --check: idealis-core 0, idealis-check 0, rtlc 0. tsc (just build, tsc --noEmit): 0. vp check: 0.
Type-only edits outside the plan's explicit list (needed to compile after the widening): dead_bindings observable/counts tuple (generated u64) and `u32::try_from` of maxWork; fold_order work closures; safety_definition_tests work return types (u64) in three signatures; evaluation_stack `assert_boundary` work parameter.
