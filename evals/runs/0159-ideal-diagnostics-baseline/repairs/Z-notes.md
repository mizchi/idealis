# Z repair notes

| case | 推定したエラー | 手がかり | 確信度 | 出力に欠けていた情報 |
|---|---|---|---|---|
| p1-record-trailing-comma | レコードリテラルの末尾カンマ | `16:5 expected a name, got "}"` と直前行の `,` | high | 「末尾カンマ不可」という直接の説明。位置は `}` を指し、原因のカンマ(15行)ではない |
| p2-multi-binder | 量化子で複数束縛 `u: User, g: Group` を書けない。入れ子 `all u \| all g \|` に変更 | `11:33 expected \|, got ","` | high | 1つの量化子に束縛は1つだけという規則と書き換え例 |
| p3-update-comma | update 内の代入をカンマで区切れない。改行で区切る | `9:37 expected a name, got ","` | high | update の区切りが改行であること。「expected a name」は意図が読み取りにくい |
| p4-let-after-assign | `let` は update の先頭(代入より前)にしか置けないと判断し移動 | `10:9 expected =, got "next"`(`let` を変数名として読んでいる) | medium | `let` の配置規則。`let` を代入先と誤解した事実が出ず、推測が必要 |
| p5-with-comma | 公平性指定はカンマ区切りではない。`weak down up` と空白区切りに変更 | `6:34 expected strong, got ","` | low | 公平性リストの正しい文法。「expected strong」だけでは、名前を並べる形か `weak` を繰り返す形か分からない |
| r1-where-from-parts | `book` が start>end の Slot を作り `where` 制約違反。guard に `s.value <= e.value` | `declaration_violation` と witness(s=1, e=0) | high | どの宣言(Slot の where)が破れたかの名前と位置 |
| r2-lone-plus | `lone` の関係に2人目を `+` で追加。guard を `no b.loans` に | `declaration_violation` と witness の `B1: [M1, M2]` | high | 違反した宣言(`loans` の `lone` 多重度)の明示 |
| r3-scope-exit | total が3になり Int 範囲 0..2 を超える。guard に `total < 2` | `scope_exit` depth 3 | medium | どの変数がどの値で範囲外になったか。trace が null で反例が見えない |
| r4-nat-negative | n=0 で take して負数。guard に `n > 0` | `scope_exit` depth 2 | medium | 範囲外の変数と値、原因の behavior。trace が null |
| t1-payload-constructor | `payload(...)` の結果が lone で `Approved` が one を要求。t3 と同じ if 分岐で置き換え | `7:1 Type: expected one Reviewer` | low | 正確な式の位置(行頭 7:1 のみ)、実際の型(lone?)、payload を one にする方法 |
| t2-arrow-precedence | `c -> c.used + 1` が `(c -> c.used) + 1` と解釈される。括弧を追加 | `6:1 set operation of different arities` + 推測 | medium | 該当式の位置(behavior 行頭のみ)、演算子の優先順位、両辺の arity |
| t3-tag-parentheses | 引数なしコンストラクタは `Draft()` と書く | `5:1 unknown name Draft` + t1 の `Draft()` 表記 | medium | 「タグには括弧が必要」という説明。`is(status, Draft)` では括弧なしで通るため紛らわしい |
| t4-lone-compare | lone の `claim` を確認せず比較。guard に `some claim` を追加 | `9:22` のメッセージ全文(`some` で確認せよ) | high | なし(修正方法まで書かれている) |
| t5-join-direction | 結合の向きが逆。`admin.member` を `member.admin` に | `11:1 join of different sorts: Group and User` | high | 結合の向きを逆にする提案。列位置が行頭のみ |

## 全体の所見

- 構文エラーは位置が正確だが、文法上の規則(区切り、配置)の説明がなく、「expected X」の X から推測する必要がある。p5 は特に推測頼み。
- 型エラーは位置が `behavior`/宣言の行頭(列1)になりがちで、式を特定できない(t1, t2, t5)。
- `scope_exit` は trace が null で、変数・値・behavior が分からない(r3, r4)。`declaration_violation` は witness があるので原因を辿れるが、破れた宣言の名前がない。
