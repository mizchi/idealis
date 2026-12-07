# 読み手 B のレビュー（0157 三課題）

## 1. 課題ごとの迷いと決め方

### V7 返金

- 型: `data Amount = Nat where { value <= 2 }`、`data Claim = {…} where { refund.value <= paid.value }`。チートシート「値を扱う」と `payment-refined.ideal` をそのまま写した。
- `submit`: 決まり「申請がないとき」「返金額が支払額を超えない」を guard `no claim and r.value <= p.value` にした。引数が `Claim` でなく `p`, `r` なので、型の `where` に反する値を構築したときどうなるか（拒否か `declaration_violation` か）が資料から読めず、guard にも同じ比較を書いた（推測）。
- `pay`: guard `some claim and refunded < claim.refund.value`、update `refunded = refunded + 1`。`lone` を数値比較する前に `some` を書く規則（「lone のレコードを数値比較に使うときは、存在を先に確認する」）に従った。
- `amend`: 「返金済みより少なくできない」を `refunded < claim.refund.value`（減らした後 `>= refunded`）にした。更新は `let next = claim.refund.value - 1` と `Claim { paid: claim.paid, refund: Amount(next) }`。`restart-budget.ideal` の `Checkpoint { pending: saved.pending, retries: saved.retries - 1 }` が根拠。`Amount(式)` と式を渡せるかは資料に例がなく推測。
- `close`: guard `refunded = claim.refund.value`、`claim = none` と `refunded = 0`。`none` で `lone` を空にするのは examples（`outbox/delivery.ideal` の `sent = none`）から。
- 性質の判定は課題指定どおり。`AmendedAfterPay` は submit(2,2)→pay→amend でも submit(2,1)→pay でも到達する。

### V8 担当の引き継ぎ

- `owner: Ticket -> lone Agent`、`load: Agent -> set Ticket`。
- `handover` の update は `load = load - t.owner -> t + a -> t`。結合の強さの表（`->` が 3、`+ -` が 5、左結合）で `(load - (t.owner -> t)) + (a -> t)` と読めることを確認した。`owner` は `++` で置き換え（「キーの値を置き換えるには `++`」）。
- `transition` の本体はチートシート「前状態で読んだ値を後状態のキーに使う」の `let candidate = before(…)` と `candidate.after(claimed)` を写した。`HandoverKeepsOthers` は `prev.after(load) = prev.load - t`。印なしの名前は操作前の値、という記述に頼った。`prev.before(load)` と書けるかは不明なので避けた。
- 区切りの表に `transition` の本体が載っていないため、複数条件は `and` でつないだ。
- `Consistent` は `all t: Ticket | t.owner = load.t`。`iff` と二重量化を避け、join の向きの説明（`memberOf.Admin`）から逆向き join で同値を表した。
- 判定: `SloppyMoves` は violated（take(T1,A1)→sloppyHandover(T1,A2) で A1 に T1 が残る）。`Consistent` も同じ 2 手で violated。`handover` だけなら保たれる。

### V9 受付と処理

- `library-membership` と `two-stores` を手本にした。interface に `model` と `scope` 行を置くのも例の写し。`model InboxPort` という名前は任意で、要るのかどうか資料に説明がない。
- `front` は `ports: write`、`worker` は `read`。「書き込みの割り当ては共有変数ごとに一つ」なので書くのは front だけ。
- `@withdraw` の guard は `j in @inbox`。`@seen` は残す。
- interface の `inbox` と system の `inbox` が同じ名前になる。課題がそう指定しているが、衝突しないかは資料から判断できなかった。
- 判定: `@OnlyFromInbox` は violated（accept J1→left_process J1→withdraw J1、3 手で steps 4 に収まる）。`ProcessedTwice` は reachable（left と right が互いを見ないので同じ J1 を処理できる）。`InboxWasAccepted` は holds（受付箱に入るのは accept だけで、seen は減らない）。

## 2. 不明・不足だった点

| 課題 | 場所                   | 迷った点                                                                                        | 重さ                                                                 |
| ---- | ---------------------- | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| V7   | CHEATSHEET「値を扱う」 | 引数から `where` に反するレコードを構築したときの挙動（構築不能か、宣言違反か）が書かれていない | high                                                                 |
| V7   | 同上                   | `Amount(式)` のように構築子に算術式を渡せるかの例がない                                         | medium                                                               |
| V7   | 宣言と式               | `lone` 変数を空にする書き方（`x = none`）が表にない。examples の検索で見つけた                  | medium                                                               |
| V8   | 条件と代入の区切り     | `transition` の本体が表にない。複数条件を並べられるか不明                                       | medium                                                               |
| V8   | transition の let      | `prev.before(load)` を書けるか、印なしの `prev.load` が前状態か、の対称な説明がない             | low                                                                  |
| V8   | 量化と論理             | `all t: T, a: A                                                                                 | ` の複数束縛が書けるか不明。カンマが条件の区切りと衝突しそうで避けた | medium |
| V9   | 同じ部品を二度つなぐ   | interface ファイルに `model` 名と `scope` が必要か、その scope が何に効くかがない               | medium                                                               |
| V9   | 同上                   | interface の変数名と system の変数名が同じでよいか                                              | low                                                                  |
| 全体 | 性質の判定             | 期待判定をモデル内に書く構文がなく、コメントで済ませた（`claim` は specification 側）           | low                                                                  |

## 3. 変更の提案

**資料**（CHEATSHEET「値を扱う」）

- before: 「`data Amount = Nat where { value <= 1000 }` は支払額の上限を定義します。」
- after: 「…を定義します。`where` に反する値を構築する更新は（拒否される／`declaration_violation` になる）。引数を別々に受けるときは guard に同じ比較を書きます。構築子には `Amount(claim.refund.value - 1)` のように式も渡せます。」

**資料**（宣言と式の表）

- before: 行なし
- after: 「| 高々1つの値を空にする | `update { claim = none }` |」

**資料**（条件と代入の区切りの表）

- before: 「`guard`、`init`、`fact`、`invariant`、`reachable`、`if { … }` の条件」
- after: 「`guard`、`init`、`fact`、`invariant`、`reachable`、`transition`（`let` の後）、`if { … }` の条件」

**資料**（量化と論理の行）

- before: 「`all l: Lock \| 条件`」
- after: 「`all l: Lock \| 条件`。2変数は `all t: Ticket \| all a: Agent \| 条件`（または対応する書き方）」

**資料**（同じ部品を二度つなぐ）

- before: 「部品の `.component.json` に型断片、ポートを宣言するモデル、本体、読み書きを指定し」
- after: 「…指定する。ポートを宣言するモデルは `model 名前`、`var ポート名: 型`、`scope` だけを持ち、名前は接続後のモデルに現れない。ポート名と接続先の変数名は同じでもよい。」

**診断**

- `where` 違反の構築に対し、構築位置を指す診断名を固定して資料に載せる（例: `refinement_violation at Claim { … }`）。

**構文**

- 性質に期待判定を添える `invariant Consistent expect violated { … }` を提案する。今はコメントしか置けず、書いた人の判断が検査器に渡らない。
