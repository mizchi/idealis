# X 修正メモ

| case | 推定したエラー | 手がかり | 確信度 | 出力に欠けていた情報 |
|---|---|---|---|---|
| p1-record-trailing-comma | レコード構築子の末尾カンマが不可。`end: ...,` のカンマを削除 | `16:5 expected a name, got "}"`（`}` の直前の `,` が原因と読める） | high | 「末尾カンマ不可」と言わず、位置がカンマではなく次の `}` を指す |
| p2-multi-binder | `all u: User, g: Group` の複数束縛が不可。`all u: User \| all g: Group \|` に入れ子化 | `11:33 expected \|, got ","` | high | 複数変数を書く正しい形（入れ子か別構文か）の提示がない |
| p3-update-comma | update 内の代入区切りにカンマは不可。改行で分けた | `9:37 expected a name, got ","` | medium | 区切りが改行であることの説明がない。「expected a name」は区切りの問題に見えにくい |
| p4-let-after-assign | `let` は代入より前に置く必要がある（と推測）。`let` を update の先頭へ移動 | `10:9 expected =, got "next"`（`let` を代入先の名前として読んでいる）＋ケース名 | low | `let` の位置制約や、`let` がそこではキーワードとして扱われないことの説明がない |
| p5-with-comma | `with { ... }` の公平性指定の区切りにカンマは不可。改行区切りに変更 | `6:34 expected strong, got ","` | low | 期待トークンが `strong` だけ表示され、`weak`/`}`/改行など他の候補が見えない。正しい区切りが分からない |
| r1-where-from-parts | `book` が `start <= end` を検査せず、`Slot` の where 条件に違反する値を作る。guard に `s.value <= e.value` を追加 | witness の trace（`book s=1,e=0`）と `declaration_violation` | high | どの宣言（`Slot` の where）が破れたかの名前と位置がない |
| r2-lone-plus | `Book -> lone Member` なのに貸出中の本へ別会員を追加できる。guard を `no b.loans` に変更 | witness の trace（B1 に M1, M2）と `declaration_violation` | high | 破れた宣言（`loans` の `lone`）の名前がない |
| r3-scope-exit | `total` が Int 範囲 0..2 を超える。guard に `total < 2` を追加 | `scope_exit` depth 3 | medium | どの変数・式が範囲外になったか、trace が `null` で出ない |
| r4-nat-negative | `take` が n=0 でも実行され Nat が負になる。guard `n > 0` を追加 | `scope_exit` depth 2（Empty は reachable なので take 由来と推測） | medium | 負値になった式と trace が出ない。「Nat の下限割れ」と「Int 範囲外」の区別がない |
| t1-payload-constructor | `payload(status, InReview)` が `one Reviewer` を返さない（lone 扱い）と推測。`approve(r: Reviewer)` に引数を取り `status = InReview(r)` で照合する形へ変更 | `7:1 expected one Reviewer` | low | 位置が behavior 先頭のみで式を指さない。実際の型（lone か set か）も出ない |
| t2-arrow-precedence | `c -> c.used + 1` が `(c -> c.used) + 1` と解釈される。括弧を追加 | `6:1 set operation of different arities`＋推測 | medium | 位置が behavior 先頭で行・式を特定できない。演算子の優先順位への言及がない |
| t3-tag-parentheses | 引数なしタグも `Draft()` と書く必要がある | `5:1 unknown name Draft`＋t1 の `Draft()` 表記 | medium | 「タグには `()` が必要」という案内がない。名前は宣言済みなので「unknown」は誤解を招く |
| t4-lone-compare | `claim` が lone で空の可能性がある。guard に `some claim` を追加 | `9:22 ... Check presence with some before using it` | high | 特になし（修正方法まで書かれている） |
| t5-join-direction | `admin.member` の結合方向が逆。`no member.admin` に変更 | `11:1 join of different sorts: Group and User` | medium | 位置が行頭のみ。どちら向きに書けばよいかの提示がない |

## 全体
- 構文エラーは位置が正確な一方、正しい書き方の提示がない。
- 型エラーの多くが位置を宣言の先頭（列 1）にしか出さず、式を特定できない。
- 実行時診断（`declaration_violation` / `scope_exit`）は破れた宣言名・変数名を出さない。`scope_exit` は witness の trace も `null`。
- checker は最初のエラーしか出さないように見える。t3 の `if { ... } then ... else` などは確認できず、ほかにもエラーが残っている可能性がある。
