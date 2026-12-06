# 0146: law の例の評価の費用を、モデル検査と分けて測り直す

[計画](../plans/0146-law-example-cost.md)。基準は `feat/spec-law` の 665729ec3（計画の commit。実装は 5f2172982 と同じ）。計測のコード（`cost.py` とランナーの `--timing`）は commit 前の作業ツリーで実行し、結果と同じ commit に入れた。

## 計測のコード

- [`cost.py`](../experiments/law-examples/cost.py): 例の塊を除いた spec（B）と元の spec（C）を作り、凍結した `idealis-check` で `law-check` を B→C→C→B の順に実行する。1分の負荷平均を2秒ごとに記録する。
- ランナーの `--timing [--scale N]`: spec とモデルを読み込んだ後、law ごとに `evaluate_law_examples` だけを、warmup 100回の後に 1,000回実行して中央値を取る。

## 計画からの変更

すべて計測の前に決めた。

1. 除いた版（B）と同じく、元の版（C）も一時ディレクトリへ複製した。spec の `import` は spec からの相対パスなので、どちらにも同じディレクトリの `.ideal` を複製した。置き場所の違いで差が出ないようにするため。
2. 本計測の前に、動作確認として次を1回ずつ実行した。図書館の B と C の `law-check`（B の law は `uncalibrated` で例0件、C は `matched` で例5件・4件）と、`--timing --scale 1` の1回。この値は判定に使っていない。
3. probe の複製は、microblog だけでなく7件すべての law に掛けた。表には7件とも載せる。
4. 負荷の記録は CLI の組だけを対象にした。プロセス内の時間は、CLI の組の後に負荷を記録せずに測った。
5. 変異の分析の結果ファイルの `plan` は、ランナーとケースを変えていないので `"0145"` のまま。

## 費用

[計測値](../runs/0146-law-example-cost/cost.json) · [負荷](../runs/0146-law-example-cost/load.json)

除いた例の塊は、図書館が9件、microblog が27件。すべての run は終了コード0で、全体の判定は `matched` だった。B の law はすべて例0件で `uncalibrated`、C の law はすべて `matched`。

### CLI の差

| 組  | 負荷の最大 | 判定に使う | 図書館 d | microblog d | microblog の B の揺れ |    `d_total` |
| --- | ---------: | ---------- | -------: | ----------: | --------------------: | -----------: |
| 1   |      25.57 | いいえ     |   0.0 ms |     27.8 ms |              148.4 ms |      27.8 ms |
| 2   |      11.35 | いいえ     |   0.1 ms |     12.3 ms |              114.7 ms |      12.3 ms |
| 3   |       6.36 | はい       |  −0.1 ms |    −47.9 ms |              100.9 ms | **−48.0 ms** |

計測を始めた時点の負荷は 12.61 で、1組目と2組目は打ち切りに当たった。判定には3組目を使う。

`d_total` は −48.0 ms で、閾値 50 ms 以下を満たす。ただし、microblog の B の2 run の揺れ（100.9 ms）は閾値より大きく、差は負になった。この方法では、例の評価の費用を 100 ms より細かくは分けられない。閾値は計画どおりに当てはめ、読み替えていない。費用の実際の大きさは、次のプロセス内の時間で読む。

### プロセス内の時間

| law                               |  例 | 中央値（µs） |
| --------------------------------- | --: | -----------: |
| LIBRARY-LOAN-IS-RECORDED          |   5 |          6.8 |
| LIBRARY-RETURN-KEEPS-RECORD       |   4 |          7.3 |
| MICROBLOG-ACK-AFTER-WRITE         |   6 |         26.3 |
| MICROBLOG-ACK-MATCHES-DELIVERY    |   6 |         42.8 |
| MICROBLOG-REPLAY-KEEPS-ROWS       |   6 |         41.5 |
| MICROBLOG-READ-RESPECTS-FOLLOW    |   4 |         26.4 |
| MICROBLOG-INDEXED-POSTS-COMMITTED |   5 |         20.5 |
| 計                                |  36 |    **171.6** |

7件の合計は 0.17 ms で、閾値 10 ms 以下を満たす。microblog の claim のモデル検査（`law-check` 1回あたり約 1.2 秒）の、およそ 7,000 分の 1 にあたる。

### probe（採否に使わない）

| 複製 | 例の合計 | 合計の中央値 | 1倍との比 |
| ---: | -------: | -----------: | --------: |
|    1 |       36 |      0.17 ms |       1.0 |
|   10 |      360 |      1.66 ms |       9.7 |
|  100 |    3,600 |     16.62 ms |      96.8 |

例の数にほぼ比例した。law あたり数百件の例を書いても、モデル検査と比べれば小さい。

## 変異の分析の取り直し

[結果](../runs/0146-law-example-cost/mutants.json)。式を強めた後の木で、0145 と同じランナーとケースを使った。再実行の出力は保存した結果とバイト単位で一致した。

- 対照: 7件すべてで、元の式で例が `matched`。期待を入れ替えると全例が一致しない。scope 外の原子は `invalid`。
- 外した例（`excludedExamples`）は7件とも空。0145 で外した「stale initial request completes the in-flight retry」は、強めた式で `matched` になった。
- 同値の変異も、同値の判定ができなかった変異も 0件。

