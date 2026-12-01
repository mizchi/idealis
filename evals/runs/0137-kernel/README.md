# 0137-kernel

[plan 0137](../../plans/0137-temporary-allocations.md) の Criterion。

## 条件

- 手順は plan 0121 と同じ。20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before（`oracle-tuning/kernel.js`）。before と after の bench の binary を別々に置き、3 回（kernel-1〜3）流した。
- before は af420a4de（plan とテストの file だけを足した木）の bench の binary（sha256 `e8e612ed821add4f4272a3840b4348ec239f9570fc8974a7c721e0733dfee0d3`）、after は実装の木の binary（sha256 `ff1e316527b8044541b1aec1f92c151a7d46c0253ad60d9b75c88eeeed2c4ee1`）。bench の source（`crates/rtlc/src/benchmarks.rs`）の sha256 は両方とも `fd397e425869deed5be9192e5f0fd9457299e6a6f2c8d4881c70dc2f352d74c3`。
- 入力（`.artifacts/criterion-safety/inputs.json`、sha256 `47ec04c10765b861ba1f93f1cc92eeb2f0c0ad5c7fb2da3834ac6d0607e9adde`）は、`crates/rtlc/src/bench-fixtures.json` の 4 入力に、`evals/experiments/call-by-need/bench-inputs-0121.py`（既存の v2 の 9 セル）と `evals/experiments/temporary-allocations/bench-inputs-0137.py`（この変更で足した `v2-tuple-sets` と `v2-variant-tag`）を重ねたもの。before と after が同じ file を読む。
- 36 関数: 元の 14 関数（`membership/*`、`search/{counter-product,function-cube,parallel-channels,linear-ring}/{1,8}`、`values/*`）、既存の v2 の 9 セルの 1 worker と 8 worker（18 関数）、足したセルの 1 worker と 8 worker（4 関数）。
- host: Apple M5 Pro。測定の間の load は 1 分平均で 8〜16 だった（別の作業が走っていた）。比は揺れる。plan 0137 の規則は、再現する後退（3 回のうち 2 回で 10% を超える）だけを数える。
- `ratios.tsv`: セルごと・run ごとの before の中央値（2 つの before の run）、after の中央値（2 つの after の run）、after / before。単位は ms。

## 結果

| 分類 | after / before の範囲（3 回、36 関数のうち） | 規則 | 結果 |
| --- | --- | --- | --- |
| 元の 14 関数 | 0.902〜1.083 | 10% | 3 回のうち 2 回で 10% を超えるセルはない（最大は `search/function-cube/8` の 1.083・0.907・1.070） |
| 既存の v2 の 18 関数 | 0.842〜1.110 | 10% | 同上（`v2-forward/1` の 1.110 は 3 回のうち 1 回で、ほかの 2 回は 1.010 と 0.984） |
| `v2-tuple-sets`（足した） | 0.815〜0.916 | 後退しないこと | 満たす（速くなった） |
| `v2-variant-tag`（足した） | 0.867〜0.894 | 同上 | 満たす（速くなった） |

`v2-nested-argument` は 0.882〜0.975、`values/*` は 0.912〜1.003、`membership/*` は 0.912〜0.968 だった。
