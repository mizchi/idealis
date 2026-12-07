# 読み手 A のレビュー（TLA+ / Alloy 経験者）

## 1. 課題ごとの迷いと判断

**W1 loans**
- 返却の書き方。`loans - b -> b.loans` はチートシート「削除はガードで `some tab.pending` を確認して `pending - tab -> tab.pending` と書く」に従った。
- 借り手の付け替えは `++`。「`r ++ k -> v` は右辺に現れるキーの行を左辺から除いてから右辺を加える」と、結合表（`->` が `++` より強い）に依拠。
- enum 要素を join の左に置く `B1.loans` は、例の `Waiting.jobs`（worker-pool-stop.ideal）から可能と判断。

**W2 retry**
- `var attempts: one Int` は、チートシートの型表に `Int` があるだけで、`one Int` の例は examples に見つからなかった（`one Nat` のみ）。課題が「整数」なので `Int` を採用。推測。
- 「増やした結果が 3」は `let next = attempts + 1` を使った（「`update` の先頭で `let nextRevision = revision + 1`」）。
- 範囲は `scope Int = 0..3, steps = 8`（receipt-restore-allocation.ideal の `scope Int = 0..3, steps = 16` を参照）。
- `fail` / `start` / `reset` が予約語でないかは、`behavior fail(child: Child)`（task-group.ideal）や `behavior start()`（conditional-304.ideal）で確認。`reset` は推測。

**W3 jobs**
- 引数なし `leads_to` の形は worker-retry.ideal の `leads_to UnknownEventuallyReplies with { weak retry } {…} {…}` に依拠。
- 公平性は `with { weak toggle strong work(*) }`。根拠はチートシート「公平性」節の `toggle`/`serve` 例。`weak toggle` を外すと `online = false` で止まり続ける。`strong work`（`(*)` なし）でも J2 の `work` は高々1回なので足りると考えたが、確実な `(*)` を選んだ。
- `FinishesWeakOnly` は、toggle が起き続ける実行で `work(J1)` がずっと有効ではないため `violated` と判断。
- `done` が予約語かどうかは不明。examples で変数名に使う例は見つからなかった。推測。

**W4 access**
- `TwoAdmins` は Alloy なら `#memberOf.Admin = 2` だが、右側からの join（`関係.atom`）が使えるか資料から確信できず、利用者が2人なので `all u: User | Admin in u.memberOf` と書いた。後で `stages.Running` のような右 join の例を見つけたが、書き換えなかった。
- 量化子本体の `u in revoked implies no u.memberOf` が「条件1つ」に数えられるかは、チートシート「量化子の本体は条件1つだけ」から推測（`implies` は一つの式と解釈）。
- revoke は `memberOf - u -> u.memberOf`。`withoutKeys(memberOf, u)` も候補だったが、単一の atom を集合として渡せるか不明だった。

## 2. 資料の不明点・欠落

| 場所 | 困ったこと | 重大度 |
| --- | --- | --- |
| CHEATSHEET「宣言と式」 | `var x: one Int` と `one Nat` の使い分けと、`Int` の負の値・範囲外の扱いの例がない | 中 |
| CHEATSHEET「進行性と公平性」 | 引数なし `leads_to 名前 with {…} {…} {…}` の形が本文にない（例だけ） | 中 |
| CHEATSHEET「公平性」 | `with { weak a strong b(*) }` のように複数の項目を並べる区切り（空白・カンマ）が明記されていない | 中 |
| CHEATSHEET 結合表 | 量化子 `all x: R \| …` の本体に `implies` が入るかが表から読めない。量化子の行がない | 高 |
| CHEATSHEET「集合と関係の演算」 | `関係.atom`（右からの join）が使えることが書かれていない。例でしか分からない | 中 |
| どこにもない | 予約語の一覧（`done`、`reset`、`fail` などが使えるか） | 中 |
| CHEATSHEET「公平性」 | 「必要な公平性」をどう選ぶかの手順（`weak` で足りるか `strong` が要るか）は例1つから類推するしかない | 低 |

## 3. 変更の提案

**資料1: 量化子の結合を表に足す**
- before: 結合表に量化子の行がない。
- after: 「12 | `all x: R \| 本体`、`some x: R \| 本体` | 本体は `iff` までの式1つ。`all x: R \| p implies q` は `all x: R \| (p implies q)`。カンマの後は量化子の外」

**資料2: 引数なし `leads_to` と `with` の区切り**
- before: 「`leads_to 名前(c: Client) { 前件 } { 後件 }` は…」
- after: 「`leads_to 名前(c: Client) { 前件 } { 後件 }`。引数がなければ `leads_to 名前 { 前件 } { 後件 }`。`with { weak toggle strong work(*) }` のように公平性は空白で並べる」

**資料3: 整数の状態**
- before: 「`Int`、`Nat`、`Bool`。整数範囲は `scope Int = 0..2`。」
- after: 「`var n: one Int`（負の値も取る）、`var n: one Nat`（0以上）。`scope Int = 0..3` を外れる更新は `scope_exit` になる」

**資料4: 右からの join**
- before: 「`l.holder` join」
- after: 「`l.holder` join。右からも読める: `holder.a` は `a` を保持する `Lock` の集合（`#memberOf.Admin` のように数えられる）」

**診断1: 予約語**
- 予約語を変数名・操作名に使ったら、「`done` は予約語です。別の名前にしてください」と予約語であることを明示する診断を出す（予約語でなければ不要）。

**構文1: 複数束縛の量化**
- before: `some m: Member | m in B1.loans and m in B2.loans`
- after（提案）: `some disj u1, u2: User | …` のような Alloy 形式を受け付けるか、受け付けないなら資料に「1変数ずつ入れ子にする」と書く。
