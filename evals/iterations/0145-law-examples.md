# 0145: 仕様に `law` を置き、自然文と式の対応を例で検査する

[計画](../plans/0145-law-examples.md)。基準は main の 0c13ae1ec から切った `feat/spec-law`。実装は 9ea868440、例とランナーは 48dbdfdb4、計測はその木で行った。

## 変更

- `specification` に `law` を足した。rule に authority・assumes・limits と、claim が拒否（`rejects`）・受理（`admits`）すべき状態（`state`）や遷移（`step`）の例を持たせる。仕様 JSON では rule の `law` に入るので、既存のリンク検査・traceability・import は law を rule として扱う。
- 例はモデルの遷移を通さず、claim の性質の式だけで評価する（`idealis_semantics::reference::evaluate_example`）。式が読む関係の欠落、型・scope・多重度の違反、遷移の操作と引数の不一致は `invalid`。読む関係を例が与えていない他の性質は判定しない。
- 他の性質だけが拒否する `rejects` は `wrong-law`。拒否する例のない law は `uncalibrated` で、`--require-calibration` のときだけ未確定にする。
- `idealis-check law-check` と `spec-check` は、例の判定と、claim を検査した条件（checker・scope・fairness・判定）を law の limits と並べて返す。
- `worker-microblog` の claim を持つ rule 5件を law にした。authority と limits は README の「ACK の呼び出し」「検査する範囲」から取った。

## 計画からの変更

結果を見る前に変えたもの:

1. authority・assumes・limits は、計画の例にある `{ source, decided }` の record ではなく、多言語の文字列にした。構造化は後の計画に回す。
2. `terms` は rule と同じく law でも必須にした（計画では任意）。
3. 例の書き手は式の読む関係を知らないので、資料では全関係を与えるよう指示した。読まない関係は警告だけで判定に影響しない。

元の式で例を判定した後、変異を生成する前に変えたもの:

4. 元の式で `matched` にならない例は、どの変異も自明に検出するので、変異の分析から外して結果に記録する（`excludedExamples`）。該当は下の1件。

## 例の作成

新規の subagent に [資料](../runs/0145-law-examples/authoring/brief.md) だけを渡した。資料は law の文、用語、README の該当節、関係の型、原子、操作の引数で、モデルのファイルと式は含まない。書き手は資料以外のファイルを開かず、コマンドを実行していないと報告した。[出力](../runs/0145-law-examples/authoring/output.md) は 217 行、所要 90.5 秒。

| law                               | rejects | admits |
| --------------------------------- | ------: | -----: |
| LIBRARY-LOAN-IS-RECORDED          |       2 |      3 |
| LIBRARY-RETURN-KEEPS-RECORD       |       3 |      1 |
| MICROBLOG-ACK-AFTER-WRITE         |       3 |      3 |
| MICROBLOG-ACK-MATCHES-DELIVERY    |       4 |      2 |
| MICROBLOG-REPLAY-KEEPS-ROWS       |       4 |      2 |
| MICROBLOG-READ-RESPECTS-FOLLOW    |       3 |      1 |
| MICROBLOG-INDEXED-POSTS-COMMITTED |       3 |      2 |

### 元の式で一致しなかった例

`MICROBLOG-ACK-MATCHES-DELIVERY` の rejects「stale initial request completes the in-flight retry」は、元の式で `mismatch` になった。

- 文は「ACK 要求は、同じ投稿の**同じ配信試行**にだけ使える」。
- `AckMatchesDelivery` は `(p -> delivery) in before(ackRequests)` で、ACK する組に要求があることだけを求める。
- 例は、Retry を配信中に、Initial 向けの要求で `queue_ack(Earlier, Initial)` を行うステップ。文の上では違反だが、式は受理する。
- 配信中の試行との一致は `queue_ack` の guard（`delivery in p.@inFlight`）が担っていて、claim の式には含まれない。モデルの探索ではこのステップは起きない。

人工的な変異ではなく、既存の仕様で文と式の範囲が違うことを例が示した。式を強めるか文を弱めるかは決めていない。例は仕様に残し、この law の `law-check` は `mismatch` のまま。

## 正しさ

- 構文・JSON の試験 4件、例の判定 8件、評価器 9件、CLI 4件を先に書き、Red（未定義または未実装）から Green にした。4 crate の全テスト、cargo fmt、clippy（`-D warnings`）が通る。`just support-check-staged` が通る。
- 人工故障 4件をすべてテストが検出した。

| 故障                                          | 検出したテスト         |
| --------------------------------------------- | ---------------------- |
| `rejects` と `admits` の期待を取り違える      | `law_examples` 6件失敗 |
| 帰属を外し、他の性質の拒否で `matched` にする | `law_examples` 1件失敗 |
| 読む関係の欠落を空集合で補う                  | `examples` 2件失敗     |
| `invalid` を `matched` に丸める               | `law_examples` 1件失敗 |

## 計測

