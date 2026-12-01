# 0139-kernel

[plan 0139](../../plans/0139-mimalloc-allocator.md) の Criterion。手順は plan 0121・0137 と同じ（20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before、`oracle-tuning/kernel.js`）。3 回（kernel-1〜3）。

- この変更は `crates/rtlc` を変えない（`git diff origin/main -- crates/rtlc` が空）。rtlc の bench の binary は `idealis-core` の binary ではなく、allocator は system のまま。そのため before と after は同じ binary（sha256 `70deb0ef7658e3d84944e525589e49aa82eabe222be7a39078d385903902431a`、bench の source の sha256 は `fd397e425869deed5be9192e5f0fd9457299e6a6f2c8d4881c70dc2f352d74c3`）で、この測定は A/A の対照。allocator の効果は 0139-time・0139-neutral の `idealis-core` の binary が担う。
- 入力は `crates/rtlc/src/bench-fixtures.json` の 14 関数。host の load は 1 分平均で 6〜10。
- `ratios.tsv`: セルごと・run ごとの before の中央値、after の中央値、after / before。単位は ms。

## 結果

14 関数 × 3 回の after / before は 0.768〜1.124。3 回のうち 2 回で 10% を超えるセルはない。1.10 を超えたのは `values/intern-new-functions` の kernel-1（1.124）だけで、ほかの 2 回は 1.012 と 0.992。A/A で 0.768 まで動いたセルは `search/parallel-channels/8` の kernel-3 で、揺れの幅を示す。
