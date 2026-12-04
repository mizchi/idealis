# 0140-time

[plan 0140](../../plans/0140-call-arguments.md) の再現入力の時間と TLC との一致。`evals/experiments/call-arguments/time-0140.py` が、before（基準 50c703bae の release の `idealis-core`、sha256 `66a6c1f8f53f093f914be3d9031ade7bee1e57dfe652c54b4bdcde2da0e718d8`）、after（実装の木 1e411f5db の release、sha256 `f4f04b975bf278e5a04996a3bb59c1fba8ea9e3fd0e9f78af284831f57d3e99e`）、TLC の順を 1 回ごとに入れ替え、各 3 回流した。idealis は JSONL の `check-tla`（IR v2、1 worker）、TLC は `tla2tools.jar`（sha256 `936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88`、`TLC2 Version 2.19`、`-workers 1`、Temurin 21）。値は子 process の user CPU で、`timings.json` にある。

- 状態 22,801・生成 45,301 は 9 回すべてで同じ（TLC を含む）。work は before と after の 6 回で 159,081,677。status は `complete`。
- host: Apple M5 Pro。測定の間の load は 1 分平均で 7〜11（別の作業が走っていた）。

| | user CPU（秒、3 回） | 中央値 | before との比 |
| --- | --- | ---: | ---: |
| before | 12.97、12.62、12.65 | 12.65 | 1 |
| after | 7.55、7.62、7.56 | 7.56 | 0.60 |
| TLC | 4.23、4.29、4.17 | 4.23 | 0.33 |

after は TLC の 1.79 倍（before は 2.99 倍）。
