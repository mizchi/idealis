# P repairs notes

| case | 推定した誤り | 手がかり | 出力に欠けていたもの |
|---|---|---|---|
| h-p1-double-ampersand | `&&` は無く `and` を使う | 8:23 `got "&"`、他行の `and` | 正しい演算子名 |
| h-p2-colon-equals | `loans := none` → `no loans` | 6:14 `got ":"`、同じ init の `no waiting` | 空にする書き方 |
| h-p3-enum-trailing-bar | enum 末尾の余分な `|` | 3:1 で `var` を名前扱い | 前行末の `|` が原因だという指摘（位置が次行） |
| h-p4-if-without-else | `if` に `else` が必須。`else count + 1` を補完 | 10:3 `expected else` | else 側の値。意図（いつ数えるか）は推測 |
| h-p5-is-with-parens | `is()` の第2引数はタグ名で `()` 不要 | 6:53 `expected ), got "("`、7・8 行の `is(state, Sent)` | タグと構築子の区別の説明 |
| h-r1-int-below-range | withdraw が 0 から -1 へ。`balance > 0` guard | `scope_exit` depth 2 | どの変数・どの behavior が範囲外か。witness の trace が null |
| h-r2-one-empty | `one Clerk` に空/複数の queue を代入。`one queue` guard | witness: leave 後 `current: null` | どの宣言違反か。複数要素時の違反も別途推測 |
| h-r3-lone-two | `b -> Member` は `b -> m` の誤り | witness finalState `B1: [M1, M2]` | 違反した宣言名（`lone`）と行 |
| h-r4-where-constructor | Hour の `value <= 2` 超過。`end.value < 2` guard | witness `end.value = 3` | 違反した where 句の明示 |
| h-t1-typo-name | `laons` → `loans` | `unknown name laons` | 正確な行（7:1 は behavior 先頭）、候補名 |
| h-t2-set-for-one | Member 集合に `Book` を足している | `Set[Member] and Set[Book]` | 位置（15:1 の行全体）。修正後の意図（`= M1 + M2`）は推測 |
| h-t3-unknown-tag | `Packd` → `Packed` | `unknown variant tag Packd` | 候補タグ、正確な列 |
| h-t4-count-without-hash | `voted + 1` は `#voted + 1` | `Set[Voter] and Set[Nat]`、invariant の `#voted` | 行（6:1 は behavior 先頭）、`#` の示唆 |
| h-t5-update-unknown-var | `loan` → `loans` | `lend: loan is not a var` | 候補名 |
| p1-record-trailing-comma | レコード構築の末尾カンマ | 16:5 `expected a name, got "}"` | 末尾カンマが原因との指摘 |
| p2-multi-binder | 量化子の複数束縛は不可。`all u | all g |` に入れ子化 | 11:33 `expected |, got ","` | 入れ子で書けるかどうか（推測） |
| p3-update-comma | update の代入区切りはカンマでなく改行 | 9:37 `got ","`、他ケースの改行区切り | 区切り規則 |
| p4-let-after-assign | `let` は update の先頭にのみ置ける、と推定して移動 | 10:9 `expected =, got "next"` | `let` の位置規則。update 内で許されるかも不明 |
| p5-with-comma | fairness 列挙はカンマ区切りでない。空白区切りと推定 | 6:34 `expected strong, got ","` | 区切り方。期待トークンが `strong` だけで誤解を招く |
| r1-where-from-parts | book が start > end を許す。`s.value <= e.value` guard | witness `start 1, end 0`、p1 の guard | 違反した where 句名 |
| r2-lone-plus | `+` で lone に2人目が入る。guard を `no b.loans` に | witness `B1: [M1, M2]` | 違反宣言。`++` 化とどちらが意図か不明 |
| r3-scope-exit | total が Int 0..2 を超える。`Int = 0..4` に | `scope_exit` depth 3 | どの変数が範囲外か。trace が null |
| r4-nat-negative | take が 0 から -1。`n > 0` guard | `scope_exit` depth 2 | Nat 下限違反という説明、trace |
| t1-payload-constructor | `payload()` が lone を返し `one Reviewer` 不足。t3 と同じ if 分岐に置換 | `expected one Reviewer` | 列位置、payload の正しい使い方 |
| t2-arrow-precedence | `c -> c.used + 1` の優先順位。括弧で囲む | `set operation of different arities` | 行（6:1）、優先順位の説明 |
| t3-tag-parentheses | 引数なしタグは値として `Draft()` | `unknown name Draft`、h-p5 の `Packed()` | `()` が必要という示唆 |
| t4-lone-compare | lone の claim を比較前に `some claim` で確認 | メッセージ本文が修正方法まで示す | なし（最も十分） |
| t5-join-direction | `admin.member` の向き違い。`member.admin` | `join of different sorts: Group and User` | 行の正確な列、逆向きの提案 |

## 全体所見

- Syntax エラーは位置が正確だが「何が正しいか」が無い。区切り規則（p3/p5/p2）と `let` 位置は推測。
- Type エラーの多くは behavior 先頭の行 (`N:1`) を指し、式の位置を示さない。
- `scope_exit` は変数名も trace も出さず、モデルを読んで範囲外の演算を探す必要があった。
- `declaration_violation` は witness の finalState で原因を特定できたが、どの宣言（`one`/`lone`/where）かは明示されない。
- p2/t5 の invariant は修正後も join(U, G1) で違反しうる。構文/型の修正のみに留めた。
