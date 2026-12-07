# S 条件 修復メモ

| case | 推定した誤り | 手掛かり | 出力に欠けていたもの |
|---|---|---|---|
| h-p1-double-ampersand | `&&` は無い。`and` に置換 | `rule` の結合子一覧、`found: &` | 置換例そのもの（fix は「rule に従え」のみ） |
| h-p2-colon-equals | `:=` 代入は無い。`no loans` に | `init` の rule（`no x` の例） | `none` が使えるか、`loans = none` で良いかの明示 |
| h-p3-enum-trailing-bar | 末尾 `\|` | `replacement` | なし |
| h-p4-if-without-else | 値 `if` に `else` が必須。`else count + 1` を補完 | `expected: else` | rule が update の一般則で `if` の文法を説明していない。else 側の値は意図推測（開く時に数える） |
| h-p5-is-with-parens | `is(x, Tag)` は裸のタグ名 | `expected: )` と同ファイルの `is(state, Sent)` | rule が条件全般の説明で `is` の書き方に触れていない。fix 文言が汎用 |
| h-r1-int-below-range | withdraw に `balance > 0` ガード | fixes の 1 番目、`before: 0` | なし（ガード式の具体例は無いが十分） |
| h-r2-one-empty | 空 queue を `one` に代入。`guard { one queue }` | summary、fix の「assigned set has exactly one element」 | `one` を条件として書けるかの確証。queue を消すべきかは不明 |
| h-r3-lone-two | `b -> Member` が全 Member を割り当てる。`b -> m` に | `value: {B1 -> M1, B1 -> M2}` と未使用の `m` | fix が「ガード or `++`」で、既に `++` を使っている本件の原因（`Member`）を指していない |
| h-r4-where-constructor | extend に `end.value < 2` | fix「where と同じ条件をガードへ」 | 変換後の式（+1 を考慮した境界）の例 |
| h-t1-typo-name | `laons` → `loans` | `replacement` | なし |
| h-t2-set-for-one | `+ Book` を削除 | summary の Set[Member]/Set[Book] | 列番号が 1 で、どの項が異種か指していない。意図（全冊貸出なのか全員なのか）は推測 |
| h-t4-count-without-hash | `voted + 1` → `#voted + 1` | 不変条件 `total = #voted` との対比 | 位置が behavior 行（6 行目）で 10 行目を指さない。`#` による個数の示唆が無い |
| h-t3-unknown-tag | `Packd` → `Packed` | `replacement` | なし |
| h-t5-update-unknown-var | `loan` → `loans` | `replacement` | なし |
| p1-record-trailing-comma | レコード末尾の `,` | `replacement` | なし |
| p2-multi-binder | 量化子を入れ子に | `replacement` | なし。ただし join に admin 除外のガードが無く、不変条件が実行時に破れる可能性は出力からは不明 |
| p3-update-comma | 代入をカンマで連結 | `replacement` | なし |
| p4-let-after-assign | `let` を先頭へ | fix の説明 | `found/expected`（`next` / `=`）が誤誘導的 |
| p5-with-comma | fairness 項目のカンマ | `replacement` | なし |
| r1-where-from-parts | book に `s.value <= e.value` | fix「where をパラメータ上で述べる」、反例引数 | なし |
| r2-lone-plus | ガード `m not in b.loans` を `no b.loans` に | fix の「key has no value yet」 | ガード修正と `++` のどちらが意図か判断材料が無い |
| r3-scope-exit | total が 3 以上になる。`scope Int = 0..4` に拡大 | fix の 2 番目、`c.used < 2` から total 最大 4 と計算 | ガード追加と scope 拡大のどちらが意図か。total の上限の意味 |
| r4-nat-negative | take に `n > 0` | fixes の 1 番目 | なし |
| t1-payload-constructor | 値 `if` で R1/R2 を分岐 | fix の具体例 | なし |
| t2-arrow-precedence | `->` 右辺を括弧で囲む | `replacement` | `message` が「different arities」で summary と表現がずれる |
| t3-tag-parentheses | `Draft` → `Draft()` | `replacement` | `message` が unknown name で紛らわしい |
| t4-lone-compare | `some claim and ...` を前置 | fix の例 | replacement が無い |
| t5-join-direction | `member.admin` に | `replacement` | なし。p2 と同じく実行時に不変条件が破れるかは不明 |

## 全体

- `replacement` がある場合はほぼ機械的に直せた。
- 構文エラーで fix が「rule に従え」だけのもの（h-p1, h-p2, h-p4, h-p5）は rule が文脈の一般則で、該当の構文要素（`if`/`is`）の正しい形を示していない。
- 実行時エラーは反例トレースと値で原因特定できたが、h-r3 のように fix の汎用文言が実際の原因と合わないものがある。
- 型エラーの位置が behavior/property の先頭行・1 列になるもの（h-t2, h-t4）は、どの部分式かを自分で探す必要があった。
