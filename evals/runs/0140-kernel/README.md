# 0140-kernel

[plan 0140](../../plans/0140-call-arguments.md) の Criterion。

## 条件

- 手順は plan 0137 と同じ。20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before（`oracle-tuning/kernel.js`）。`temporary-allocations/kernel-0137.sh` で 3 回（kernel-1〜3）流した。bench の binary は `temporary-allocations/freeze-0137.sh` で凍結した。
- before は b1c43b422（基準 50c703bae に plan とテストの file だけを足した木）の bench の binary（sha256 `bf503c7fba314a4ffd5e8e894528bae804d7b2199d38e2e459537afece96f192`）、after は実装の木 1e411f5db の binary（sha256 `a49a0a974aa14bab4d01c3630b625967b809462cbe1226e1707c7685f7278934`）。bench の source（`crates/rtlc/src/benchmarks.rs`）の sha256 は両方とも `fd397e425869deed5be9192e5f0fd9457299e6a6f2c8d4881c70dc2f352d74c3`。`manifest.json` は kernel-1 のもの（3 回とも同じ binary と入力）。
- 入力（`.artifacts/criterion-safety/inputs.json`、sha256 `b6875aaa37852dfdbb5a46b7ed2311bf44121f0f197f600fe5cb83dcf550ca5c`）は、plan 0136 の入力（sha256 `d109076fcc3d75d3b19f9f228f94db066e3a3958eae062b2cd354ba0e0b5f622`）に、`evals/experiments/call-arguments/bench-inputs-0140.py` が足した `v2-call-args`（状態 49・生成 85・work 259,433）を重ねたもの。before と after の木に同じ file を置いた。
- 42 関数: 元の 14 関数、既存の v2 の 13 セルの 1 worker と 8 worker（26 関数）、足したセルの 1 worker と 8 worker（2 関数）。
- host: Apple M5 Pro。load は 1 分平均で開始時 6、終了時 4（別の作業が走っていた）。
- `ratios.tsv`: セルごと・run ごとの before の中央値（2 つの before の run）、after の中央値（2 つの after の run）、after / before。単位は ms。

## 結果

| 分類 | after / before の範囲（3 回） | 規則 | 結果 |
| --- | --- | --- | --- |
| 元の 14 関数 | 0.940〜1.069 | 10% | 3 回のうち 2 回で 10% を超えるセルはない（最大は `search/linear-ring/1` の 1.069・0.998・1.010） |
| 既存の v2 の 26 関数 | 0.607〜1.014 | 10% | 同上 |
| `v2-call-args`（足した） | 0.496〜0.557 | 後退しないこと | 満たす（速くなった） |

既存の v2 のセルでは、`v2-let-forward` 0.607〜0.651、`v2-let-rekey` 0.660〜0.743、`v2-hit` 0.706〜0.810、`v2-let-miss` 0.730〜0.810、`v2-call-rekey` 0.787〜0.841 が速くなった。どれも呼び出しの frame を状態ごとに作るセル。