| law                               | 変異 |   A |   B | 追加 | 0145（変異 / A / B / 追加） |
| --------------------------------- | ---: | --: | --: | ---: | --------------------------- |
| LIBRARY-LOAN-IS-RECORDED          |    3 |   2 |   3 |    1 | 3 / 2 / 3 / 1               |
| LIBRARY-RETURN-KEEPS-RECORD       |    4 |   1 |   4 |    3 | 4 / 1 / 4 / 3               |
| MICROBLOG-ACK-AFTER-WRITE         |   13 |   6 |  13 |    7 | 13 / 6 / 13 / 7             |
| MICROBLOG-ACK-MATCHES-DELIVERY    |    9 |   6 |   9 |    3 | 5 / 3 / 5 / 2               |
| MICROBLOG-REPLAY-KEEPS-ROWS       |   12 |   5 |  11 |    6 | 12 / 5 / 11 / 6             |
| MICROBLOG-READ-RESPECTS-FOLLOW    |    3 |   1 |   2 |    1 | 3 / 1 / 2 / 1               |
| MICROBLOG-INDEXED-POSTS-COMMITTED |    3 |   2 |   3 |    1 | 3 / 2 / 3 / 1               |
| 計                                |   47 |  23 |  45 |   22 | 43 / 20 / 41 / 21           |

| 演算子            | 変異 |   A |   B | 追加 |
| ----------------- | ---: | --: | --: | ---: |
| `true`            |    7 |   0 |   7 |    7 |
| `before-after`    |    2 |   0 |   2 |    2 |
| `rel-swap`        |   19 |   8 |  18 |   10 |
| `in-eq`           |    9 |   5 |   8 |    3 |
| `negate`          |    9 |   9 |   9 |    0 |
| `drop-antecedent` |    1 |   1 |   1 |    0 |

- 変わったのは `AckMatchesDelivery` だけ。式に `and` で照合を足したので、変異が 5件から 9件に増えた。
- B でも検出できない変異は、0145 と同じ2件（`ReplayKeepsRows` の `applied` を `timeline_appliedOnInitial` に替えたもの、`ReadRespectsFollow` の `in` を `=` にしたもの）。
- A だけが検出し、例では検出できない変異は4件（`AckAfterWrite` の `rel-swap` 3件、`AckMatchesDelivery` の `in-eq` 1件）。例は期待判定を置き換えず、補う。

## 判定

`adopt`。

- 費用: プロセス内の時間 0.17 ms（閾値 10 ms）と `d_total` −48.0 ms（閾値 50 ms）で、どちらも満たした。CLI の差は揺れより小さく、この方法では細かく分けられないことを上に記録した。
- 変異の分析: 対照はすべて期待どおりで、追加の検出は7件すべての law にあった（条件は3件以上）。
- 人工的な式の変異の検出は、実際の仕様の誤りの発見に数えない。実際の仕様で見つかったのは、0145 の例が示した `AckMatchesDelivery` の文と式の範囲の違い1件で、式を強めた（[0145の計測後の決定](0145-law-examples.md#計測後の決定)）。例の書き手と式の書き手は同じ系統のモデルで、人の書き手との比較はしていない。

### 採用として行ったこと

- `idealis-spec` と `idealis-check` の `SUPPORT.md` で、「採用判断前」を「0146 で採用」にした。`idealis-syntax` と `idealis-semantics` の項目には、もともと「採用判断前」の注記がなかった。
- `docs/specification.md` に「規則の範囲を例で確かめる」を足した。中の例は、microblog の spec の law をその例に置き換えた版で `matched` になることを確かめた。
- 調査の文献を [`docs/law-research.md`](../../docs/law-research.md) に移した。メタデータを確認できていない書誌はその旨を書いた。
- `uncalibrated` は警告のまま、`--require-calibration` も任意のまま。

## 記録後の訂正

- [計測値](../runs/0146-law-example-cost/cost.json)の各 run の `start` は、名前に反して、20回の実行が終わった後に読んだ最後の負荷の記録の時刻で、run の開始時刻ではない。microblog の run では開始より約 25 秒後になる。`load.json` と時刻で突き合わせるときは、この分ずれる。判定に使った値（中央値、`d_total`、負荷の最大）はこの欄を使っていないので、判定は変わらない。run は書き換えない。
- `cost.py` は、実行の直前と直後の時刻を `start` と `end` に記録するように直した。出力先が既にあれば止まり、run を上書きしない。ランナーの `--out` も既存のファイルを上書きしない。どちらも 0146 の計測の後の変更で、上の結果には関係しない。
- PR のレビューで、例の評価器の2件（entity の atom と enum の値の表示名が同じ場合、遷移が設定の関係を `after(...)` で読む場合）と、derived limits の2件（時相の claim の fairness と checker）を直した。直した後もランナーの出力は [変異の結果](../runs/0146-law-example-cost/mutants.json) とバイト単位で一致した。

## 次の仮説

- CLI の差でしか測れない場面（大きな例の集合など）では、揺れが 100 ms 程度あるので、プロセス内の時間を主な指標にする。
- `uncalibrated` を既定でエラーにするかは別に判断する。
- `witness`（非空虚性）、law 単位の `reviewed` と `stale`、`owns` と gap 分析は、計画の範囲外のまま。
