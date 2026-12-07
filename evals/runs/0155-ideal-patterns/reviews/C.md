# 読み手 C のレビュー（0155）

## 1. 課題ごとの迷いと判断

### V4 review.ideal
- 決まり→guard/update: 提出は `guard { is(status, Draft) }`、`update { status = InReview(r) }`。承認・差し戻しは `is(status, InReview)`。修正は `is(status, Rejected), revisions < 2` で `Draft()` と `revisions + 1`。「2回まで」を guard の `< 2` にしたのは、CHEATSHEET「自動保存」節の「`scope Int = 0..2` に対して増分のガードが `revision < 2`」に倣った。
- 承認者の引き継ぎ: `Approved(payload(status, InReview))` と書きたかったが、`payload` は別タグのとき空（lone）。guard の `is` で単一値になるかは書かれていないので、`if { status = InReview(R1) } then Approved(R1) else Approved(R2)` に逃げた。比較は Shipment 例の `status = Shipped(Post)` が根拠。
- `Decided` の公平性: 審査中は approve・reject が有効のままで、ほかの操作は無効にできない。「公平性の選び方」(2) から weak。どちらか一方で足りるが、要件に近い `weak approve weak reject` にした。
- `EventuallyApproved` の判定: reject に公平性がないため、提出→差し戻し→修正 を2回繰り返して3回目の差し戻しで `Rejected, revisions = 2` に止まる。有効な操作がないので公平性は満たされる。**violated** と判断。

### V5 entry.ideal
- 個体の型は `entity Person` / `entity Room` と `scope Person = 2, Room = 2, steps = 5`（Checkout 例の書式）。
- `allowed` は `rel ... -> set Room` と `fact { all p: Person | some p.allowed }`。`-> some Room` でも書けそうだが、rel の多重度が fact と同じく設定を絞るのかは読み取れず、Locking 例と同じ形にした。
- enter の guard は3条件（許可・本人が不在・部屋が空き `no inside.r`）。join の向きは「join の向き」節の `memberOf.Admin` から。leave は「型の全体」節の `held - s -> Customer` に倣い `inside - p -> Room`。
- `SomeoneLockedOut`: fact が全員に1部屋以上を要求するので **unreachable**。

### V6 charger.ideal
- plugIn の guard は `c in waiting, #charging < 2`。`#A = 2` に `scope Int` は要らないとあるが、`<` も同じかは推測。
- 判定（公平性の選び方 (2)(3)(4) から推論）:
  - `Charges`: 他車が空きを埋めると plugIn(c) は無効になるので `strong plugIn(*)`、空きを作る unplug は充電中の車ごとに有効が続くので `weak unplug(*)`。**holds**。
  - `ChargesWeak`: C1/C2 が外す→来る→つなぐを繰り返すと C3 の plugIn は断続的にしか有効でない。**violated**。
  - `ChargesGroup`: 同じループで plugIn（C1/C2）は起き続けるので群の strong は満たされる。**violated**。
  - `ChargesNoUnplug`: 2台が充電したまま外さなければ C3 は永久に待つ。**violated**。

## 2. 不明・不足点

| 場所 | 迷ったこと | 重大度 |
| --- | --- | --- |
| CHEATSHEET「値を扱う」variant | `is(s, T)` を guard に置いた後、`payload(s, T)` を単一値として構築子に渡せるか | 高 |
| CHEATSHEET「固定の設定・変化する状態」 | `rel` の多重度（`some`/`one`）が設定の制約になるのか、fact が必要か | 中 |
| CHEATSHEET 公平性 | 操作が何もない状態に止まる実行が公平性を満たすか（`eventually` の反例になるか）が明示されていない | 中 |
| CHEATSHEET 集合の条件 | `#A < 2` など `=` 以外の要素数比較で `scope Int` が要らないか | 低 |
| CHEATSHEET 性質 | `reachable` が rel の設定の組すべてを初期状態として探すのか | 中 |
| CHEATSHEET `scope` | entity なしで `scope Int = 0..2, steps = 8` を同じ行に書けるか（例は SmallJournal のみ） | 低 |

## 3. 変更提案

- 資料: 「値を扱う」の variant 段落に追記。
  - before: 「`payload(order.payment, Captured)` は、注文のタグが `Captured` のとき領収書を返し、別のタグのとき空になる。」
  - after: 「…別のタグのとき空になる。guard に `is(s, InReview)` を置くと、`Approved(payload(s, InReview))` のように単一値として渡せる（置けない場合は型エラー `…`）。」
- 資料: 公平性の表に1行追加。
  - before: （なし）
  - after: 「| 有効な操作がない状態 | 公平性の仮定は何も要求しないので、そこに留まる実行は `eventually`・`leads_to` の反例になる |」
- 資料: 「固定の設定」行に追記。
  - before: 「`rel authorized: Lock -> set Actor`」
  - after: 「`rel authorized: Lock -> set Actor`。`-> some Actor` と書くと、各キーに1個以上ある設定だけを探索する（`fact` と同じ働き）。」
- 診断: `payload` を単一値が必要な位置に置いたとき、「guard に `is(x, Tag)` か `some payload(x, Tag)` を足す」と修正案を出す。
- 構文: variant のタグ間で同じペイロードを移す糖衣。
  - before: `status = if { status = InReview(R1) } then Approved(R1) else Approved(R2)`
  - after: `status = Approved(payload(status, InReview))` を guard の `is` で許可する。
