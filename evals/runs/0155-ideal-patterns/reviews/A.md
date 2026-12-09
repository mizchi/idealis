# reader A レビュー（0155 writing3）

## 1. 課題ごとの迷いと決め方

### V4 Review
- 引数なしタグの書き方: `Draft()` で構築、判定は `is(status, Draft)`。チートシート「性質の選び方」の Shipment 例（`init { status = Ready() }`、`guard { is(status, Ready) }`）に従った。
- 承認者の引き継ぎ: `Approved(payload(status, InReview))`。`payload` は `lone` を返すので構築子に渡してよいか迷った。`recovery-receipt.ideal` の `Stored(known)`（`known` は `lone`、`some known` の枝内）と `delivery-ticket-drain.ideal` の `payload(frame, Notice)` を根拠に、ガード `is(status, InReview)` があれば通ると判断（推測を含む）。
- 「修正は2回まで」→ `revise` のガード `revisions < 2`。チートシート「タブごとの保存版」の「増分のガードが `revision < 2` になっているか」に従い、`scope_exit` を避けた。
- `Decided` の公平性: 審査中に有効なのは `approve`・`reject` だけで、どちらも審査中は有効であり続ける。片方の `weak` で足りるが、要件に近い `weak approve weak reject` にした。
- `EventuallyApproved` の判定: `reject` に公平性がないが、起きること自体は禁じられない。submit→reject→revise を2回まわし、3回目の reject で `Rejected`・修正2回になると有効な操作がなくなり止まる。この実行は仮定に反しないので **violated** と判断。

### V5 Entry
- 個体の型は `sig Person` / `sig Room`、`scope Person = 2, Room = 2, steps = 5`（チートシート「個体の型」）。
- 「少なくとも1部屋」は `rel allowed: Person -> set Room` と `fact { all p: Person | some p.allowed }`。Locking 例と同じ形。`-> some Room` でもよさそうだが、`rel` に `some` を書く例が見つからず fact にした。
- 入室のガード: `r in p.allowed`（許可）、`no p.inside`（他室にいない）、`no inside.r`（1室1人）。退室は `inside - p -> Room`（チートシート「型の全体」の `held - s -> Customer`）で、他人の行は残る。
- `SomeoneLockedOut`: fact で設定から除かれるので **unreachable** と判断。`rel` の値が設定ごとに全列挙され fact で絞られる、という読みは Locking 例の説明からの推測。

### V6 Charger
- 「空きがあれば」→ `#charging < 2`。「要素数の比較に `scope Int` は要らない」に従い `scope Int` は書かず、`scope steps = 8` を単独行にした。
- `Charges`: `plugIn(c)` は他車に枠を取られて無効になりうるので、公平性の選び方 (2)(3) から `strong plugIn(*)`。枠を空けるのは `unplug` なので (4) から `weak unplug(*)`。満杯が続けば unplug が起き、空きが続けば plugIn(c) が有効であり続けるので **holds**。
- `ChargesWeak`: C1 が外す→C1 が来る→C1 がつなぐ、を交互に繰り返すと `plugIn(C3)` はずっと有効ではないので **violated**。
- `ChargesGroup`: 同じ実行で `plugIn` 自体は C1/C2 で起き続け、group の strong を満たすので **violated**（worker-fairness/competitive.ideal の `GroupStrong` と同じ形）。
- `ChargesNoUnplug`: 2台が充電したまま外さず止まれば `plugIn(C3)` は一度も有効にならないので **violated**。

## 2. 資料の不明点

| 場所 | 迷った点 | 重さ |
|---|---|---|
| チートシート「値を扱う」variant 行 | `payload(x, T)` の結果（`lone`）を別タグの構築子にそのまま渡せるか、ガードの `is` で単一値と扱われるかの記述がない | 中 |
| チートシート「多重度」 | `rel` に `some` を付けられるか、付けた場合に設定の列挙から除かれるのか fact と同等か不明 | 中 |
| チートシート「固定の設定・変化する状態」 | `rel` の値はどう選ばれるか（全設定を列挙して fact で絞るのか）、`reachable` が「どれかの設定で到達」なのかが書かれていない。`SomeoneLockedOut` の判定の根拠が推測になる | 高 |
| チートシート「公平性」 | 公平な実行に停止（有効な操作がない状態での無限スタッター）が含まれるかの明示がない。`EventuallyApproved` の判定に必要 | 中 |
| チートシート「判定の語」 | 時相性質の `violated` に lasso と停止のどちらが出るか、`depth` の意味 | 低 |
| variant 比較 | `status = Draft()` と `is(status, Draft)` のどちらを推奨するか | 低 |

## 3. 変更提案

**資料1**（固定設定の意味）チートシート「固定の設定・変化する状態」行に追記。
- before: `rel authorized: Lock -> set Actor`、`var holder: Lock -> lone Actor`
- after: …上記に加え「`rel` は検査の開始時に `scope` 内のすべての値を候補にし、`fact` を満たすものだけを使う。`reachable` はどれかの設定で到達すれば `reachable`、`invariant` はすべての設定で検査する。`fact` に反する設定は存在しないので、それを問う `reachable` は `unreachable`。」

**資料2**（payload の受け渡し）variant 行に追記。
- before: `payload(status, Shipped)`
- after: `payload(status, Shipped)`。結果は `lone`。`guard { is(status, InReview) }` の下では単一値として `Approved(payload(status, InReview))` に渡せる。

**資料3**（停止と公平性）「公平性」表の「なし」行の後に追記。
- after: 「有効な操作が一つもない状態に止まる実行は、どの公平性の下でも許される。`eventually` はこの実行で `violated` になる。」

**診断1**: `rel X: A -> some B` を書いたとき、`fact` 相当として扱うか型エラーかを明示する診断（例: `multiplicity on rel restricts configurations`）。

**構文1**: 引数なしタグの比較 `status = Draft` を `Draft()` なしで許すか、許さないなら「`()` が必要」と型エラーで示す。
