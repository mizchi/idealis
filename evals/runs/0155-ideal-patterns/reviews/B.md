# 読者 B（バックエンド開発者、形式手法の経験なし）のレビュー

## 1. 課題ごとの迷いと決め方

### V4 review.ideal
- guard と update: 提出は `is(status, Draft)` を guard にし、更新は `InReview(r)`。承認と差し戻しは `is(status, InReview)` を guard にした。修正は `is(status, Rejected)` と `revisions < 2` を guard にし、`Draft()` に戻して回数を1増やす。チートシートの Shipment 例（`guard { is(status, Ready) }`、`Ready()`）にならった。
- 一番迷ったのは承認で「審査していた人」を引き継ぐ書き方。`Approved(payload(status, InReview))` と書きたかったが、`payload` は「別のタグのとき空」と説明されている。「高々一つの値を読むときは、some を先に書く」とあるので、`is(...)` の guard でも単一値として扱われるかは分からなかった。そこで `if { status = InReview(R1) } then Approved(R1) else Approved(R2)` で避けた（Shipment の `guard { status = Shipped(Post) }` を根拠にした）。
- `Decided` は、審査中なら approve と reject の両方がずっと有効で、ほかの操作では無効にならないので weak にした。「公平性の選び方」(2) に従った。必要なのは片方だけだが、`weak approve weak reject` と書いた。
- `EventuallyApproved` は `violated` と判断した。reject には公平性がないが実行はできる。そのため、提出、差し戻し、修正を2回繰り返すと Rejected・2回で止まる実行が反例になる（「with に挙げていない操作には仮定がない」）。
- `ApprovedAfterRevision` は `revisions = 1` とした（「1回修正した後」を、ちょうど1回と読んだ）。

### V5 entry.ideal
- 「少なくとも1つ」を `rel allowed: Person -> some Room` と書くか、`set` と `fact` で書くかで迷った。Locking 例が `set` と `fact { all l: Lock | some l.authorized }` を使っているので、後者にした。rel の多重度が設定の制約として効くのか、`Declarations` 違反になるのかは書かれていない。
- 部屋が空いていることは `no inside.r` で書いた。「join の向き」の `memberOf.Admin` から類推した。出るときは `inside - p -> Room` で、行の削除例をそのまま使った。
- `SomeoneLockedOut` は、fact が設定から除くので `unreachable` と判断した。ただし fact で設定を除いた結果が「到達しない」なのか `empty` なのかは推測。

### V6 charger.ideal
- worker-fairness/competitive.ideal と README の「GroupStrong と InstanceWeak は取り合いで破れ、InstanceStrong は成立」を下敷きにした。
- `Charges`: `strong plugIn(*) weak unplug(*)` で holds。
- `ChargesWeak`: violated。ほかの車の出入りで plugIn(c) が有効と無効を繰り返す。
- `ChargesGroup`: violated。ほかの車の plugIn が起き続ければ足りる。
- `ChargesNoUnplug`: violated。2台が充電中のまま止まる。
- 空きの判定に `#charging < 2` を使ってよいかは、「`#A = 2` に scope Int は要らない」から類推した（`<` は明記なし）。

## 2. 分かりにくかった・足りなかった点

| 場所 | 困ったこと | 重大度 |
| --- | --- | --- |
| CHEATSHEET「値を扱う」variant | payload を別の variant の構築子へ渡す例がない。`is()` の guard の下で単一値になるかが不明 | 高 |
| CHEATSHEET「固定の設定」 | `rel` の多重度（`some`）が設定を絞るのか、宣言違反になるのか書かれていない | 中 |
| CHEATSHEET「判定の語」 | fact で全設定から除いた条件の reachable が `unreachable` になるのか `empty` になるのか不明 | 中 |
| CHEATSHEET「公平性」 | `eventually` に `with` を付ける構文の例が本文にない（examples 内の例で確認した） | 低 |
| CHEATSHEET「集合についての条件」 | `#A < 2` のような大小比較に scope Int が要るかどうか | 低 |
| CHEATSHEET「scope steps」 | sig と Int を含むモデルで `steps` を同じ scope 文に書いてよいか。例は `scope Client = 1, steps = 4` だけ | 低 |

## 3. 変更の提案

- **資料**（variant の節）
  - 変更前: 「`payload(order.payment, Captured)` は…別のタグのとき空になる。」
  - 変更後: 上の文に次を追記する。「タグを保ったまま別のタグへ移すには、`guard { is(status, InReview) }` の下で `status = Approved(payload(status, InReview))` と書ける（書けない場合は `if` で分岐する例を示す）。」
- **資料**（固定の設定）
  - 変更前: 「`rel authorized: Lock -> set Actor`」
  - 変更後: 「`rel` の多重度は設定の候補を絞る（`Person -> some Room` は `fact { all p: Person | some p.allowed }` と同じ）」。実際の意味に合わせて書く。
- **診断**
  - fact によってどの設定でも条件が満たせない reachable について、`unreachable` に「fact が除外」という診断を付ける。
- **構文**
  - `eventually 名前 with { … } { 条件 }` を「進行性と公平性」の例に1行足す。
    - 変更前: `eventually FirstService { some served }`
    - 変更後: `eventually FirstService with { weak request weak serve } { some served }`
