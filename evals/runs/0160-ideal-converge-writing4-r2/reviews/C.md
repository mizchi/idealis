# 読み手 C のレビュー（writing4 r2）

## 1. 課題ごとの迷いと判断

### V7 Refund
- `Amount` の土台: 「0 から 2 の整数を包む」なので、チートシート「値を扱う」の `data Level = Int where { value >= 0, value <= 2 }` をそのまま使った。`Nat where { value <= 2 }` でも同じ値域になるはずだが、両方の境界を書くほうが規則に近い。
- `Claim` の制約: `payment-refined.ideal` の `where { fee.value <= amount.value }` に倣った。
- submit: ガードに `no claim, r.value <= p.value` を書いた。「`where` に反する値を構築する更新は除かれず `Declarations` が violated」（「値を扱う」）とあるため、ガードにも同じ比較が要ると判断した。
- pay: 「返金済みの額は返金額を超えない」をガード `refunded < claim.refund.value` にした。`some claim` を先に置くのは「高々一つの値を読むときは、`some` を先に書く」に従った。
- amend: 「返金済みの額より少なくはできない」は、減らした後の返金額が refunded 以上という意味に取り、`refund - 1 >= refunded` と同値の `refunded < claim.refund.value` にした。pay と同じガードになるのが気になったが、規則を読む限り正しい。`Amount(claim.refund.value - 1)` は「構築子には式も渡せる（`Hour(slot.end.value - 1)`）」に頼った。
- close: 「払い終えた」を `refunded = claim.refund.value` にした。返金額 0 の申請もすぐ閉じられるが、規則上は問題ない。
- 性質: 不変条件は `some request implies …` の例に合わせた。reachable の等式は「`lone` のレコードとの等値比較には `some` は要らない」に頼った。

### V8 Handover
- handover の load の更新: `load - t.owner -> t + a -> t` と書いた。結合表（`->` が `+`/`-` より強く、`+`/`-` は左結合）から `(load - (t.owner -> t)) + (a -> t)` と読めると判断した。
- transition: 前の担当者は前状態の値なので、「`let candidate = before(...)`」と「`a.after(load)`」の例を組み合わせて `let prev = before(t.owner)` とした。`prev.before(load)` も同じ節の記述に頼った。
- SloppyMoves の判定は violated とした。take→sloppyHandover の2手で、前の担当者に t が残る。
- Consistent の判定は violated とした。同じ2手で owner と load が食い違う。`iff` を量化子の本体に置く書き方は「量化と論理」の例に従った。
- HandoverKeepsOthers は、不整合な状態から始まる handover でも成り立つことを手で確かめた。

### V9 Intake
- インターフェース: 「`model` の行と `var` が要り、`scope` は要らない」に従い、`model InboxPort` と `var inbox: set Job` だけを書いた。例の interface には `scope` があり、書くかどうか迷った。
- 本体のポートは `@inbox` と書いた。`@` が付くのは自分の変数だけなのか、ポートにも付くのかが最初は分からなかったが、「本体では `@receipt` のように `@` を付けて読み書きし」で解決した。
- システム側の性質は `front_seen`、`left_done` と接続後の名前で読んだ（「プロジェクト側の性質からも `east_head`」）。
- @OnlyFromInbox の判定は violated とした。accept→process→withdraw の3手で起きる。ProcessedTwice の判定は reachable とした。accept→left process→right process の3手、4状態で、steps 4 に収まる。
- `some (left_done & right_done)` は括弧で範囲を明示した。前置の `some` の直後なので、「`(` で始まる条件」の罠には当たらないと判断した。

## 2. 不明・不足だった点

| 課題 | 場所 | 迷ったこと | 重大度 |
| --- | --- | --- | --- |
| V9 | チートシート「同じ部品を二度つなぐ」 | 読み取りポートを複数の部品がつなぐことの可否が書かれていない（書き込みは「一つ」とある） | medium |
| V9 | 同上 | interface に `types` の型が見えるか、interface の `model` 名が system と重なってよいかが書かれていない | low |
| V9 | 例 `eligibility-interface.ideal` | 本文は「scope は要らない」なのに、例には scope がある | low |
| V7 | 「値を扱う」 | `where` 付きの型の引数は、範囲外の値を列挙しないのか、`Amount(x)` の構築で範囲外になると何が起きるかが分からない | medium |
| V7 | 同上 | `lone` のレコードのフィールドをガードの数値比較に使う完全な例がない | low |
| V8 | 「性質の選び方」 | `transition` の `let` の後に条件を改行で並べてよいかは区切り表から推測した | low |

## 3. 変更の提案

- 資料: 「同じ部品を二度つなぐ」に読み取りポートを追記する。
  - before: 「書き込みの割り当ては共有変数ごとに一つ。」
  - after: 「書き込みの割り当ては共有変数ごとに一つ。読み取りは同じ共有変数に何個つないでもよい。」
- 資料: `where` の節に構築子の範囲外を足す。
  - before: 「別々の引数から `where` に反する `Slot` を構築する更新は除かれず…」
  - after: 「…除かれず…。`Amount(claim.refund.value - 1)` のように `data` の `where` を外れる値を構築したときも同じく `Declarations` が violated になる。」
- 資料: interface の例から `scope` を消すか、「書いても無視される」と例のコメントに書く。
- 診断: interface に `model` がないときの `expected model` と同じように、本体でポートに `@` を付け忘れたら「`inbox` はポートです。`@inbox` と書く」と出す。
- 構文: 変更の提案はなし。`let` と `prev.after(load)` の組み合わせは読みやすかった。
