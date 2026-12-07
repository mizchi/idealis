# レビュー A（TLA+/Alloy 経験者、資料のみで記述）

## 1. 課題ごとの迷いと決め方

### V1 queue.ideal
- join: 「2枚まで」→ `len(line) < 2`、「2度並ばない」→ `t not in elements(line)`、「呼ばれた券は並べない」→ `t not in served`。更新は `append`。`max = 2` を超える append は `scope_exit` になる（チートシート「宣言に反する更新」の表）ので、ガードで防ぐ必要があると判断。
- serve: `guard { some at(line, 0) }` と `served + at(line, 0)`、`tail(line)`。根拠はチートシート「列の先頭を末尾へ移す式」と rotate-queue.ideal。`at` が `lone` を返し、`some` で単一値扱いになる規則に従った。
- leave: `removeAll(line, t)`。「残りの順序と重複を保つ」（backpressure/channel.ideal の節）に依拠。列に重複がない前提なので `removeAt` + 添字検索は不要と判断。
- NoDuplicates は deduplicate-batch.ideal の `#elements(applied) = len(applied)` をそのまま使った。ServedNotWaiting は `no served & elements(line)`。`elements` が `set Ticket` を返し `&` が使える、は推測（例は `in` と `=` のみ）。

### V2 seats.ideal
- 多重度は「席ごとに高々1人」→ `Seat -> lone Customer`。
- hold: 3つの決まりを `no s.held, no s.booked, no held.c` に。「予約済みの席は押さえの数に入らない」は、held と booked が重ならない構成なので `held.c` だけ数えれば足りると判断。join の向きはチートシート「join の向き」。
- confirm: `c in s.held`（tutorial の giveBack と同形）。更新は `held - s -> c` と `booked ++ s -> c`。`+` でも結果は同じはずだが、宣言違反の可能性を消すため `++` にした。
- release: 引数に客がないので `held - s -> Customer`（「キー u の行をすべて消すには `memberOf - u -> Group`」）。
- BothBookedBySame は `booked.c = Seat`。型名を全体集合として書けるのは worker-counter.ideal の `finished = Worker` から。

### V3 quota.ideal
- `var used: Client -> one Nat`、`init { used = Client -> 0 }`（checkout / multi-stream の例）。
- request: `c.used < 2` と `used ++ c -> (c.used + 1)`。Int 範囲 0..2 なので上限ガードがないと `scope_exit`（チートシート自動保存の節「増分のガードが `revision < 2`」）。
- tick: ガードなし。ガード省略可は toggle の例から。
- 公平性: 後件に必要なのは tick のみ、tick を無効にする操作はないので `weak tick`（「公平性の選び方」(1)(2)）。全員 0 のときの tick は状態を変えない1歩で「起きたとも有効だったとも数えない」が、前件 `A.used = 2` の間は状態を変えるので問題ないと判断。NoFairness はモデルに `fairness` を置かず、明示的に `with {}`。

## 2. 不明点・不足

| 場所 | 迷った点 | 深刻度 |
| --- | --- | --- |
| チートシート「有限列」表 | `elements(log)` の結果型（集合か）と `&`・`-`・`no` との組み合わせが例にない | 中 |
| チートシート「宣言と式」 | 型名（`Seat`）を全体集合として式に書けるかが表に無い。worker-counter.ideal で推測 | 中 |
| チートシート「条件と代入の区切り」 | 空の `guard` を省けるかの明記がない（toggle の例から推測） | 低 |
| チートシート「公平性」 | 前件の間だけ非スタッターになる操作（tick）に `weak` が効くかの説明がない。スタッター規則との関係が読み取りにくい | 中 |
| チートシート「宣言と式」 | `not ( … )` のように括弧付き条件を `not` で否定できるか不明。避けて `or` で書いた | 低 |
| tutorial | sequence の基本（`Line[]` での空初期化、`append` の上限）がチートシートへのリンクのみ | 低 |
| tasks.md | `scope steps` だけを書く `scope steps = 6` が有効か（Shipment 例で確認できたが、enum だけのモデルで個体数 scope が不要かは明記なし） | 低 |

## 3. 変更提案

- 資料: チートシート「有限列」表に追記。
  - before: `elements(log)`
  - after: `elements(log)`（値の集合。`no served & elements(line)` のように集合演算に使える）
- 資料: 「宣言と式」表に行を追加。
  - before: （なし）
  - after: `| 型全体 | 型名はその型の全個体の集合として書ける（`booked.c = Seat`）。enum だけのモデルでは個体数の scope は不要 |`
- 資料: 公平性の節に一文追加。
  - before: 「状態を変えない1歩…は、その操作が起きたとも有効だったとも数えない。」
  - after: 同文 +「全員を0に戻す tick は全員0の状態では有効と数えないが、誰かが1以上の間は有効であり続けるので、`weak tick` で `leads_to { A.used = 2 } { A.used < 2 }` が成立する。」
- 診断: `append` が `max` を超える更新を検出したとき、`scope_exit` の診断に「ガード `len(x) < max` を追加」を示す。
  - before: `scope_exit`
  - after: `scope_exit: append on Line exceeds max = 2; add guard len(line) < 2`
- 構文: ガード省略を明記し、`behavior tick() { update { … } }` を正式例としてチートシートの宣言表に載せる。
  - before: （例 toggle のみ）
  - after: 「`guard` は省略でき、常に有効」
