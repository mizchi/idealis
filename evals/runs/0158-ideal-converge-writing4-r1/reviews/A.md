# 読み手 A のレビュー（0158 r1）

## 1. 課題ごとの迷いと判断

### V7 refund

- `Amount` の基底: 「整数を包む」とあるが 0 以上なので `Nat where { value <= 2 }` にした。根拠はチートシート「値を扱う」の `data Amount = Nat where { value <= 1000 }` と `payment-refined.ideal`。`Int where { value >= 0, value <= 2 }` との違い（下限の書き方）は推測。
- `submit`: 決まり「超える申請は受け付けない」を guard `r.value <= p.value` にした。「`where` に反する値を構築する更新は除かれず `Declarations` が violated」「受け付けない入力は guard に同じ比較を書いて拒否する」をそのまま適用。
- `pay`: guard `some claim, refunded < claim.refund.value`、update `refunded + 1`。「`lone` のレコードを数値比較に使うときは、存在を先に確認する」に従った。申請なしの `pay` は許さないと判断（決まりは申請に対する返金と読んだ）。
- `amend`: 「返金済みの額より少なくはできない」を `refund - 1 >= refunded`、つまり `claim.refund.value > refunded` にした。新しい値は `Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }`。「`guard { some slot }` の後なら…構築に使える」「`Hour(slot.end.value - 1)`」に依拠。`refunded` は代入しないので保たれる。
- `close`: guard `refunded = claim.refund.value`、update は `claim = none` と `refunded = 0` を改行で区切る（「`update` はカンマ不可」）。
- 性質: `reachable` は `claim.paid = Amount(2)` のように比較。`payment-refined.ideal` の `request.amount = Amount(1)` に依拠。

### V8 handover

- `owner` は `Ticket -> lone Agent`、`load` は `Agent -> set Ticket`。更新は `owner ++ t -> a` と `load - t.owner -> t + a -> t`。結合の強さ表（`->` が `+`/`-` より強い、同順位は左結合）から `(load - (t.owner -> t)) + (a -> t)` と読めると判断。
- guard は `some t.owner, a not in t.owner`。`sloppyHandover` は同じ guard で `load + a -> t` のみ。
- 遷移: 「`transition` の先頭で `let`」と `candidate.after(claimed)` の例に倣い `let prev = before(t.owner)`、`t not in prev.after(load)`。`HandoverKeepsOthers` は `prev.after(load) = prev.before(load) - t`。
- 判定: `SloppyMoves` は violated（前の担当者に t が残る）。`Consistent` は、モデルに `sloppyHandover` が含まれ探索対象になるので violated（take→sloppyHandover の2手）。「モデルに誤りを再現する操作を入れたら invariant も破れる」はタスク文の意図を推測した。
- `iff` を量化子の本体に入れるため括弧で囲んだ。「量化子の本体は…`and`・`or`・`implies` を含められる」に `iff` が書かれておらず、安全側にした。

### V9 intake

- 構成は `two-stores` の例を写した。インタフェースは `model InboxPort` と `var inbox: set Job`（`scope` は「要らない」に従い省略。ただし例の `receipt-interface.ideal` には `scope` があり迷った）。
- 本体では `@inbox` でポートを読む。`storage.ideal` の `@receipt` から推測。部品の自前変数の `init` は本体に書いた（`delivery.ideal` の `init { no @received }`）。
- 受付は `ports: write`、処理は `read`。プロジェクトに `types.ideal` も並べた（「同じ型断片を含める」）。
- `withdraw` は受付箱にある仕事だけ。`seen` は変えない。
- 判定: `left_OnlyFromInbox`/`right_OnlyFromInbox` は violated（accept→process→withdraw の3手）。`ProcessedTwice` は reachable（accept→left→right の3手で4状態、`steps = 4` の SAT でも届く）。

## 2. 不明点

| 課題 | 箇所 | 迷ったこと | 重大度 |
| --- | --- | --- | --- |
| V9 | チートシート「同じ部品を二度つなぐ」 | ポート名と本体での参照名（`inbox` と `@inbox`）の対応が文章で書かれていない。例から推測 | 高 |
| V9 | 同上 | 部品自身の `var @x` の `init` を本体に書くのか、プロジェクトに書くのか。「共有変数の init はプロジェクト側」だけある | 中 |
| V9 | 同上と例 | インタフェースに `scope` は要らないとあるが、例には `scope` がある。書くと衝突するか不明 | 低 |
| V7 | 「値を扱う」 | 範囲型の基底に `Int` と `Nat` のどちらを使うべきか、`Int` の下限の書き方 | 低 |
| V8 | 「条件と代入の区切り」 | 量化子の本体に `iff` を書けるか | 中 |
| V8 | 「性質の選び方」 | `transition` の `let` 束縛を `prev.before(load)` のように前状態との join に使えるか（`candidate.before(claimed)` の一文だけ） | 低 |
| V8/V9 | 判定の決め方 | 誤りを再現する操作を含むモデルでは、その操作も `invariant` の探索に入る、と明示した文がない | 中 |

## 3. 変更提案

- 資料（チートシート「同じ部品を二度つなぐ」）
  - before: 「共有変数は `ports` で接続し、`read` と `write` を指定する。」
  - after: 「インタフェースの `var receipt` はポート名 `receipt` になり、本体では `@receipt` と書いて読み書きする。部品自身の `var @head` の `init` は本体に書く。」
- 資料（「条件と代入の区切り」）
  - before: 「`and`・`or`・`implies` を含められる」
  - after: 「`and`・`or`・`implies`・`iff` を含められる（`iff` は括弧で囲むと読みやすい）」
- 資料（インタフェース例）
  - before: `receipt-interface.ideal` に `scope Int = 0..2, steps = 8`
  - after: `scope` を外すか、「インタフェースの `scope` は無視される」と注記する。
- 診断
  - before: 本体で `inbox`（`@` なし）と書いたときの診断が資料にない。
  - after: 「`unknown name inbox`: 部品の本体ではポートを `@inbox` と書く」と案内する。
- 構文
  - before: 範囲型の下限を `Int where { value >= 0, value <= 2 }` と書くしかない。
  - after: `data Amount = Int where { 0..2 }` のような範囲指定を許すか、`Nat` を推奨と明記する。
