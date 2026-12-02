# 0136-kernel

[plan 0136](../../plans/0136-let-values.md) の Criterion と確保。

## 条件

- 手順は plan 0121 と同じ。20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before（`oracle-tuning/kernel.js`）。`compact-functions/freeze.js` で kernel の binary を凍結した（plan 名 `0136-let-values`）。
- before は af420a4de（テストの file だけを足した木）、after は各 run の実装。binary の sha256 は `kN-result.json` の `manifest.metadata`。bench の source（`crates/rtlc/src/benchmarks.rs`）の sha256 は両方とも `fd397e425869deed5be9192e5f0fd9457299e6a6f2c8d4881c70dc2f352d74c3`。
- 入力は `evals/experiments/call-by-need/bench-inputs-0121.py`（既存の v2 のセル）に `bench-inputs-0136.py`（`v2-let-miss`・`v2-let-rekey`・`v2-let-forward`・`v2-let-chain`）を重ねたもの（sha256 `d109076fcc3d75d3b19f9f228f94db066e3a3958eae062b2cd354ba0e0b5f622`、before と after の木に同じ file を置いた）。40 関数（元の 14 関数と、v2 の 13 セルの 1 worker と 8 worker のうち 26 関数）。host: Apple M5 Pro。重い実行の枠を 2 つとも取って流した。測定の開始時の load は 1 分平均で 2〜3。
- `kN-result.json` が集計（2 つの before と 2 つの after の平均の比）、`kN-ratios.txt` が `v2-*` の before・after（ms）と比、`allocations.txt` が確保の回数。

## run

最終の木は、clippy の `box_collection` のため、行の表の型を `Box<Vec<Row>>`（k0〜k7 の実装）から `Box<RowTable>`（`Vec<Row>` の newtype）に変えた。配置・確保・論理は同じで、Criterion は測り直していない。

| run | 実装 | 目的 |
| --- | --- | --- |
| k0 | 行の表が hash map、転送の `Argument` が作るときに元を解決 | 最初の測定。`v2-let-miss` 1.66・1.62、`v2-call-rekey` 1.22（既存のセルが 10% 以上後退）。plan の表で (A) と (B) を両方入れる場合 |
| k1 | (B) 行を `Vec`・key を行の中（capture 2 つ以下）。`let_request` の最初に、呼び出し側の frame が引数も capture も持たない場合を判定して返す | `v2-let-miss` 1.41・1.33。`v2-call-rekey` は 1.07・1.09 に戻った（k0 の後退は、記録の場所がないと分かる前に key を確保していたため） |
| k2〜k4 | (A) 元の解決を最初の key まで遅らせ、`Resolution::Forwarding` の中に持つ。記録の場所を借用にし、表を `Option<Box<Vec>>` にした。判定・表の操作を `#[inline]` | `v2-let-miss/1` 1.204・1.219・1.291。k4 は host の雑音が大きく、既存のセルも 1.16 まで揺れた |
| k5〜k7 | k2〜k4 に加えて、key の部品を 16 byte にし、記録しない呼び出しの経路を元のコードと同じ形に戻した | 最終 |

k0〜k4 は最終の実装ではない。plan の規則（再現する後退だけを数える。3 回のうち 2 回）の対象は、最終の k5〜k7。

## 最終（k5〜k7）の比（after / before）

| セル | k5 | k6 | k7 | 予算・規則 | 結果 |
| --- | ---: | ---: | ---: | --- | --- |
| `v2-let-miss`（1 worker） | 1.195 | 1.176 | 1.242 | ≤ 1.2167（A = 6 から (6 + 1) / 6 + 0.05） | 3 回のうち 2 回で満たす。k7 の 1.242 は 1 回だけで、再現しない |
| `v2-let-miss`（8 worker） | 1.159 | 1.191 | 1.206 | 同上 | 3 回とも満たす |
| `v2-let-rekey`（1・8 worker） | 0.959・0.975 | 0.967・0.974 | 0.954・0.963 | 同上 | 満たす（速くなった） |
| `v2-let-forward`（1・8 worker） | 1.078・1.075 | 1.068・1.065 | 1.059・1.062 | 同上 | 満たす |
| `v2-let-chain`（1・8 worker） | 0.003 | 0.003 | 0.003 | 10% の規則 | 満たす（約 340 倍速い） |
| 既存のセルの最大 | `v2-call-rekey/8` 1.080 | `v2-call-rekey/1` 1.071 | `v2-call-rekey/8` 1.073 | 10% の規則 | 満たす |
| 元の 14 関数 | 0.982〜1.015 | 0.955〜1.015 | 0.953〜1.023 | 10% の規則 | 満たす |

既存の v2 のセルは `v2-hit` 1.025〜1.036、`v2-call-miss` 1.004〜1.021、`v2-forward` 1.007〜1.020、`v2-no-repeat` 1.001〜1.018、`v2-function-argument` 0.999〜1.031、`v2-large-argument*`・`v2-nested-argument` 0.996〜1.030。

## 確保

`crates/rtlc/tests/let_value_allocations.rs`（debug、thread-local の数える allocator）。

| 項目 | before | after | 予算 |
| --- | ---: | ---: | --- |
| miss 1 回あたり（`v2-let-miss` の形） | 6（A） | 6 | A + 1 以下 |
| 同じ LET の 2 回目の参照 1 回あたり | 6 | 0 | before より少ない |
| 1 つの frame の 24 個の LET の合計 | 1,907 | 1,912 | 1,907 + 24 + 1 + ⌊log2 24⌋ + 1 以下 |
| capture のない 24 個の呼び出しの合計 | 508 | 508 | before と同じ |

A = 6 から、時間の予算は (6 + 1) / 6 + 0.05 = 1.2167。key は capture が 2 つ以下なら確保しないので、miss の確保は増えない。
