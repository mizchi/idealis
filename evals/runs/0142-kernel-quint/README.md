# 0142-kernel-quint

[plan 0142](../../plans/0142-compare-identity.md) の Criterion のうち、rtla-compiler の `quint_generated` bench（公開の Quint 由来のケース、`crates/rtla-compiler/tests/quint-generated.json`）。

## 条件

- 20 samples、warmup 0.5 秒、measurement 1 秒（bench の設定）、before / after / after / before を 3 回（`evals/experiments/compare-identity/quint-0142.sh`）。bench の binary は `freeze-quint-0142.sh` で凍結した。結果の集計は `temporary-allocations/summarize-kernel-0137.py`。
- before は基準 50c703bae の binary（sha256 `d59d42ab6ac813c8200b9cab25ee4f9cefbade0426bebd4f7781078fb56a7c3f`）、after は早期判定を `total` の参照の腕と `comparable` のスカラの経路の後ろへ移した版（458197085）の binary（sha256 `ad3fe70483dbf77b55869a800bda7eb0e6092613edce38a2894810f9beb973b6`）。最後の commit は、計数器の呼び出しを `cfg(all(test, debug_assertions))` にしただけで、この bench（rtla-compiler の bench は rtlc を library として使うので `cfg(test)` ではない）の binary のコードは同じ。bench の source の sha256 `04a69dbb8a71fbf75f3ec088b4a9ba1adfe4f5e45cb7ab0e9747d5e97318f715`、入力の sha256 `997ce21b4cedc4207b00829629a22048d1ce1cb3f0bf8a441ab13d687128ceab` は両方で同じ。
- host: Apple M5 Pro。load は 1 分平均で、終了時に 3 前後（別の作業が走っていた）。
- `ratios.tsv`: セルごと・run ごとの before の中央値（2 つの before の run）、after の中央値（2 つの after の run）、after / before。単位は ms。

## 結果

- 42 セル（parse 6、compile・check・end-to-end が v1・v2 で各 6）の after / before は 0.861〜1.098。3 回のうち 2 回で 10% を超えるセルはない。
- bench が出力する各プログラムの状態・生成・work・IR の大きさ（`IDEALIS_QUINT_PROGRAM`、12 行）は、before と after の 12 回（3 回 × 4）ですべて同じ。
- 入力が小さく、1 セルの before は 1 μs〜数百 μs で、揺れ（`quint-compile/NestedFold/v1` の 0.861〜1.057 など）のほうが大きい。このケースで早期判定の効果は見えず、後退も出ない。
