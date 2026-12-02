# 0141-kernel

[plan 0141](../../plans/0141-closed-constant-calls.md) の Criterion。

## 条件

- 手順は plan 0137 と同じ。20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before（`oracle-tuning/kernel.js`）を 3 回（kernel-1〜3）。bench の binary は `temporary-allocations/freeze-0137.sh` で凍結した。
- before は 50c703bae の bench の binary（sha256 `7676faff092c494fed1b8fa4e95beeef409b9b0b38b68cc561162c250df6f189`）、after は 7da641db6 の binary（sha256 `5e9cfa3ef51ec9cdaf20a7635c787ad62ca44d7897bb9eba409e8f0cfd6c663a`）。bench の source（`crates/rtlc/src/benchmarks.rs`）の sha256 は両方とも `fd397e425869deed5be9192e5f0fd9457299e6a6f2c8d4881c70dc2f352d74c3`。bench の target は `lib.rs` を含み、cfg(test) で build される。この PR の source の差分に cfg(test) の計数器や thread-local はない（`safety_definition_tests.rs` の期待値の 1 行だけが cfg(test) の側）。
- 入力（`.artifacts/criterion-safety/inputs.json`、sha256 `d23e9e2921fcb1a7dae155802ec5a93254e1aff487d7ffedd6b3f9b04ec14c56`）は、`crates/rtlc/src/bench-fixtures.json` に `bench-inputs-0121.py`・`bench-inputs-0136.py` を重ね（途中の file の sha256 は plan 0136 の入力と同じ `d109076fcc3d75d3b19f9f228f94db066e3a3958eae062b2cd354ba0e0b5f622`）、`evals/experiments/call-by-need/bench-inputs-0141.py` の 4 セル（`v2-closed-operator`・`v2-closed-root`・`v2-closed-state`・`v2-call-miss-state`）を足したもの。入力は before の `idealis-core` で作り、before と after の木に同じ file を置いた。
- 48 関数: 元の 14 関数、既存の v2 の 13 セルの 1 worker と 8 worker（26 関数）、足した 4 セルの 1 worker と 8 worker（8 関数）。
- host: Apple M5 Pro。load は 1 分平均で 2.5〜3.7（`load.txt`）。
- `ratios.tsv`: セルごと・run ごとの before の中央値（2 つの before の run）、after の中央値（2 つの after の run）、after / before。単位は ms。`manifest.json` は kernel-1 のもの（3 回とも同じ binary と入力）。

## 結果

| 分類 | after / before の範囲（3 回） | 予算 | 結果 |
| --- | --- | --- | --- |
| 元の 14 関数 | 0.918〜1.122 | 3 回のうち 2 回で 1.10 以下 | 満たす（1.10 を超えたのは `values/intern-new-functions` の kernel-1 の 1.122 だけで、ほかの 2 回は 0.992 と 1.014） |
| 既存の v2 の 26 関数（`v2-hit` を除く） | 0.938〜1.094 | 同上 | 満たす（最大は `v2-let-miss/8` の 1.094・1.019・1.050） |
| `v2-closed-state`（対象外の定義） | 0.994〜1.049 | 同上 | 満たす。候補 5（定義の ID で引く表）に切り替える条件に当たらない |
| `v2-call-miss-state` | 0.945〜1.001 | 同上 | 満たす |
| `v2-closed-operator` | 0.264〜0.299 | 後退しないこと | 満たす（約 3.4〜3.8 倍速い） |
| `v2-closed-root` | 0.194〜0.217 | 同上 | 満たす（約 4.6〜5.2 倍速い） |

- `v2-hit` は 0.136〜0.288 だった。このセルの invariant `L10(1) = 1` は状態を読まないので、名前付きの invariant の定義が閉じた定義になり、2 状態目からはその根の呼び出しが hit になる。引数の記録の hit を測るセルではなくなった。
- `v2-call-miss` は 0.954〜1.029 で、plan の予測（大きく速くなる）は外れた。`Body` は名前付きの invariant の本体（引数も capture もない frame）から呼ばれるので、基準でも #156 の記録が効いていた。
