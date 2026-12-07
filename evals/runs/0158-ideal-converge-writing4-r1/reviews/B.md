# 読み手 B のレビュー（writing4 / 0158 r1）

## 1. 課題ごとの迷いと決め方

### V7 Refund
- 型の制約: `data Amount = Nat where { value <= 2 }`、`data Claim = {…} where { refund.value <= paid.value }`。チートシート「値を扱う」の `data Request = … where { fee.value <= amount.value }` と `payment-refined.ideal` をそのまま写した。`data` の末尾カンマは「`data` の宣言では末尾のカンマを書ける」を根拠に残した。
- submit: 「`where` に反する値を別々の引数から構築すると `Declarations` が violated」（「値を扱う」）とあるので、guard に `r.value <= p.value` を重ねた。
- pay / amend / close: `lone` の数値比較は「存在を先に確認する」に従い `some claim, …` の順。amend の「返金済みより少なくできない」は `refund - 1 >= refunded` を `claim.refund.value > refunded` に直した（推論）。構築は `Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }`。「`guard { some slot }` の後なら…構築に使える」と `Hour(slot.end.value - 1)` を根拠にした。close は `claim = none` と `refunded = 0`。
- reachable は payment 例の `request.amount = Amount(1) and …` の形を真似た。`some claim` を前置すべきかは推測で省いた（等値比較なので不要と判断）。
- `refunded` は「0以上の整数」なので `one Nat`。submit で `refunded` を 0 に戻すかは迷ったが、close で 0 に戻るので不要と判断。

### V8 Handover
- handover の load 更新は `load - t.owner -> t + a -> t`。結合表（`->` が強い、`+`/`-` は左結合）から `(load - (t.owner -> t)) + (a -> t)` と読んだ。owner は `++` で置き換え（「キーの値を置き換えるには `++`」）。
- transition は「`transition`（`let` の後）」が条件の区切り表にあることと `candidate.after(claimed)` の例から、`let prev = before(t.owner)` → `prev.after(load)` と書いた。
- SloppyMoves の判定: take → sloppyHandover の2手で前の担当者に t が残るので `violated`。多重度違反はない（`load` は `set`）ので `unknown` にはならないと判断。
- Consistent: `all t | all a | a in t.owner iff t in a.load`。量化子は1変数ずつ（チートシート「量化と論理」）。sloppy の後に崩れるので `violated`（深さ2）。

### V9 Intake
- インターフェースに `inbox`（`@` なし）、本体で `@inbox` と書く形は library-membership の `eligibility-interface.ideal` / `library.ideal` から推測した。チートシートには明記がない。
- 部品自身の `init { no @seen }` は本体に書いた（library.ideal に倣う）。共有の `init { no inbox }` は system.ideal。
- 処理の部品は `read` ポート。front は `write`。ポートの値は `"inbox": "inbox"`。
- OnlyFromInbox: accept → left_process → withdraw の3手で `violated`。ProcessedTwice は `some left_done & right_done`（`&` は `some` より強い）で、3手なので steps=4（4状態）に収まり `reachable`。
- `scope steps = 4` は「`enum` だけのモデルでは単独の行に書ける」に従い system.ideal に置いた。

## 2. 分かりにくかった・欠けていた点

| 課題 | 場所 | 迷った内容 | 重大度 |
| --- | --- | --- | --- |
| V9 | CHEATSHEET「同じ部品を二度つなぐ」 | インターフェースの `var inbox` と本体の `@inbox` の対応規則が文章にない。例を読んで推測した | high |
| V9 | 同上 | 部品の自変数の `init` を本体に書くのかプロジェクト側に書くのか。「共有変数の宣言と `init` はプロジェクト側」とだけある | medium |
| V9 | 同上 | `scope` をどのファイルに書くか（インターフェース例には `scope` があるが「要らない」とある） | low |
| V7 | 「値を扱う」 | `lone` のレコードとの等値比較（reachable）で `some` が要るか不明。数値比較の場合しか書かれていない | medium |
| V7 | 同上 | `where` に反する構築が guard で弾かれていれば `Declarations` は holds か、一度も構築されない分岐も検査されるのか | low |
| V8 | 「性質の選び方」 | `transition` の `let` が複数条件の前に1つだけか、複数並べられるか不明 | low |

## 3. 変更提案

- 資料（high）: CHEATSHEET「同じ部品を二度つなぐ」に追記。
  - before: 「部品が読める状態は自身の変数とポートの接続先。」
  - after: 「部品が読める状態は自身の変数とポートの接続先。インターフェースでは `var inbox: set Job` と `@` なしで宣言し、本体では `@inbox` と書く。部品自身の変数の `init` は本体に書く（`init { no @seen }`）。」
- 資料（medium）: 「値を扱う」の `lone` 段落。
  - before: 「`lone` のレコードを数値比較に使うときは、存在を先に確認する。」
  - after: 「`lone` のレコードを数値比較に使うときは、存在を先に確認する。値どうしの等値（`claim.paid = Amount(2)`）は空なら偽になるので `some` は要らない。」（実際の挙動に合わせて）
- 診断（medium）: 部品本体で `@inbox` をインターフェースにない名前で書いた場合、「インターフェース `inbox-interface.ideal` に `inbox` がない」とポートファイルを名指しするエラーにする。
- 構文（low）: `transition` の `let` を複数書けるか明記し、書けるなら例を1つ足す。
  - after: 「`let` は条件より前に1行に1つずつ並べられる。」
