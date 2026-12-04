# 0142-kernel

[plan 0142](../../plans/0142-compare-identity.md) の Criterion。

## 条件

- 手順は plan 0138 と同じ。20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before（`oracle-tuning/kernel.ts`）。`temporary-allocations/kernel-0137.sh` で 3 回（kernel-1〜3）流した。bench の binary は `temporary-allocations/freeze-0137.sh` で凍結した。入力は `crates/rtlc/src/bench-fixtures.json`（sha256 `a9df6debe79bf441a8ff51b48f352077d3d6804d12e58afc962cb34365569f25`）の 14 関数。bench の source（`crates/rtlc/src/benchmarks.rs`）の sha256 は全部の binary で `fd397e425869deed5be9192e5f0fd9457299e6a6f2c8d4881c70dc2f352d74c3`。
- before は基準 50c703bae の source を、after と同じ作業ディレクトリ（この PR の木）で build した binary（sha256 `72434a9d5330b8f7134c456cce0353f030cec9ca692d074e458b235cac78ab12`）。計数器の module を持たない lib.rs と safety_values.rs に戻して build した。
- host: Apple M5 Pro。load は 1 分平均で 2〜4.5（別の作業が走っていた）。
- `ratios.tsv` ほか: セルごと・run ごとの before の中央値（2 つの before の run）、after の中央値（2 つの after の run）、after / before。単位は ms。`manifest.json` は `ratios.tsv` の kernel-1 のもの。

## 結果（実装の木）

`ratios.tsv`: after は最後の commit の木（`#[cfg(all(test, debug_assertions))]` の計数器を持つ。bench の profile は debug assertions を持たないので、bench の binary に計数器はない。sha256 `e277e0d5b83917424651d850aae2bcb22adaafd595f2b4feb04d63dd86ef3b70`）。14 関数の after / before は 0.924〜1.051。3 回のうち 2 回で 10% を超えるセルはない。最大は `search/function-cube/8` の 1.051、`values/intern-*` の 2 セルは 0.924〜1.000。

## 途中の変種と対照

最初の版は、`values/intern-*` の 2 セルが 3 回とも 1.14 を超えた。10% の規則（plan）に従って原因を調べ、場所ごとに外して測った。各行は同じ条件の別の after の binary で、before は上と同じ。列は 3 回の after / before の範囲。

| ファイル | after | `values/intern-existing-functions` | `values/intern-new-functions` | 残りの 12 セル |
| --- | --- | --- | --- | --- |
| `layout-control.tsv` | 基準の source を別の作業ディレクトリで build（sha256 `31743e62da537dffe1da6ebbdc8defe4f1b00c6d782e6f084ad4b1d8e8144238`）。同じ source の対照 | 0.984〜1.033 | 1.001〜1.023 | 0.953〜1.038 |
| `first-version.tsv` | 最初の版。早期判定を `total`・`comparable` の先頭に置き、計数器が bench で動く（sha256 `29e4b4f04c5fd8d0a1b4effaff04b8638b866ed9751a1754d5203918bfcf2cfb`） | 1.137〜1.165 | 1.144〜1.186 | 0.979〜1.053 |
| `counter-only.tsv` | 早期判定なし、計数器だけ（sha256 `476318773c26734063234a871ae9fac728ae08c4730bbfcbbd81748b8fdf72bc`） | 1.055〜1.125 | 1.068〜1.114 | 0.957〜1.060 |
| `first-version-no-counter.tsv` | 最初の版から計数器の呼び出しだけを外した binary（sha256 `86c000e4c617ba56a77260217ab1942654cf78f31516cdfae68543f34b83badc`） | 1.046〜1.059 | 1.046〜1.066 | 0.953〜1.065 |
| `scalar-path.tsv` | 早期判定を `total` の参照の腕と `comparable` のスカラの経路の後ろへ移した版。計数器が bench で動く（sha256 `9f66e009121fe8d7e94cbd5719a4d7f85615c5450107e5eae03d6c74ddc778f8`） | 1.089〜1.121 | 1.090〜1.110 | 0.967〜1.027 |
| `scalar-path-no-counter.tsv` | 上の版から計数器の呼び出しだけを外した binary（sha256 `87995a51058e41b79c9a6441d88dfa99055743e83b7a5ccd23290c6b37f48a8d`） | 0.947〜1.000 | 0.967〜1.001 | 0.956〜1.053 |

## 原因

- 同じ source を 2 つの作業ディレクトリで build した対照（`layout-control.tsv`）は 1.0 付近で、ディレクトリや build の揺れは原因ではない。
- cargo は bench の target を `cfg(test)` で build する（`benchmarks.rs` は `lib.rs` を `include!` し、テストの module も含む）。そのため、テスト用の計数器が bench の binary でも動き、`total` と `comparable` の呼び出しごとに thread-local の加算が入る。早期判定のない `counter-only.tsv` がすでに 1.06〜1.13 で、`values/intern-*` は整数の key を `total` と `comparable` で整列・検査するので、呼び出し 1 回あたりの加算がそのまま見える。計数器は release の library には入らない（`cfg(test)`）ので、この遅さは製品の binary のものではない。
- 計数器を外した最初の版は 1.05 前後で、早期判定を `total` の先頭に置くと、整数どうしの比較にも 1 回の比較が増えていた。早期判定を参照の腕へ移した版は、計数器を外すと 1.0 前後になる。
- 変更: (1) 早期判定を `total` の `Ref` どうしの腕と `comparable` のスカラの経路の後ろへ移した。(2) 計数器とそのテストを `all(test, debug_assertions)` にして、bench の binary から外した。テストは既定の debug で動く。表の最後の版（`ratios.tsv`）が上の結果。
