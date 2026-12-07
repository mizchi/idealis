# 読者 C（DDD で要件を書く設計者）のレビュー

## 1. 課題ごとの迷いと決め方

**W1 loans**
- `giveBack(b)` は会員引数がない。チュートリアルは `borrower - (c -> m)` で会員を引数に取るため、そのまま使えない。チートシート「タブごとの保存版」の `pending - tab -> tab.pending` に倣い `loans - b -> b.loans` とした。
- `transfer` はチートシート「読み方の規則」の `++`（キーの行を置き換える）を採用。
- `B1.loans` のように enum の要素を join の左辺に置けるかは明記がなく推測。

**W2 retry**
- 「ちょうど1つの整数」を `one Int` と `one Nat` のどちらにするか。例は `one Nat` ばかりで `one Int` が一つもない。チートシートの型表に `Int` があるので `one Int` にした（推測）。
- 「増やした結果」はチートシート「`update` の先頭で `let nextRevision = revision + 1`」に倣い `let next` で書いた。
- `scope Int = 0..3, steps = 8` は `worker-retry.ideal` の `scope Int = 0..2, steps = 3` の形を参照。

**W3 jobs**
- 必要な公平性はチートシート「公平性」の `toggle`/`serve` の例をほぼそのまま当てはめ、`strong work(*) weak toggle` とした。`strong work`（引数なし）でも足りそうだが、J2 の実行で消化される解釈を避けるため `(*)` にした。
- `FinishesWeakOnly` は同じ例の説明（`weak serve` は toggle が起き続けると反例）から `violated` と予想。
- 引数のない `leads_to` は `transaction.ideal` の `leads_to RecoversWhenScheduled with { weak restart } {…} {…}` を参照。
- `online` の反転は `not online` が値として書けるか不明で、チートシートの `if { open } then false else true` を写した。

**W4 access**
- 取り消しで全グループから外す書き方に迷った。`withoutKeys(memberOf, u)` も候補だったが単一個体を渡せるか不明なので、W1 と同じ `memberOf - u -> u.memberOf` にした。
- 不変条件は `all u: User | u in revoked implies no u.memberOf` を考えたが、量化子の本体が「条件1つ」の範囲に `implies` が含まれるか読み切れず、`no revoked.memberOf`（集合と関係の join）にした。
- `TwoAdmins` は `#memberOf.Admin = 2`（右側からの join）も考えたが、右からの join の例がなく、利用者2人を列挙した。

## 2. 分かりにくかった点・不足

| 場所 | 内容 | 重大度 |
| --- | --- | --- |
| チートシート「多重度」 | `var x: one Int` が書けるか、`Int` と `Nat` の使い分けが書かれていない。例は `Nat` だけ | 中 |
| チートシート「読み方の規則」量化子 | 本体の「条件1つ」に `implies`・`or` が入るのか。`and` の例しかない | 高 |
| チートシート「集合と関係の演算」 | `l.holder` だけで、`r.X`（右からの join）、enum 要素や集合を左辺にした join の例がない | 中 |
| チートシート「公平性」 | `strong a` と `strong a(*)` の違いが、引数の一部が先に消化される場合どうなるか不明 | 中 |
| チュートリアル `giveBack` | 会員を引数に取る形しかなく、キーだけで行を消す定型（`r - k -> k.r` または `withoutKeys`）が本文にない | 中 |
| Bool | `not x` を値として代入できるか書かれていない | 低 |
| 性質の既定公平性 | `with` を省き `fairness` もないとき公平性なしと表にあるが、`with {}` と同じかの一文がほしい | 低 |

## 3. 変更提案

**資料1（量化子の範囲）** チートシート「条件と代入の区切り」
- before: 「量化子の本体は条件1つだけで、`all x: R | x in a, r in b` の `r in b` は量化子の外。」
- after: 「量化子の本体は条件1つだけ（`and`・`or`・`implies` で結んだ式は1つと数える）。`all u: User | u in revoked implies no u.memberOf` は全体が本体。カンマで区切った次の条件は量化子の外。」

**資料2（行の削除）** チュートリアル `giveBack` の後
- before: （なし）
- after: 「借り手を引数に取らずに返すなら `guard { some c.borrower } update { borrower = borrower - c -> c.borrower }`。キーの集合で消すなら `withoutKeys(borrower, c)`。」

**資料3（整数変数）** チートシート値の表
- before: 「整数、自然数、真偽値 | `Int`、`Nat`、`Bool`。」
- after: 「… `var attempts: one Int`、`var count: one Nat`、`var on: one Bool`。範囲外の値を保存すると `scope_exit`。」

**資料4（join の向き）** 「集合と関係の演算」
- before: 「`l.holder` join」
- after: 「`l.holder` は `l` の借り手、`holder.a` は `a` を借り手に持つ蔵書、`S.holder` は集合 `S` の借り手全体」

**診断1** 量化子の外に出たカンマ後の条件が量化変数を参照したら、「`r` は量化子の外。本体に含めるなら `and`」と位置付きで出す。

**構文1（Bool の反転）**
- before: `online = if { online } then false else true`
- after: `online = not online`（使えるなら明記、使えないなら診断で `if` 形を案内）