[結果](../runs/0145-law-examples/result.json)。`idealis-law-examples-eval fixtures/law-examples/cases.json` で再生でき、再実行の出力は保存した結果とバイト単位で一致した。再生は、計測した 48dbdfdb4 を別の checkout に取り出してそこで build・実行する。後の木では `AckMatchesDelivery` の式を強めたので、同じコマンドでも変異の数と外した例が変わる（[0146](0146-law-example-cost.md)）。

- 対照: 7件すべてで、分析に使う例は元の式で `matched`。期待を入れ替えると全例が一致しない。原子を scope 外にすると `invalid`。
- 同値の変異は 0件、同値の判定ができなかった変異も 0件。

| law                               | 変異 | A（claim の期待判定） | B（A と例） | 追加 |
| --------------------------------- | ---: | --------------------: | ----------: | ---: |
| LIBRARY-LOAN-IS-RECORDED          |    3 |                     2 |           3 |    1 |
| LIBRARY-RETURN-KEEPS-RECORD       |    4 |                     1 |           4 |    3 |
| MICROBLOG-ACK-AFTER-WRITE         |   13 |                     6 |          13 |    7 |
| MICROBLOG-ACK-MATCHES-DELIVERY    |    5 |                     3 |           5 |    2 |
| MICROBLOG-REPLAY-KEEPS-ROWS       |   12 |                     5 |          11 |    6 |
| MICROBLOG-READ-RESPECTS-FOLLOW    |    3 |                     1 |           2 |    1 |
| MICROBLOG-INDEXED-POSTS-COMMITTED |    3 |                     2 |           3 |    1 |
| 計                                |   43 |                    20 |          41 |   21 |

| 演算子            | 変異 |   A |   B | 追加 |
| ----------------- | ---: | --: | --: | ---: |
| `true`            |    7 |   0 |   7 |    7 |
| `before-after`    |    2 |   0 |   2 |    2 |
| `rel-swap`        |   17 |   7 |  16 |    9 |
| `in-eq`           |    8 |   4 |   7 |    3 |
| `negate`          |    8 |   8 |   8 |    0 |
| `drop-antecedent` |    1 |   1 |   1 |    0 |

- 追加の検出は、式を弱める変異（`true`、`before-after`）に集中した。期待判定 `holds` は弱めた式を必ず通すので、A では検出できない。
- 例だけでは検出できず A が検出した変異が 3件ある。例は期待判定を置き換えず、補う。
- B でも検出できなかった変異は 2件。`ReplayKeepsRows` の `applied` を `timeline_appliedOnInitial` に替えたもの、`ReadRespectsFollow` の `in` を `=` にしたもの（読者が複数の相手をフォローする例がない）。

### 費用

[計測値](../runs/0145-law-examples/timing.json)。release build、5回の中央値。

| 実行                                                                |   中央値 |
| ------------------------------------------------------------------- | -------: |
| `law-check` 図書館                                                  | 0.005 秒 |
| `law-check` microblog                                               | 1.160 秒 |
| `law-check` 合計                                                    | 1.165 秒 |
| `spec-check` microblog（law 化前の rule のみ、9ea868440~1 の spec） | 1.619 秒 |
| `spec-check` microblog（law 化後）                                  | 1.616 秒 |

`law-check` の時間のほとんどは claim のモデル検査（最大 200,000 状態）で、law 化の前後の `spec-check` の差は揺れの幅に収まった。

## 判定

`hold`。

- 対照はすべて期待どおりで、追加の検出は 7件すべての law にあった（条件は3件以上）。
- 費用の条件「`law-check` の合計が1秒以下」は 1.165 秒で満たさない。この指標は例の評価ではなく既存のモデル検査の費用を含めていたが、結果を見た後で読み替えて `adopt` にはしない。
- 文法と評価器は試作として残す。既定の動作は変えていない（`uncalibrated` は警告で、`--require-calibration` は任意）。
- 人工的な式の変異の検出は、実際の仕様の誤りの発見に数えない。上の1件の食い違いは別に扱う。例の書き手と式の書き手は同じ系統のモデルで、人の書き手との比較はしていない。

## 次の仮説

- 費用の指標を、同じ仕様に対する `law-check` と `traceability` の差（例の評価だけの時間）に直した計画で測り直す。
- `MICROBLOG-ACK-MATCHES-DELIVERY` の文と式のどちらを直すかを決める。
- `witness`（非空虚性）、law 単位の `reviewed` と `stale`、`owns` と gap 分析は、計画の範囲外のまま。

## 計測後の決定

`MICROBLOG-ACK-MATCHES-DELIVERY` は式を強めた。`AckMatchesDelivery` は `(p -> delivery) in before(ackRequests) and (p -> delivery) in before(inFlight)` になった。

- 変更前の式は、`queue_ack` の guard から `delivery in p.@inFlight` を外した故障版でも `holds` だった。変更後は 8手で `violated`（初回への ACK 要求の後に再配信へ進み、配信中でない Initial を ACK する）。
- 正常版の 12項目は、参照評価器・explicit・rprob で判定が一致した。7件の law の例はすべて `matched`。
- この故障を `tests/model-patterns/worker-microblog.test.ts` に加えた。変更前の式では失敗し、変更後は通る。
- 上の計測（変異の分析と費用）は変更前の式で行ったもので、測り直していない。
