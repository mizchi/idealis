# 0137-time

[plan 0137](../../plans/0137-temporary-allocations.md) の中立の再現入力の時間。`evals/experiments/temporary-allocations/time-0137.py` が、before（af420a4de の木）と after（実装の木）の release の `idealis-core` に、JSONL の `check-tla`（IR v2、maxWork 2^53 − 1）を 1 回ずつ流し、子 process の user CPU を記録した。入力は同じ directory の `tuple_sets` と `tagged_union`。before / after の順を 1 回ごとに入れ替え、各 3 回。値は `timings.json`。

- 状態・生成・work は before と after の 6 回すべてで同じ（`tuple_sets` は 3,721 / 7,321 / 223,729,949、`tagged_union` は 3,001 / 3,001 / 300,124,011）。status は `complete`。
- 測定の間、host の load は 1 分平均で 8〜16 だった（別の作業が走っていた）。時間は参考値で、判定に使わない。
- 時間は plan 0137 の予算の対象ではない。確保の回数が判定の対象。

| 入力 | before（user 秒、3 回） | after（user 秒、3 回） | 中央値の比 |
| --- | --- | --- | ---: |
| `tuple_sets` | 15.24、13.86、13.68 | 14.82、15.03、12.88 | 1.07（平均は 14.26 と 14.24 で同じ。揺れが差より大きい） |
| `tagged_union` | 17.88、18.19、18.52 | 16.12、15.91、15.48 | 0.87 |

`tuple_sets` は issue の記載（13.5 秒から 12.3〜13.0 秒）のような差を、この測定では分離できなかった。
