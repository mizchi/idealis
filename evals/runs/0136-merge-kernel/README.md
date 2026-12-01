# 0136-merge-kernel

main を取り込んだ後の Criterion（plan 0121 と同じ手順、before / after / after / before、20 samples）。before は取り込んだ main（1adea0b12）、after は取り込んだ後の branch。bench の source と入力（sha256 `d109076fcc3d75d3b19f9f228f94db066e3a3958eae062b2cd354ba0e0b5f622`）は同じ。1 回だけ流した。`ratios.txt` が before・after（ms）と比。

- `v2-let-miss` 1.188（1 worker）・1.181（8 worker）: 予算 1.2167 以内。
- `v2-let-rekey` 0.968・0.973、`v2-let-forward` 1.081・1.071、`v2-let-chain` 約 0.003。
- 既存のセルの最大は `v2-call-rekey` 1.066、そのほか 0.98〜1.04。10% の規則を満たす。
- 確保のテスト（`let_value_allocations.rs`）は `just rtlc-test` の中で通った。
