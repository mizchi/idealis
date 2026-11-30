# 0136-repro

[#126](https://github.com/mizchi/idealis/issues/126) の鎖の再現（`inputs/Repro_let_D4.tla`〜`D7.tla`。`Repro.cfg` と合わせて、各段が前の段の record を 4 回読む `Step(n)` の LET の鎖。`Next == \E n \in 0..20000 : x < 3 /\ x' = x + (Step(n) % 2) + 1`）を、release の `idealis-core` に JSONL の `check-tla`（IR v2、`CHECK_DEADLOCK FALSE`、maxDepth 4294967295、maxStates 10,000,000、maxWork 2^53 − 1）で流した。

- before: af420a4de の release の `idealis-core`（sha256 `dab8f6b292fec378f294c7db734e8b559b8a337e24b318c0dd816c1f571cbb93`）。after: 実装の release の `idealis-core`（sha256 `527559208966dbb1ecc4eb1bdaca14940315a128cd088e5b2530281e5feda05e`）。
- `drive.py` が段ごとに after を 3 回、before を D=4・5 は 3 回、D=6・7 は 1 回流し、1 行ずつ `results.jsonl` へ追記する（排他的に作成）。`sourceSha256` が入力を指す。1 度に 1 つのプロセスだけを動かし、重い実行の枠を 2 つとも取った。時間は参考値で、判定に使わない。
- 状態・生成は、D によらず before と after で同じ（5 / 60,004）。work は同じ入力で 3 回とも同じだった。

| D | 状態 / 生成 | work before | work after | before / after | 時間 before（中央値、回数） | 時間 after（中央値、回数） |
| -: | --- | ---: | ---: | ---: | ---: | ---: |
| 4 | 5 / 60,004 | 292,074,617 | 2,800,154 | 104 | 3.63 秒（3） | 0.12 秒（3） |
| 5 | 5 / 60,004 | 1,290,524,537 | 3,280,178 | 393 | 14.88 秒（3） | 0.14 秒（3） |
| 6 | 5 / 60,004 | 5,652,982,649 | 3,760,202 | 1,503 | 60.07 秒（1） | 0.16 秒（3） |
| 7 | 5 / 60,004 | 24,577,448,825 | 4,240,226 | 5,796 | 247.54 秒（1） | 0.18 秒（3） |

after の W(D + 1) − W(D) は、D=4 → 5、5 → 6、6 → 7 のすべてで 480,024（= 8 × 60,003）。D=7 の after（4,240,226）は D=4 の before（292,074,617）より小さい。plan の予測のとおり。
