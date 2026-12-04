# 0143: 総当たりとSATのportfolioを、負荷を測りながら測り直す

[plan](../plans/0143-ralloy-portfolio-load-watch.md)のとおり、[0088](0088-ralloy-portfolio.md)のportfolioを今の`search::analyze`に入れ直し、測定中の負荷を記録して測り直した。判定は`adopt`。同じ枝で`open`と`expect`も足した（計測ループの外）。

## 変更

- `search::analyze`: SATで扱えるbody（`sat::supported_for`）は、総当たりをwork予算`min(5000, 全体)`で解き、予算切れなら残りの予算でSATで解く。`work`と`candidates`は両方の合計。時相のbodyはSATだけ、SATで扱えないbodyは総当たりだけ。24 bitの境界は外した。
- `evals/experiments/ralloy-oracle/bench.ts`: 測定の間、1分の負荷平均を2秒ごとに`load.json`へ記録する。`pair.ts`: plan 0143の閾値1.1と、負荷の上限8（超えた組は`void`）。

## 正しさ

- Red: 0088の単体テストを今のAPIへ移し、「総当たりだけでは100万workを超えるcheckが10万work未満で決まる」を足した。基準の実装でこの表明が失敗した。
- Green: 2件が通る。人工故障3件（SATへ全体の予算を渡す、予算切れでも切り替えない、総当たりに全体の予算を渡す）をどれもテストが検出した。
- `cargo test`（oracleの再生を含む）・`cargo fmt --check`・clippy（`-D warnings`）・`just check`・`just wasm-test`・`just support-check`・`just alloy-test`が通った。

## 速度

[0143-ralloy-comparison](../runs/0143-ralloy-comparison/result.json)。baselineはb35dff3e4、candidateはこの枝の木で、どちらもbenchのbinaryを凍結した（sha256は各runの`manifest.json`）。1分の負荷平均は2.3以下になるのを待って始め、4 runの測定中の最大は4.23・3.03・2.18・2.32で、上限8に当たらなかった。最初の組で判定した。

| ケース             |     baseline |    candidate |       開発組 |       確認組 |
| ------------------ | -----------: | -----------: | -----------: | -----------: |
| `core-set-algebra` |     46.37 ms |     0.327 ms |        0.007 |        0.007 |
| `core-dense-graph` |     381.2 µs |     103.1 µs |        0.270 |        0.259 |
| ほかの11ケース     | 5.8〜96.7 µs | 6.1〜99.4 µs | 0.974〜1.055 | 0.943〜1.009 |

13ケースすべてで両組1.1以下、`adopt`。0088aで向きが逆に振れたケース（`core-preds`・`core-quantifiers`・`core-dag-closure`）は、今回は0.95〜1.03に収まった。0088aの不安定さは負荷によるものだったと読めるが、負荷の高い条件で再現は試していない。

## 残り

- `core`以外のgroupの時間は測っていない（oracleの再生は通る）。
- 5000 workは0088の根拠のままで、調整していない。
