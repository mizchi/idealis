# 0136-stack

[plan 0136](../../plans/0136-let-values.md) の stack の条件。0119 の `evals/experiments/call-depth/stack-harness/` と `stack.ts` で、受理される最大の大きさ（`crates/rtlc/tests/evaluation_stack.rs` の境界）とその次の大きさについて、結果が 1 MiB で得られる結果と一致する最小の stack（KiB、4 KiB 刻み）を、before（af420a4de にテストを足した木）と after で、release と debug の harness で測った。before の harness も `let-capture` の kind を持つ（テストの file を足した木から作った）。

- 条件（0119）: 受理される最大の大きさでの最小の stack が、release で 1,024 KiB 以下、debug で 6,144 KiB 以下。
- 結果: すべてのセルで、before と after の結果（complete・次の大きさの `Safety evaluation nesting exceeds 256`）が同じ。最大は release が 292 KiB（before も 292 KiB）、debug が 2,420 KiB（before は 2,372 KiB）で、条件を満たす。
- 増えたセルは、capture を持つ引数なしの呼び出しを段ごとに通る形。`capture` 254 は release で 68 から 212 KiB、debug で 756 から 1,140 KiB。`let-capture` 127 は release で 180 から 260 KiB、debug で 1,188 から 1,396 KiB。`call` 255 は 84 から 116 KiB。その他のセルは同じか、debug で 4〜64 KiB の増加（`forward` 254 は 756 から 804）。
- `let-capture` は、この iteration で足した kind（各段が capture を持つ引数なしの定義で、前の段を呼ぶ）。before の最大は 127 段、128 段で `Safety evaluation nesting exceeds 256`。
- 出力は `{before,after}-{release,debug}.json`（`stack.ts` の測定）と `.txt`（要約）。

| cell | release before | release after | debug before | debug after |
| --- | ---: | ---: | ---: | ---: |
| operator 245 | 292 | 292 | 1348 | 1348 |
| operator 246 | 292 | 292 | 1364 | 1364 |
| value 122 | 148 | 148 | 1476 | 1476 |
| value 123 | 148 | 148 | 1476 | 1476 |
| call 255 | 84 | 116 | 916 | 980 |
| call 256 | 84 | 116 | 932 | 980 |
| membership 243 | 212 | 212 | 2020 | 2020 |
| membership 244 | 212 | 212 | 2036 | 2036 |
| binding 231 | 84 | 84 | 516 | 516 |
| binding 232 | 84 | 84 | 516 | 516 |
| enabled 239 | 148 | 148 | 1828 | 1844 |
| enabled 240 | 148 | 148 | 1828 | 1828 |
| bind-run 231 | 132 | 132 | 660 | 660 |
| bind-run 232 | 132 | 132 | 660 | 660 |
| lazy 122 | 132 | 132 | 1956 | 1956 |
| lazy 123 | 132 | 132 | 1972 | 1972 |
| temporal 255 | 84 | 84 | 1204 | 1204 |
| temporal 256 | 84 | 84 | 1204 | 1204 |
| forward 254 | 68 | 68 | 756 | 804 |
| forward 255 | 68 | 68 | 724 | 788 |
| capture 254 | 68 | 212 | 756 | 1140 |
| capture 255 | 68 | 196 | 724 | 1124 |
| mixed 254 | 68 | 132 | 756 | 980 |
| mixed 255 | 68 | 132 | 724 | 948 |
| forward-set 250 | 212 | 212 | 2372 | 2420 |
| forward-set 251 | 212 | 212 | 2372 | 2420 |
| forward-function 249 | 132 | 132 | 2308 | 2356 |
| forward-function 250 | 132 | 132 | 2324 | 2372 |
| update 243 | 132 | 132 | 1780 | 1780 |
| update 244 | 132 | 132 | 1780 | 1780 |
| function 62 | 52 | 52 | 740 | 740 |
| function 63 | 52 | 52 | 724 | 724 |
| action 255 | 148 | 148 | 1956 | 1956 |
| action 256 | 148 | 148 | 1892 | 1892 |
| record-hit 249 | 100 | 100 | 1748 | 1764 |
| record-hit 250 | 100 | 100 | 1716 | 1748 |
| let-capture 127 | 180 | 260 | 1188 | 1396 |
| let-capture 128 | 180 | 260 | 1204 | 1396 |
