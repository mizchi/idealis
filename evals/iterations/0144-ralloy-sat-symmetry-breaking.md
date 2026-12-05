# 0144: SATに、入れ替えられるatomの対称性を断つ制約を入れる

[plan](../plans/0144-ralloy-sat-symmetry-breaking.md)のとおり、SATの宣言の制約にlex-leaderの対称性を断つ制約を入れて測った。判定は`hold`で、変更は外した。

## 変更（外した）

`sat::Translator::declarations`に、最上位sigのatomの隣り合う組ごとの制約を足した。変数（sigの所属、各状態のfieldのtuple）を一つの決まった順に並べ、入れ替えた後の並び以下であることを求める。比較は20個の位置で打ち切った。

## 正しさ

- Red: 「8羽の鳩を7つの巣に単射で入れるcheckを、SATが2,000,000 work以内に`NoCounterexample`と決める」。基準の実装は、この予算で`unknown`だった。
- Green: 変更を入れると54,087 workで決まり、テストが通った。`cargo test`（oracleの再生、upstreamの再生を含む）・clippy（`-D warnings`）も通った。upstreamの再生では、予算内に決まるモデルが3つ増えた（`book/appendixE/p303-hotel`、`examples/algorithms/dijkstra`、`examples/systems/lists`）。一致は36から39になり、Alloyと食い違うモデルは0のままだった。
- 人工故障: 2件とも検出した。どちらも、`sat::tests::sat_agrees_with_the_enumerator_on_the_corpus`と時相のoracleの再生で失敗した。
  - 別の最上位sigのatomどうしを入れ替える組を足す。
  - 整数のatomを1つのブロックとして入れ替える。

## 速度

baselineは18124075e、candidateはこの変更を入れた木で、どちらもbenchのbinaryを凍結した（sha256は各runの`manifest.json`）。

- 1組目（[0144-ralloy-comparison](../runs/0144-ralloy-comparison/result.json)）は`void`だった。4本目のrun（baseline-confirmation）で、1分の負荷平均の最大が8.19になり、上限8を超えた。
- 2組目（[0144-ralloy-r2-comparison](../runs/0144-ralloy-r2-comparison/result.json)）は、測定中の負荷の最大が2.88・2.59・2.24・1.87で、上限に当たらなかった。判定はこの組で行った。

| ケース             |     baseline |     candidate |       開発組 |       確認組 |
| ------------------ | -----------: | ------------: | -----------: | -----------: |
| `core-set-algebra` |     325.6 µs |      544.3 µs |        1.672 |        1.664 |
| `core-dense-graph` |     102.2 µs |      133.9 µs |        1.310 |        1.290 |
| ほかの11ケース     | 6.0〜97.0 µs | 6.0〜100.0 µs | 0.986〜1.031 | 0.983〜1.046 |

2ケースが両組で1.1を超えたので`hold`。1組目でも、この2ケースは同じ向きに悪化していた（`core-dense-graph`は1.335と1.379）。どちらも0143以降にSATへ回るケースで、問題が小さい。制約を作る費用が、解く費用の減り分を上回ったと読める。atomの組ごとに全relationのtupleを走査し、1つの位置ごとに数個のゲートを足している。

## 次

- 制約を作る費用を下げる。atomを含むtupleだけを引ける索引を使い、全tupleの走査をやめる。
- 小さな問題には制約を入れない。たとえば、SATを制約なしで小さな予算で解き、終わらなければ制約を入れて解き直す。
- どちらも新しい計画として、閾値を先に固定して測る。upstreamの`unknown`だった7モデルでの効果（probeで、例えばp303-hotelの#0が61,910,456から1,339,172 work）は、そのとき決定的なworkで確かめ直す。
