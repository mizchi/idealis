# 読者 B のレビュー（0156 writing3）

## 1. 課題ごとの迷いと決め方

### V4 review.ideal
- 決まり→guard/update: 「下書きだけを提出」→ `guard { is(status, Draft) }`、`update { status = InReview(r) }`。「審査中だけ承認・差し戻し」→ `is(status, InReview)`。「修正は2回まで」→ `revise` の guard に `revisions < 2`、update で `Draft()` と `revisions + 1`。
- 承認で審査者を引き継ぐ所が一番迷った。最初は `Approved(payload(status, InReview))` と書きたくなったが、CHEATSHEET「値を扱う」の「`Delivered(payload(status, Shipped))` は型エラー… 引数を増やせないときは値の `if` で分ける」に従い、`if { status = InReview(R1) } then Approved(R1) else Approved(R2)` にした。`approve()` は引数なしと指定されているので、この節がなければ詰まっていた。
- `Decided`: 公平性の選び方 (1)(2) に従い、後件を作る `approve`/`reject` は審査中に他の操作で無効化されないので `weak`。片方だけでも成り立つと考えたが、規則が「どちらかで決まる」なので両方挙げた（推測を含む）。
- `EventuallyApproved` の判定: `reject` に公平性がないので、提出→差し戻し→修正を2回繰り返し、3回目の差し戻しで `Rejected`・`revisions = 2` になると有効な操作がなくなる。CHEATSHEET「公平性」の「有効な操作がなくなって止まった実行は、どの公平性も満たす…後件を満たさなければ反例」から **violated** と判断。
- `Nat` と `scope Int = 0..2, steps = 8` は「整数と真偽値の状態」「scope steps が効く検査器」の記述どおり。

### V5 entry.ideal
- `Person`/`Room` は「個体の型」の `entity`（説明付き）で宣言、`scope Person = 2, Room = 2, steps = 5`。複数型と steps を1行に並べた例は `scope Client = 1, steps = 4` と `scope Worker = 1, Lock = 1` の組み合わせからの類推。
- 「どの人も少なくとも1部屋」は CHEATSHEET「固定の設定・変化する状態」の `rel allowed: Person -> some Room` をそのまま使い、`fact` は書かなかった。
- `enter` の guard は 3 条件: `r in p.allowed`（許可）、`no p.inside`（出るまで他に入れない）、`no inside.r`（1部屋1人）。右から join する `inside.r` は「join の向き」の `memberOf.Admin` から。`leave` は `inside - p -> Room`（「型の全体」の `held - s -> Customer`）で他人の行を残す。
- `SomeoneLockedOut` の判定: `some` 多重度で空の設定が除かれるので、どの設定でも到達しない。参照評価器は全設定・全状態を探すので **unreachable**（complete）と判断。SAT だと bounded の unreachable になるはず。

### V6 charger.ideal
- guard: `arrive` は `c not in waiting, c not in charging`、`plugIn` は `c in waiting, #charging < 2`（「`#A < 2` に `scope Int` は要らない」）、`unplug` は `c in charging`。
- 判定は worker-fairness/competitive.ideal と README「`GroupStrong` と `InstanceWeak` は取り合いで破れ、`InstanceStrong` … は成立」を対応づけて決めた。
  - `Charges`: 他の車が外して再来・再接続すると `plugIn(c)` の有効が途切れるので `strong plugIn(*)`。満車のまま止まらないよう `weak unplug(*)`。**holds**。
  - `ChargesWeak`: 有効が途切れ続けるので **violated**（InstanceWeak と同型）。
  - `ChargesGroup`: 他の車の `plugIn` で集合としての公平性は満たされる。**violated**（GroupStrong と同型）。
  - `ChargesNoUnplug`: 2台が充電中のまま `unplug` が起きない実行が許され、`plugIn(c)` が一度も有効にならない。**violated**。
- `NotBoth` は `no waiting & charging`（`&` は `no` より強い、結合表から）。

## 2. 分かりにくかった・不足していた点

| 場所 | 内容 | 重要度 |
| --- | --- | --- |
| CHEATSHEET「値を扱う」 | payload を構築子に渡せない理由と回避が段落中に埋もれ、表の「タグと任意のペイロード」行からは辿れない。表だけ見ると `Approved(payload(...))` と書いてしまう | 高 |
| CHEATSHEET「scope steps」 | 複数の個体型と `steps` を1行に並べる例がない | 低 |
| CHEATSHEET「固定の設定」 | `rel` の各設定で `SomeoneLockedOut` のような `reachable` が `unreachable` になるとき、coverage が `complete` かが明記されていない | 中 |
| CHEATSHEET「公平性」 | leads_to の性質に付ける公平性が「最小」でよいのか「規則に近い」ものを書くべきかの指針が `a(*)` の選び方にしかない | 低 |
| CHEATSHEET「variant」 | 引数なしタグの比較で `Draft()` と `Draft` のどちらが正しいか（`is` では括弧なし、値では括弧あり）がまとまっていない | 中 |

## 3. 変更提案

**資料**（CHEATSHEET「値を扱う」表の行）
- before: `variant Status = Ready | Shipped(Carrier)`、`Ready()`、`Shipped(Post)`、`is(status, Shipped)`、`payload(status, Shipped)`
- after: 上に加え「`payload` は構築子に渡せない。タグを替えて値を引き継ぐときは引数で受けて guard で照合するか、値の `if` で分ける（下の段落）」

**資料**（「scope steps が効く検査器」）
- before: `scope Client = 1, steps = 4` のように…
- after: `scope Person = 2, Room = 2, steps = 5` のように、複数の個体数と steps を同じ行に書ける。

**資料**（「固定の設定・変化する状態」）
- before: `reachable` はどれかの設定で成り立てばよい。
- after: `reachable` はどれかの設定で成り立てばよい。全設定・全状態を調べ終えて見つからなければ `unreachable`（`complete`）。

**診断**
- before: `expected one Carrier`
- after: `expected one Carrier: payload(...) は高々1つの値。構築子には引数か値の if を使う`

**構文**
- before: `status = if { status = InReview(R1) } then Approved(R1) else Approved(R2)`
- after（提案）: `status = Approved(the payload(status, InReview))` のように、guard で `is` を確認済みの payload を単一値として扱う明示形。現状はタグの値が増えるたび `if` の腕が増える。
