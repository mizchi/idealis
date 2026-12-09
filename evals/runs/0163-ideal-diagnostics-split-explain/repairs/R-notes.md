# R repairs notes

| case | 推定したエラーと修正 | 手がかり | 出力に足りなかったもの |
|---|---|---|---|
| h-p1-double-ampersand | `&&` は無い。`and` に置換 | rule の「`and` で結合」、found `&` | 置換文字列（replacement）が無い |
| h-p2-colon-equals | `:=` は無い。`no loans` に | rule の `no x` 例、同ファイルの `no waiting` | `none` を `no x` で書くという直接の対応 |
| h-p3-enum-trailing-bar | 末尾 `|` を削除 | fixes の replacement | なし |
| h-p4-if-without-else | 値 `if` に `else` が必須。`else count + 1` を補う | expected `else`、line 10 | rule が update 一般の説明で `if … then … else` の規則ではない。else 側の値は意図推測（Twice に到達させるため加算） |
| h-p5-is-with-parens | `is` の第2引数は裸のタグ。`Packed()`→`Packed` | 同ファイル line 7-8 の `is(state, Sent)`、column 53 | rule が guard 一般で、`is` はタグ名を取るという説明が無い |
| h-r1-int-below-range | withdraw に `balance > 0` の guard | fixes 1、before 0 / value -1 | なし（guard の式自体は無い） |
| h-r2-one-empty | `one` 変数に空集合を代入。leave に `one queue` guard | fixes の「assigned set has exactly one element」 | `one queue` という書き方の例。queue を空にすべきかは不明 |
| h-r3-lone-two | `b -> Member` は全メンバー。パラメータ `m` の誤記 | value `{B1 -> M1, B1 -> M2}`、未使用パラメータ `m` | fixes は guard / `++` を勧め、真因（`Member` と `m` の取り違え）を指さない |
| h-r4-where-constructor | extend に `end.value < 2` | fixes、before Hour(2) | 具体的な guard 式 |
| h-t1-typo-name | `laons`→`loans` | replacement | なし |
| h-t2-set-for-one | `Book.loans = M1 + M2 + Book` の型混在。兄弟モデルと同じ `some B1.loans and some B2.loans` に戻した | summary の Set[Member] と Set[Book] | どちらの項が誤りか、本来の性質の形。`+ Book` 削除だけでも通るが意味が「両メンバーが借りる」に変わるため判断に迷った |
| h-t3-unknown-tag | `Packd`→`Packed` | replacement | なし |
| h-t4-count-without-hash | `voted + 1` は集合+数。`#voted + 1` | invariant の `#voted`、Set[Nat] | 位置が behavior 先頭（line 6）で line 10 を指さない。`#` による個数の案内なし |
| h-t5-update-unknown-var | `loan`→`loans` | replacement | なし |
| p1-record-trailing-comma | 末尾 `,` 削除 | replacement | なし |
| p2-multi-binder | 量化子を入れ子に | replacement | なし |
| p3-update-comma | 代入を2行に分割 | replacement | なし |
| p4-let-after-assign | `let` を先頭へ移動 | fixes の説明 | replacement が無い（容易なので支障なし） |
| p5-with-comma | fairness のカンマ削除 | replacement | なし |
| r1-where-from-parts | book に `s.value <= e.value` | fixes、引数 Hour(1)/Hour(0) | 具体的な guard 式 |
| r2-lone-plus | `lone` を `+` で二重化。guard を `no b.loans` に | rule の `+`/`++`、fixes | guard と `++` のどちらが意図かの判断材料。貸出なので guard を選んだ |
| r3-scope-exit | total が 2 クライアント×2 で 4 まで行く。scope を 0..4 に拡大 | fixes 2、value 3 | total の最大値（4）の提示。guard 追加と拡大のどちらが意図か |
| r4-nat-negative | take に `n > 0` | fixes 1 | なし |
| t1-payload-constructor | `payload` を値 `if` に置換 | fixes 1 の例 | なし（例がほぼそのまま使えた） |
| t2-arrow-precedence | `c -> (c.used + 1)` | replacement | なし |
| t3-tag-parentheses | `Draft`→`Draft()` | replacement | なし（message の「unknown name」は誤解を招く） |
| t4-lone-compare | `some claim and …` を前置 | fixes の形 | replacement が無い |
| t5-join-direction | `member.admin` に反転 | replacement | なし |

全体: syntax 系で fixes が「rule に従って書き直せ」だけのもの（h-p1, h-p2, h-p4, h-p5）は replacement が無く、rule も文脈に合っていない場合がある（h-p5 で `is` の規則が出ない）。runtime 系は trace と before/value で原因は特定できるが、意図（guard か scope 拡大か）は残る。
