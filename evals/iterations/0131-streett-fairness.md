# 0131 強公平性を SCC 上で判定する

性質の否定から積グラフを作り、強公平性を含む対応形の連言を SCC 上で判定した。強公平性を `<>[]Q \/ []<>P` としたとき、SCC に P を満たす辺が無ければ、Q を満たさない辺を除いて SCC を作り直す。反例のループは残った辺で閉じ、tableau の受理条件と公平性に必要な witness をすべて通る。TLC 1.7.4 の論理式への展開と、SCC の辺制限・反例の構成をソースで確認した。 [計画](../plans/0131-streett-fairness.md) [issue #145](https://github.com/mizchi/idealis/issues/145) [TLC の公平性の展開](https://github.com/tlaplus/tlaplus/blob/v1.7.4/tlatools/org.lamport.tlatools/src/tlc2/tool/liveness/Liveness.java#L271-L288) [TLC の SCC 検査](https://github.com/tlaplus/tlaplus/blob/v1.7.4/tlatools/org.lamport.tlatools/src/tlc2/tool/liveness/LiveWorker.java#L366-L394)

公平性のラベルは既存の atom キャッシュを使い、元のグラフの辺ごとに1回だけ計算する。受理条件に使えるのは最大63 bitで、WFなどの反復条件は1 bit、強公平性の組は2 bitを使う。分類外の式、ラベルの上限・確保失敗では従来の tableau を使う。性質が辺を除く前に公平性を評価し、定数ガードで受理条件から外れた腕の評価エラーも確認する。評価順の違いでエラーが出た場合は従来の tableau で判定し直す。予算切れはそのまま返し、やり直しに費やした work も同じ予算から使う。

## 検査と照合

- 4カウンタ・4 SF、積ノード上限1,024では、基準版 `e0b4fd93b` が両 IR で `bounded/temporal`、候補版が `complete`（256状態、1,025生成）。積ノード上限1と低い work 上限の対照は、それぞれ `bounded/temporal` と `bounded/work` を返した。
- `Guarded` の反例は、初期値、Next または stuttering の各辺、ループを閉じる辺、性質の否定、WF・SF を別のロジックで再生した。SCC の切り直しが2回必要な設定、分類外の選言と量化条件、初手で性質が成立する場合や定数ガードの内側の評価エラーも検査した。
- issue の生成器で seed 145301、40モデルを生成した。成立13・違反27の計40件を各 IR で検査し、基準版・候補版・TLC 1.7.4 で判定、状態数、生成数が一致した。 [生成器](https://github.com/mizchi/idealis/issues/145) [照合スクリプト](../experiments/streett-fairness/differential.py)

## 性能

Apple M5（10コア、32 GiB）、macOS 26.6.2 arm64。release の JSONL 実行ファイルを同じコンパイル済み IR で起動した。時間は起動・検査・応答を含む。hyperfine 2.0.0 で1回のウォームアップ後に各5回。6カウンタは全構成で4,096状態・24,577生成。

|  SF | IR  | 経過時間（ms、平均 ± 標準偏差） | ピーク RSS（MiB、平均） |                    work |
| --: | --- | ------------------------------: | ----------------------: | ----------------------: |
|   0 | v1  |       106.7 ± 13.7 → 89.8 ± 3.3 |             18.3 → 18.6 |   1,900,832 → 1,900,832 |
|   0 | v2  |      102.8 ± 3.5 → 114.3 ± 10.7 |             19.0 → 19.0 |   2,441,504 → 2,441,504 |
|   3 | v1  |      895.7 ± 237.4 → 80.9 ± 6.8 |            107.8 → 14.0 |  13,599,801 → 1,519,683 |
|   3 | v2  |     820.8 ± 276.4 → 109.5 ± 9.0 |            108.0 → 14.0 |  14,140,473 → 2,060,355 |
|   6 | v1  |    5,223.0 ± 325.2 → 61.0 ± 1.5 |            797.3 → 14.0 | 112,008,824 → 1,605,705 |
|   6 | v2  |    4,761.6 ± 290.1 → 77.1 ± 4.5 |            797.3 → 14.1 | 112,549,496 → 2,146,377 |

最初の計測は検証スイートと時間が重なった。0 SF はスイート終了後にウォームアップ2回、各10回で再計測した。v1 は64.1 ± 2.2 msから67.1 ± 2.8 ms（+4.7%）、v2 は83.4 ± 2.9 msから82.1 ± 3.2 ms（−1.5%）だった。両 IR とも work は一致した。

[比較スクリプト](../experiments/streett-fairness/compare.sh)は固定入力を基準・候補の両版でコンパイルし、IR の一致、TLC と両 IR の判定・状態数・生成数を確認する。8カウンタでは65,536状態・524,289生成だった。積ノード上限500,000で、4 SF と8 SF は基準版が両 IR で `bounded/temporal`、候補版と TLC が `complete` だった。0 SF は両版で判定にも work にも差がなかった。

## リポジトリの検証

`just check`、`just wasm-test`、`just safety-test`（2,097件）、`just safety-tlc`（32件）、rtlc の fmt・Clippy・全ターゲットテスト（448件）、`just support-check` を実行した。保存済み10モデルを `just safety-eval` と `just safety-replay` で確認した。既存の `just evaluate`・`just replay-evaluation`・mixed-depth の評価ループと再生も実行した。
