# 0143: 総当たりとSATのportfolioを、負荷を測りながら測り直す

[0088](0088-ralloy-portfolio.md)のportfolioは正しさの検査をすべて通ったが、測定が関係のないプロセスの負荷（負荷平均8〜22）の中で行われ、`hold`でrevertした（[0088の記録](../iterations/0088-ralloy-portfolio.md)）。記録の「次」は、測定中の負荷も記録し、静かな条件で測り直すことだった。この計画はそれを行う。基準はb35dff3e4（`feat/ralloy-outline`、outlineとlintの後）。

同じ枝で、`open`（hostが渡すmoduleと組み込みの`util/boolean`）と`expect`も足す。どちらも構文解析とlintの変更で、benchの計測ループ（`Model::analyze`）の外にある。測定の比較はportfolioの有無だけを見るものではなく、この枝のcandidate全体とb35dff3e4の比較になる。

## 観測（probe。採否の証拠にしない）

`examples`の一時的なdriver（commitしない）で、`core`の各commandを総当たりだけ・SATだけで5回ずつ解いた平均。

- `set-algebra`の3つのcheck（幅18、反例なし）は、総当たりで10.9〜21.2 ms（67,741候補、104万〜172万work）、SATで27〜99 µs。今の24 bitの境界では総当たりに回る。Criterionの基準で`core-set-algebra`は47.0 msで、ほかの13ケース（6〜97 µs）より3桁大きい。
- `dense-graph`の幅16のcommandは、総当たりが速いもの（`#1`で9 µs対906 µs）とSATが速いもの（`#2`で1.0 ms対106 µs）が混在する。0087の結論（幅では決められない）と同じ。
- `core`で総当たりが5000 workを超えるのは、`set-algebra`の3つと`dense-graph #2`（63,533 work）だけ。ほかは5000 work以内に終わるので、portfolioでも答え・work・時間は変わらないはず。

## 変更

0088と同じ。`search::analyze`で、SATで扱えるbody（`sat::supported_for`）のcommandは、まず総当たりをwork予算`min(5000, 全体)`で解く。終われば、その答えを返す。予算切れなら、残りの予算でSATで解き、`work`と`candidates`は両方の合計にする。時相のbodyは今までどおりSATだけ、SATで扱えないbodyは総当たりだけ。24 bitの境界は使わない。5000 workの根拠は0088のまま変えない。

## 正しさ（結果を見る前に固定）

- 0088の単体テスト2件（全体の予算を超えない、予算が5000以下なら総当たりだけで`unknown`のまま返す）をRedからGreenにする。
- `cargo test`（oracleの再生を含む）・clippy・`just check`・`just wasm-test`・`just support-check`が通る。
- 人工故障: SATへ全体の予算を渡す、予算切れでもSATへ切り替えない、の2件をテストが検出する。

## 速度（結果を見る前に固定）

- 手順は0088と同じ（`evals/experiments/ralloy-oracle/bench.ts`と`pair.ts`、20 samples、warmup 1秒、measurement 2秒、baseline→candidate→candidate→baselineの順）。baselineはb35dff3e4の木で、candidateはこの枝の木で、それぞれbenchのbinaryをbuildして凍結する。
- 閾値は`core`の全ケースで、開発組と確認組の比がどちらも1.1以下。
- **負荷の記録（0088aの穴）**: `bench.ts`は、測定の間、1分の負荷平均を2秒ごとに記録し、`manifest.json`と別に`load.json`へ保存する。
- **負荷の打ち切り**: 4 runのどれかで、記録した1分の負荷平均の最大が8を超えたら、その組（4 run）は判定に使わず記録だけに残す。測り直しは2組まで。判定は、打ち切りに当たらなかった最初の組で行う。この規則は測定の前に決め、比を見てから変えない。
- 閾値を超えたケースがあれば`hold`として記録し、portfolioを外す（`open`と`expect`は速度の判定の対象ではないので残す）。
