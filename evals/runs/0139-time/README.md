# 0139-time

[plan 0139](../../plans/0139-mimalloc-allocator.md) の、`evals/experiments/temporary-allocations/` の `tuple_sets` と `tagged_union` の時間。`time-0137.py` を引数だけ変えて使った。before（1adea0b12 の木）と after（mimalloc の木）の release の `idealis-core` に、JSONL の `check-tla`（IR v2、maxWork 2^53 − 1）を 1 回ずつ流し、子 process の user CPU を記録した。before / after の順を 1 回ごとに入れ替え、各 3 回。値は `timings.json`。

- 状態・生成・work・status は 6 回ずつすべて同じ（`tuple_sets` は 3,721 / 7,321 / 223,729,949、`tagged_union` は 3,001 / 3,001 / 300,124,011、status は `complete`）。
- 測定の間、host の load は 1 分平均で 6〜10 だった。時間は参考値。

| 入力           | before（user 秒、3 回） | after（user 秒、3 回） | 中央値の比 |
| -------------- | ----------------------- | ---------------------- | ---------: |
| `tuple_sets`   | 10.02、10.30、10.10     | 10.15、9.93、9.68      |       0.98 |
| `tagged_union` | 15.07、16.74、15.26     | 15.35、16.11、16.58    |       1.06 |

`tagged_union` は、3 回の中で 15.07〜16.74 秒に揺れていて、1.06 は揺れの幅に収まる。この 2 入力は、確保が自己時間の大きな割合を占めない。
