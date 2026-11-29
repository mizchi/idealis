# 0129-faults

Patches: `evals/experiments/work-width/faults/*.patch` (sha256 in `manifest.json`). Each was applied to a scratch copy of the worktree (own target directories), the detectors ran, the patch was reverted and the restored files were compared byte for byte (`restore.txt`). Failure excerpts: `excerpts.txt`. Run names, exit codes and wall times: `../0129-audit/commands.tsv`.

Detector codes: R1 `idealis-core` test `work_width` (debug); R2/R3 rtlc unit tests of `safety_work` and `safety_values`; R8 rtlc `coverage::tests`; R7b `idealis-check` non-ignored `work_width` test; R7 the ignored release test; R6 the three ignored release tests; R5 `dist/tests/work-width/contract-test.js` (Wasm and native); R4 `tests/safety.vitest.test.ts`.

| ID | Detected by (observed) | Missed by (observed) | Prediction |
|---|---|---|---|
| F-none | nothing fails | | baseline |
| F1 | R5 Wasm: `bounded / work`, work 4,294,977,296 at 2^32 + 10,000 (4 cells) | R1, R2/R3, R6 | held |
| F2 | R1 `check-safety` worker 2 and `check-safety-parallel` at 2^32 + 10,000: `bounded / work` (87 states, work 10,003) | R2/R3, R5, R6 (worker 4) | held (counts differ from the probe, plan says not to compare them) |
| F3 | R6 sequential: work 4,294,967,295 instead of 4,530,651,209; R6 worker 4 also fails | R1, R2/R3, R5 | held, one more detection than predicted (plan 63cda319, item 3) |
| F4 | R7: `Unknown` / `Budget work`; R7b: `Holds` instead of `Error` | | held, one more detection than predicted (item 3) |
| F5 | R1 refusal cells (wire and Rust API), R5 refusal cells, R7b | R2/R3 | held |
| F6 | R1, R5, R7b | R2/R3 | held |
| F7 | R4 `Invalid safety result count` on the 2^32 + 10,000 acceptance (two tests) | R5 | held |
| F8 (isInteger and no work/generated limit) | R4 `Missing expected exception` | R5 | held (definition changed by plan 63cda319, item 4) |
| F8b (only isSafeInteger to isInteger) | none | R4, R5 | equivalent mutant, recorded (item 4) |
| F9 | R8 (r4): row generated 4,999,999,999, expected 9,294,967,295 | R1, R2/R3, R5, R6, R7b, R7 | held after the R8 input change (item 2) |

Superseded results, kept in the commands table: the first F7, F8 and F8b R5 runs used native and Wasm binaries left over from F6 and are invalid; the first R8 filter matched no test; the first F9 pass used R8 with generated 3,000,000,000, which F9 does not change (plan item 2).
