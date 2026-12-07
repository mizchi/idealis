# 読者 B のレビュー（writing4 r2）

## 1. 課題ごとの迷いと決め方

### V7 refund
- `Amount` は CHEATSHEET「値を扱う」の `data Level = Int where { value >= 0, value <= 2 }` をそのまま使った。`Nat where { value <= 2 }` でも同じかは判断できず、「整数」に合わせて `Int` を選んだ。
- `Claim` は payment-refined.ideal の「末尾カンマ付き `data` + `where { fee.value <= amount.value }`」を写した。
- guard: submit は `no claim, r.value <= p.value`。「where に反する値を構築する更新は除かれず `Declarations` が violated」（CHEATSHEET「値を扱う」）を読み、guard にも同じ比較を書いた。pay は `some claim and refunded < claim.refund.value`（「高々一つの値を読むときは some を先に」）。amend は `claim.refund.value > refunded` にした。減らした後も返金済み以上になる条件で、値が 0 未満にならないことも兼ねる。close は `refunded = claim.refund.value`。
- update: amend は `Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }`（「`guard { some slot }` の後ならフィールドを構築に使える」「構築子には式も渡せる」）。close は `claim = none` と `refunded = 0`。
- reachable はレコードとの等値で書いた（「lone のレコードとの等値比較に some は要らない」）。どちらも `submit→pay→pay` または `submit→pay` の 2〜3 手で、steps 6 に収まる。WithinRefund は holds と判断した。

### V8 handover
- `owner: Ticket -> lone Agent`、`load: Agent -> set Ticket`。handover の更新は `owner ++ t -> a` と `load - (t.owner -> t) + (a -> t)`。結合の強さの表（`->` が `+`・`-` より強い）で括弧は不要と読めたが、読みやすさのため付けた。
- transition は「前状態で読んだ値を後状態のキーに使う」節の `let` と `a.after(load)` を使った。`let prev = before(t.owner)` の後に `t not in prev.after(load)` と書いた。
- 判定: SloppyMoves は `take(T1,A1)→sloppyHandover(T1,A2)` で前の担当者 A1 に T1 が残るので violated。Consistent も同じ 2 手で violated。HandoverKeepsOthers は guard で前の担当者と a が別なので holds と判断した。
- Consistent は CHEATSHEET の `all u | all g | … iff …` の形をそのまま使った。

### V9 intake
- two-stores と library-membership を手本にした。interface は `model` と `var` だけにし、scope は「要らない」の記述に従って書いていない。
- worker の guard は `j in @inbox, j not in @done` で、更新は `@done` だけ。front の withdraw は `j in @inbox` で、`@seen` は変えない。
- 判定: OnlyFromInbox は `front_accept(J1)→left_process(J1)→front_withdraw(J1)` で violated。InboxWasAccepted は holds。BothBusy と ProcessedTwice は `accept→left_process→right_process` の 3 手（4 状態）なので reachable。
- `some left_done & right_done` は優先順位の表（`&` は 4、`some` は 7）から `some (left_done & right_done)` と読めると判断した。
- `steps` は enum だけのモデルなので `scope steps = 4` を system.ideal に単独で書いた。

## 2. 不明・不足点

| 課題 | 場所 | 困ったこと | 重大度 |
| --- | --- | --- | --- |
| V9 | CHEATSHEET「同じ部品を二度つなぐ」 | 部品の性質 `@X` が書き込み権のない状態（他部品が書くポート）を読むとき、読み取り専用ポートでも検査対象になるかが書かれていない | 中 |
| V9 | 同上 | interface に scope を書かないとき、`steps` をどこに書けば効くか（system 側か interface 側か）が明示されていない | 中 |
| V7 | CHEATSHEET「値を扱う」 | `Nat where { value <= 2 }` と `Int where { value >= 0, … }` が同じ値域かが書かれていない | 低 |
| V7 | 同上 | guard の条件をカンマで分けたとき、2 つ目の条件で `claim.refund` を単一値として読めるかが曖昧（「二つのガードに分けてもよい」の意味）。`and` で 1 条件にして逃げた | 中 |
| V8 | 「transition の let」節 | `let` の後の複数条件を改行で区切ってよいかが、例が 1 条件だけなので確信が持てない | 低 |
| V9 | two-stores 例 | プロジェクト側の共有変数と部品のポートを同名（`inbox`→`inbox`）にした例がない | 低 |

## 3. 変更提案

- **資料**（CHEATSHEET「高々一つの値を読むとき」）
  - before: 「同じ指定を二つのガードに分けてもよい。」
  - after: 「`guard { some request, request.captured >= cursor }` のようにカンマで区切った後の条件でも、単一値として読める。」
- **資料**（CHEATSHEET「同じ部品を二度つなぐ」）
  - before: 「`scope` は要らない（書いても接続後の探索には使われない）。」
  - after: 「`scope` は要らない。接続後の `steps` と個体数は、プロジェクト側のモデル（`model` を持つファイル）の `scope` を使う。」
- **資料**（同節）: 「read ポートを読む部品の `invariant @X` は、他部品の書き込みも含めた接続後の全状態で検査される。」を追記する（例: 処理の部品の不変条件が、受付の取り下げで破れる）。
- **資料**（「transition の let」節）: 1 つの transition に `let` と 2 つの条件を改行で並べた例を追加する。
- **診断**: guard で `some x` を確認せずに `x.f` を数値比較に使ったとき、「`some x and` を前に置く」という修正案を診断に含める。
