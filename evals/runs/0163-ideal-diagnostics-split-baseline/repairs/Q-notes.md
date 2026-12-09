# Q 修復メモ

| case | 推定した誤り | 手がかり | 出力に欠けていたもの |
|---|---|---|---|
| h-p1-double-ampersand | `&&` は無く `and` を使う | 8:23 の `&`、15 行目の `and` | 代替演算子の提示 |
| h-p2-colon-equals | `loans := none` → `no loans` | 6:14 の `:`、同じ行の `no waiting` | 空集合の初期化の書き方 |
| h-p3-enum-trailing-bar | enum 末尾の余分な `|` | 3:1 で `var` を名前として要求 | 原因位置（2 行目末尾）を指していない |
| h-p4-if-without-else | `if` に `else` が必須 | 10:3 `expected else` | else 節の値（意図）は不明。開いた回数と解釈し `else count + 1` |
| h-p5-is-with-parens | `is` の第 2 引数はタグ名のみ | 6:53 `expected )`、7–8 行目の `is(state, Sent)` | タグに `()` を付けない旨 |
| h-r1-int-below-range | withdraw が 0 未満へ出る | Declarations の `scope_exit` depth 2 | trace が null。どの変数・遷移かが無い。guard `balance > 0` を追加 |
| h-r2-one-empty | `one Clerk` に空/複数の集合を代入 | witness の `leave` 後 `current: null` | 修正方針。空集合だけでなく 2 要素も違反しうる点は自分で推論。引数 k を足して `k in queue` で選ぶ形にした |
| h-r3-lone-two | `b -> Member` は全 Member を貸す | witness の `B1: [M1, M2]` | どの宣言（lone）に違反したか |
| h-r4-where-constructor | Hour の `value <= 2` を extend が超える | witness で `value: 3` | 違反した where 句の名前。guard を追加 |
| h-t1-typo-name | `laons` の誤字 | `unknown name laons` | 位置が behavior 先頭（7:1）、候補名の提示なし |
| h-t2-set-for-one | Member 集合に Book を足している | `Set[Member] and Set[Book]` | 位置が行頭のみ。どの項か |
| h-t3-unknown-tag | `Packd` の誤字 | `unknown variant tag Packd` | 候補タグの提示 |
| h-t4-count-without-hash | `voted + 1` は集合演算、個数 `#` が必要 | `Set[Voter] and Set[Nat]`、13 行目の `#voted` | 位置が behavior 先頭（6:1）。`#` の示唆なし |
| h-t5-update-unknown-var | `loan` は `loans` の誤字 | `loan is not a var` | 候補名 |
| p1-record-trailing-comma | レコード末尾のカンマ | 16:5 `}` で名前を要求 | 末尾カンマ不可の明示 |
| p2-multi-binder | 量化子に複数束縛不可 | 11:33 `expected |` | 入れ子 `all ... | all ...` が正しい形かは推測 |
| p3-update-comma | update 内はカンマでなく改行区切り | 9:37 の `,`、他ケースの改行区切り | 区切り規則の提示 |
| p4-let-after-assign | `let` は代入より前に置く | 10:9 `expected =`（`let` を変数名と解釈） | let の位置規則。先頭へ移動 |
| p5-with-comma | fairness 列挙はカンマ区切りでない | 6:34 `expected strong` | 区切りの正しい形。空白区切りと推測 |
| r1-where-from-parts | book が `start <= end` を満たさない Slot を作る | witness の `start 1, end 0` | 違反した where 句。p1 と同じ guard を追加 |
| r2-lone-plus | `lone` に 2 人目を追加 | witness の `B1: [M1, M2]` | guard を直すか `++` にするか。他ケースに合わせ guard `no b.loans` |
| r3-scope-exit | `total` が Int 範囲 0..2 を超える | Within/Declarations の `scope_exit` depth 3 | trace null、どの変数か不明。scope を 0..4 に拡大（他ケースと同じ） |
| r4-nat-negative | take が 0 未満へ出る | `scope_exit` depth 2 | trace null。guard `n > 0` を追加 |
| t1-payload-constructor | `payload` が one Reviewer を返さない | `expected one Reviewer` | 位置が behavior 先頭、取り出し方の提示なし。t3 と同じ if 形に置換 |
| t2-arrow-precedence | `->` が `+` より強く結合 | `set operation of different arities` | 位置が behavior 先頭。括弧の示唆なし |
| t3-tag-parentheses | 引数無しタグも構築時は `Draft()` | `unknown name Draft`、他ケースの `Packed()` | 構築と判定の書き分けの説明 |
| t4-lone-compare | lone の claim を存在確認せず比較 | メッセージが `some` での確認を指示 | 不足なし（最も親切な出力） |
| t5-join-direction | join の向きが逆 | `join of different sorts: Group and User` | 位置が行頭。`member.admin` の提示なし |

全体: 構文エラーは位置が正確だが「正しい形」を示さない。型エラーは位置が behavior/宣言の先頭に丸められる。実行時の `scope_exit` は trace が null で、変数も遷移も分からない。
