# 0141-stack

[plan 0141](../../plans/0141-closed-constant-calls.md) の stack の条件。0119 の `evals/experiments/call-depth/stack-harness/` と `stack.ts` で、受理される最大の大きさ（`crates/rtlc/tests/evaluation_stack.rs` の境界）とその次の大きさについて、結果が 1 GiB で得られる結果と一致する最小の stack（KiB、4 KiB 刻み）を、before と after で、release と debug の harness で測った。時間は測っていない。

- before は 50c703bae に、この PR の `crates/rtlc/tests/stack_programs/mod.rs`（`closed-operator` と `closed-alternating` の kind を持つ）を置いた木から作った harness（release の sha256 `537a1020b2203e2d37a33a0d7ed2bebba25dac81a7733e80cb6963ae30f4cd59`）。after は 48d6b8833 の harness（release の sha256 `4c1f2b0f612840b7c10048c994aaa59a0588b0f9d42b8302fd84dd9bb6bf2e02`）。
- 条件（0119）: 受理される最大の大きさでの最小の stack が、release で 1,024 KiB 以下、debug で 6,144 KiB 以下。
- 結果: 42 セルすべてで、before と after の結果（受理の大きさで complete、次の大きさで `Safety evaluation nesting exceeds 256`）が work を除いて同じ。最大は release が 292 KiB（before も 292 KiB）、debug が 3,172 KiB（before も 3,172 KiB）で、条件を満たす。
- 足した kind の境界は before と after で同じ。`closed-operator` は 125 段で complete（work は before 1,005、after 756）、126 段で拒否。`closed-alternating` は 84 段で complete（work は before 508、after 257）、85 段で拒否。どちらも `evaluation_stack.rs` の境界のテストにした。
- 増えたセルは、閉じた引数なしの定義を引数を持つ frame や根から呼ぶ入口で `eval_closed_nullary_call` の frame を 1 つ通る形。`closed-alternating` 84 は release で 148 から 164 KiB、debug で 1,076 から 1,140 KiB。`call` 255 は release で 116 から 132 KiB、debug で 980 から 1,028 KiB。`value` 122 は release で 164 から 180 KiB。その他のセルは同じか、debug で 16 KiB 以内の差。
- 出力は `{before,after}-{release,debug}.json`（`stack.ts` の測定）と `.txt`（要約）、表は `table.md`。
