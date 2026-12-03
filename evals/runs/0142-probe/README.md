# 0142-probe

最初の版（早期判定を `total`・`comparable` の先頭に置いた版）の probe。load が 4〜23 の中で測った。直した版の測り直しは [0142-probe-final](../0142-probe-final/README.md) にあり、効果はほぼ消えた。

[plan 0142](../../plans/0142-compare-identity.md) の probe。採否の証拠にしない。正式な測定は、plan の「時間と TLC との一致」の手順で、新しい run の ID で取り直す。

- before は基準 50c703bae の木、after は基準に早期判定の 2 か所だけを足した木（最初の版の実装の木 efb6061db とは、テスト用の計数器だけが違う。計数器は通常の build で何もしない関数に置き換わる）。どちらも release の `rtla-compiler` の example（TLA+ のソースと設定を IR v2 にコンパイルし、状態数の上限つきで `check` する。この repository に commit しない一時の driver）を、それぞれの木で build して流した。1 worker、`/usr/bin/time -p` の user CPU。
- 入力ごとに before / after の順を回ごとに入れ替え、3 回流した（`result.tsv`）。status・states・generated・work は、入力ごと・回ごとに両側で同じだった（`counts_equal`）。
- host: Apple M5 Pro。load は 1 分平均で 4〜23（別の作業が走っていた）。1 回目は load が高く、絶対値は目安で、比の桁を見る。

| 入力 | 状態 | before の中央値（秒） | after の中央値（秒） | after / before |
| --- | ---: | ---: | ---: | ---: |
| `seq_sets`（#165 の再現、complete） | 10,201 | 3.99 | 3.83 | 0.96 |
| モデル A（状態数の上限 30,000 で打ち切り） | 30,000 | 84.95 | 76.55 | 0.90 |
| モデル B | 上限 | 29.63 | 30.12 | 1.017 |
| モデル C | 上限 | 4.14 | 4.15 | 1.002 |
| モデル D | 上限 | 22.47 | 21.56 | 0.96 |
| モデル E | 上限 | 7.14 | 7.11 | 0.996 |
| モデル F | 上限 | 13.63 | 13.11 | 0.962 |

モデル A〜F は、手元の project が Quint から生成した 6 つのモデルで、入力を公開できない。`result.tsv` には、上の比を再計算できる user CPU と status と、状態・生成・work が両側で同じかどうか（`counts_equal`）だけを置き、モデルごとの状態数・生成数・work は置かない。モデル B の 1.017 は、after の 3 回（29.46、30.12、32.33 秒）が before の 3 回（29.63、28.51、29.80 秒）よりばらついた結果で、中央値の差は揺れの範囲にある。
