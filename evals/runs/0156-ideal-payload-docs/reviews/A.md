# 読み手 A のレビュー（0156）

## 1. 課題ごとの迷いと決め方

### V4 review.ideal
- 構築子: `Draft()`・`Rejected()` の空括弧は CHEATSHEET「性質の選び方」の `init { status = Ready() }` に従った。
- `approve()` は引数がなく、審査者を引き継ぐ必要がある。CHEATSHEET「値を扱う」の「引数を増やせないときは値の `if` で分ける（`status = if { status = Shipped(Post) } then Delivered(Post) else Delivered(Courier)`）」をそのまま使った。`Approved(payload(...))` が型エラーになることも同節で分かった。
- guard/update: 提出は `is(status, Draft)`、承認・差し戻しは `is(status, InReview)`、修正は `is(status, Rejected), revisions < 2` で `revisions + 1`。`< 2` は `scope_exit` 回避（CHEATSHEET 自動保存の段落「増分のガードが `revision < 2`」）。
- `Decided`: 審査中は `approve`・`reject` とも他操作で無効化されないので weak（公平性の選び方 (2)）。片方で足りるが、規則が「審査中でなくなる」なので両方挙げた。最小性の要求が厳密なら1つにすべきか迷った（推測）。
- `EventuallyApproved`: 判定は `violated` と予想。差し戻し→修正を2回繰り返し、3回目の差し戻しで `Rejected`・`revisions = 2` に止まる。有効な操作がなく、「止まった実行はどの公平性も満たす」（CHEATSHEET 公平性）ので反例になる。

### V5 entry.ideal
- 個体の型は `sig Person` / `sig Room`（CHEATSHEET 宣言と式「個体の型」）。
- 「少なくとも1つ」は `rel allowed: Person -> some Room`。CHEATSHEET の「`some` だけでも、空の設定は除かれる」に依った。`fact` を足す案と迷ったが、多重度で足りると判断。
- guard: `r in p.allowed`、`no p.inside`、`no inside.r`。`inside.r` の向きは「join の向き」の `memberOf.Admin` から決めた。
- leave: `inside - p -> Room`（「キー `s` の行をすべて消すのは `held - s -> Customer`」）。他人の行は残る。
- `SomeoneLockedOut`: `some` で空集合の人を持つ設定が除かれるので `unreachable` と予想。「`reachable` はどれかの設定で成り立てばよい」とあるが、`some` に反する設定は対象外と読んだ。

### V6 charger.ideal
- plugIn の guard は `c in waiting, #charging < 2`。`#A < 2` に `scope Int` は不要（CHEATSHEET「集合についての条件」）なので `scope steps = 8` 単独にした。
- `Charges`: `plugIn(c)` の有効性は他車の `plugIn` で失われるので `strong plugIn(*)`、空きを作る `unplug` に `weak unplug(*)`（選び方 (2)(3)(4)）。`holds` と予想。
- `ChargesWeak`: `violated` と予想。C2・C3 が外す→再来→つなぐを交互に繰り返すと、`plugIn(C1)` は断続的にしか有効でなく weak が効かない。`arrive` に仮定がないのは反例を妨げない（「with に挙げていない操作には仮定がない」）。
- `ChargesGroup`: 同じ反例で `violated`。`strong plugIn` は「どれかの引数の組」で起きれば満たされる。
- `ChargesNoUnplug`: 2台が充電中のまま止まれば `plugIn(C1)` は一度も有効にならず `violated`。

## 2. 分かりにくかった点

| 場所 | 迷ったこと | 重大度 |
| --- | --- | --- |
| CHEATSHEET 公平性 | 「成り立つのに必要な公平性」が最小集合を指すのか、十分であればよいのか資料に基準がない | 中 |
| CHEATSHEET 宣言と式 `rel` 行 | `some` に反する設定と `reachable` の関係（除かれた設定は「どれか」に含まれない）を1文で明示していない | 中 |
| CHEATSHEET 値を扱う | 引数なし構築子 `Draft()` の括弧が必須か省略可か、表の `Ready()` 以外に説明がない | 低 |
| CHEATSHEET 性質 | `eventually` に引数を付けられるか、`with` の位置（名前直後）が例からしか読めない | 低 |
| CHEATSHEET 個体の型 | `sig` と `entity` の使い分け（検査上の差の有無）が不明 | 低 |
| CHEATSHEET 公平性 | 止まった状態の扱いは書いてあるが、`eventually` で「終端状態が後件を満たさない」例がない | 低 |

## 3. 変更提案

- 資料: CHEATSHEET 公平性の選び方の末尾に追記。
  - before: 「(4) 有効にする条件を作る操作（下の `toggle`）にも公平性を付ける。」
  - after: 「(4) …にも公平性を付ける。(5) 必要な公平性とは、外すと反例が出る項目だけを残した集合を指す。どちらか一方で後件に届く操作が複数あるときは、要件の言い方に近いほうを選ぶ。」
- 資料: `rel` 行に追記。
  - before: 「`rel allowed: Person -> some Room` の `some` だけでも、空の設定は除かれる」
  - after: 「…空の設定は除かれる。除かれた設定は `reachable` の『どれかの設定』にも含まれないので、`some p: Person | no p.allowed` は `unreachable` になる」
- 資料: 「値を扱う」の表に追記。
  - before: 「`Ready()`、`Shipped(Post)`」
  - after: 「`Ready()`（ペイロードのないタグも括弧が必要）、`Shipped(Post)`」（括弧が任意ならその旨を書く）
- 診断: `with` の項目が後件に寄与しない場合（例: 後件を変えない操作だけの `with`）に注意を出し、「必要な公平性」の判断を検査器側で補助する。
- 構文: 公平性で「どれか一方」を表す書き方がないため、`weak (approve | reject)` のような選言は不要と明記するか、`weak approve weak reject` が「両方を仮定」することを表の `with` 行に例で示す（before: 「すべてを仮定する」、after: 「すべてを仮定する（`weak approve weak reject` は両方を個別に仮定）」）。
