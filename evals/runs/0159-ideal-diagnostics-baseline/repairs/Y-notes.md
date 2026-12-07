# Y 修正メモ

| case | 推定したエラー | 手掛かり | 確信度 | 出力に欠けていた情報 |
|---|---|---|---|---|
| p1-record-trailing-comma | レコードリテラルの末尾カンマが不可 | `16:5 expected a name, got "}"`。位置は `}` だが、原因は前行のカンマと推測 | high | 原因の位置（15行目のカンマ）。「末尾カンマ不可」という明示 |
| p2-multi-binder | 量化子で `u: User, g: Group` の複数束縛が不可。`all u | all g | ...` に入れ子化 | `11:33 expected |, got ","` | high | 正しい書き方（入れ子にするのか、別の区切りがあるのか） |
| p3-update-comma | update 内の代入はカンマ区切りではなく改行区切り | `9:37 expected a name, got ","`。改行区切りは r3 等の他モデルから類推 | high | 代入の区切りが改行であること。「a name」はカンマの次に名前が来ると読めて誤解を招く |
| p4-let-after-assign | `let` は update の代入より前に置く必要がある、と推測して先頭へ移動 | `10:9 expected =, got "next"`。`let` が代入先の名前として読まれたと解釈 | medium | `let` を update 内で使えるか、どこに置けるか。`let` を変数名として読んだ事実 |
| p5-with-comma | fairness 指定内のカンマが不可。`weak down up` と空白区切りに変更 | `6:34 expected strong, got ","` | low | 正しい列挙構文。`weak` を繰り返せるか、名前を空白で並べるのかが分からない。期待トークンが `strong` だけ表示され、他の選択肢（名前・`}`）が不明 |
| r1-where-from-parts | `book` が `s > e` の予約を受け付け、`Slot` の where 制約に違反。guard に `s.value <= e.value` を追加 | witness trace（`book(s=1,e=0)`）と `declaration_violation` | high | どの宣言（`Slot` の where）に違反したか、違反した式の名前 |
| r2-lone-plus | `Book -> lone Member` に対し、貸出中の本へ別の人を `+` で追加して lone 違反。guard を `no b.loans` に変更 | witness の finalState（`B1: [M1, M2]`） | high | 違反した宣言（`loans` の `lone`）の明示 |
| r3-scope-exit | `total` が Int 範囲 0..2 を超える。意図「合計は2まで」に合わせ guard に `total < 2` を追加 | `scope_exit` depth 3 | medium | どの変数・式が範囲外になったか。witness の trace が null で経路が見えない |
| r4-nat-negative | `take` に guard がなく `n` が負になる。guard `n > 0` を追加 | `scope_exit` depth 2 と意図文 | medium | 範囲外になった値（-1）と変数名、trace（null） |
| t1-payload-constructor | `payload(status, InReview)` が `one Reviewer` と型付けされない（lone 扱いと推測）。`if` で R1/R2 を分岐する式に置換 | `7:1 Type: expected one Reviewer` | low | 位置が behavior 先頭（7:1）で式を特定できない。実際の型（lone? set?）と、payload を `one` にする正規の方法 |
| t2-arrow-precedence | `c -> c.used + 1` が `(c -> c.used) + 1` と解析される。括弧を追加 | `6:1 set operation of different arities`。p3 の書き方から類推 | medium | 位置が behavior 先頭で式が不明。どの演算子の左右が何項関係か、優先順位の説明 |
| t3-tag-parentheses | ペイロードなしタグは `Draft()` と書く | `5:1 unknown name Draft`。t1 の `Draft()` が通っていることから類推 | high | `Draft` がタグであり `Draft()` と書くべきという提案 |
| t4-lone-compare | `claim` が lone のまま比較している。guard に `some claim` を追加 | `9:22` のメッセージ自体が `some` で存在確認せよと指示 | high | ほぼ十分。guard 内の先行条件で絞り込まれるかは明示されていない |
| t5-join-direction | join の向きが逆。`no member.admin` に変更 | `11:1 join of different sorts: Group and User` | high | 位置が行頭のみ。どちらの向きなら合うかの提案 |

## 全体

- Syntax エラーは位置が出るが、期待トークンの列挙が不完全で、正しい構文が分からないものがある（p4, p5）。
- Type エラーの多くは位置が宣言の先頭（`7:1`, `6:1`, `11:1`）で、問題の式を特定できない（t1, t2, t5）。
- 実行時の `declaration_violation` / `scope_exit` は違反した宣言・変数を示さない。`scope_exit` では trace も null で、意図文からの推測に頼った（r3, r4）。
