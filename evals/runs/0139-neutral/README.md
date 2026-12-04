# 0139-neutral

[plan 0139](../../plans/0139-mimalloc-allocator.md) の、中立の生成入力 4 件の時間。before（1adea0b12 の木）と after（mimalloc の木）の release の `idealis-core` に、JSONL の `check-tla`（IR v2、1 worker）を 1 回ずつ流し、子 process の user CPU を記録した。before / after の順を 1 回ごとに入れ替え、各 3 回。値は `timings.json`。

入力は、CASE 30 arm の `VariantTag` 比較（`case`）、表の lookup（`table`）、定数の参照を演算子の中から行うもの（`const_op`）とその対照（`const_tag`）。生成した入力で、この repository にはない。状態・生成・work・status は 24 回すべてで同じ。測定の間、host の load は 1 分平均で 6〜10 だった。

| 入力        | before（user 秒、3 回） | after（user 秒、3 回） | 中央値の比 |
| ----------- | ----------------------- | ---------------------- | ---------: |
| `case`      | 14.64、15.00、15.28     | 14.03、14.43、14.66    |       0.96 |
| `table`     | 11.86、11.73、11.54     | 8.88、8.83、8.90       |       0.76 |
| `const_op`  | 7.59、7.24、7.08        | 6.22、6.22、6.27       |       0.86 |
| `const_tag` | 2.65、2.94、2.98        | 2.36、2.48、2.65       |       0.84 |
