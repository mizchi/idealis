# 0142-time

[plan 0142](../../plans/0142-compare-identity.md) の #165 の再現の時間。`evals/experiments/set-operators/measure.ts`（plan 0138 の driver）に、before と after の release の `idealis-core` を渡した（`node dist/evals/experiments/set-operators/measure.js <before> <after>`）。`cap`・`cup`・`eq`・`full` の 4 変種を、before・after を交互に 3 回ずつ、JSONL の `check-tla`（IR v2、1 worker）で流し、子 process の user CPU を記録した。TLC（java）は流していない。

- before は基準 50c703bae の release の `idealis-core`（sha256 `c2bb86fc23db042236b115fe039019b6a79648386aff13edd127c03c30a1c310`）。after は最後の commit（a85893b7f）の release の `idealis-core`（sha256 `5d374fc56f12d4bcd7945e93075883f4a32666238880354e8d656a1628ea33d7`）。結果は `result.tsv`。
- `result-scalar-path.tsv` は、同じ手順で 458197085 の release の `idealis-core`（sha256 `efde292d1259fe6568d8e2b95c9c84b10deb65a5ef05481a9da990b7c0ccf77c`）を測った先の run（最後の commit は、計数器の呼び出しを `cfg(all(test, debug_assertions))` にしただけで、release の binary のコードは同じ）。load は 1 分平均で 3.6〜4.0。
- 状態 10,201・生成 20,201 と、変種ごとの work は、before と after のすべての回で同じ。status は `complete`。
- host: Apple M5 Pro。`result.tsv` の load は 1 分平均で 4.5〜6.8（別の作業が走っていた）。

| 変種 | work | before の中央値（秒） | after の中央値（秒） | after / before | `result-scalar-path.tsv` の after / before |
| --- | ---: | ---: | ---: | ---: | ---: |
| `cap` | 33,448,376 | 1.51 | 1.45 | 0.960 | 1.024 |
| `cup` | 33,427,973 | 1.70 | 1.70 | 1.000 | 1.006 |
| `eq` | 30,862,724 | 0.78 | 0.81 | 1.038 | 0.973 |
| `full` | 97,505,757 | 4.01 | 4.04 | 1.007 | 0.985 |

plan の採用条件（a）状態・生成・work・status が両側で同じ、（b）変種ごとの after / before の中央値が 1.05 以下、は満たした。before の 3 回と after の 3 回のばらつきは、中央値の差と同じ桁で、この変更が user CPU を下げたとは言えない。
