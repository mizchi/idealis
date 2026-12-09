# 読み手 A のレビュー（0157）

## 1. 課題ごとの迷いと決め方

### V7 refund

- `data Amount = Nat where { value <= 2 }`、`Claim` の `where { refund.value <= paid.value }` は CHEATSHEET「値を扱う」と `payment-refined.ideal` の写し。`Nat` で 0 以上を表した。
- **submit**: guard `no claim, r.value <= p.value`。型の制約に反する `Claim { … }` を作ったとき何が起きるか（guard 無効扱いか、`declaration_violation` か、`scope_exit` か）が資料にない。決まり「受け付けない」を guard に明示して回避した（推測）。
- **pay**: guard `some claim and refunded < claim.refund.value`、update `refunded = refunded + 1`。`lone` レコードは「存在を先に確認する」（値を扱う）に従った。
- **amend**: 「返金済みより少なくできない」を `claim.refund.value > refunded` に変換。新しい返金額を `Amount(claim.refund.value - 1)` と書きたかったが、構築子の引数に式を渡す例がなく、値の `if` で `Amount(2)→Amount(1)、それ以外→Amount(0)` と列挙した（推測による回避）。
- **close**: guard `refunded = claim.refund.value`、update `claim = none`、`refunded = 0`。`lone` レコードへ `none` を代入する例はなく、集合変数の `sent = none`（outbox）から類推。
- 性質は `some claim and claim.paid = Amount(2) …`。等値比較は payment の `Submitted` に倣った。

### V8 handover

- handover の update は `(load - t.owner -> t) + a -> t`。結合表（`->` が `+`/`-` より強い、左結合）で括弧を決めた。
- `HandoverMoves` は前の担当者を前状態で読み、後状態の `load` と結合する必要がある。CHEATSHEET「性質の選び方」の `let candidate = before(…)` と `candidate.after(claimed)` をそのまま使った。`a` は引数なので `after(a.load)`。
- `HandoverKeepsOthers` は `prev.after(load) = before(t.owner.load) - t`。
- `transition` 本体で条件をカンマ区切りにできるかは「条件と代入の区切り」の表に `transition` がないため不明。`and` でつないだ。
- 量化子 `all t: Ticket, a: Agent` の書き方がないので入れ子にし、`iff` の両辺を括弧で囲った（`iff` は最弱、並べられない）。
- 判定: `SloppyMoves` は violated（take → sloppyHandover の 2 手）。`Consistent` も sloppyHandover が同じモデルにあるので violated。宣言（`lone`/`set`）には反しないので `unknown` にはならないと判断。

### V9 intake

- 形式は `offline-merge/two-stores` の写し。interface は `model InboxComponent` と `var inbox: set Job`、本体は `@inbox` で参照、component.json は `interface/types/body/ports`。`contract` は「記述できる」とあるので省いた（任意かは推測）。
- interface ファイルに `scope` を書くべきか不明。例に倣い `scope steps = 4` を置いた。
- 受付箱の初期値は system 側の `init { no inbox }`。部品側の `init` は自分の変数だけ。
- withdraw は「受付箱にある仕事」なので guard `j in @inbox`。
- 判定: `left_OnlyFromInbox`/`right_OnlyFromInbox` は violated（accept → process → withdraw の 3 手）。`ProcessedTwice` は reachable（accept → left → right の 3 手、steps 4 で足りる）。`some left_done & right_done` は `&`（強さ 4）が `some`（7）より強いので括弧不要。

## 2. 不明・不足点

| 課題 | 場所                     | 迷ったこと                                                                                           | 重さ   |
| ---- | ------------------------ | ---------------------------------------------------------------------------------------------------- | ------ |
| V7   | CHEATSHEET「値を扱う」   | `where` に反する値を構築・代入したときの判定（guard 偽か、Declarations か、scope_exit か）がない     | high   |
| V7   | 同上                     | `Amount(式)` のように構築子へ算術式を渡せるか。例はリテラルだけ                                      | medium |
| V7   | 同上                     | `lone` レコード変数を空にする書き方（`claim = none`）の例がない                                      | medium |
| V7   | 同上                     | `some claim` を guard に置けば update で `claim.paid` を単一値として読めるか。列の `at` の例しかない | low    |
| V8   | 「条件と代入の区切り」   | `transition` 本体が複数条件をカンマ・改行で並べられるか表にない                                      | medium |
| V8   | 「宣言と式」             | 複数変数の量化 `all t: T, a: A` の可否                                                               | low    |
| V9   | 「同じ部品を二度つなぐ」 | interface ファイルの `scope`・`model` 名の要否、`contract` の任意性                                  | medium |
| V9   | 同上                     | 部品の性質の接続後の名前（`left_OnlyFromInbox`）が README の例にしかない                             | low    |

## 3. 変更提案

**資料**（CHEATSHEET「値を扱う」）

- before: `data Amount = Nat where { value <= 1000 }` は支払額の上限を定義します。
- after: `data Amount = Nat where { value <= 1000 }` は支払額の上限を定義します。制約に反する値を作る更新は〈判定と診断名〉になります。受け付けない入力は guard で拒否してください。

**資料**（同節）

- before: `data Amount = Nat` は `Amount(1)` で構築し、…
- after: `data Amount = Nat` は `Amount(1)` や `Amount(claim.refund.value - 1)` で構築し、… 値を空にするには `var request: lone Request` に `request = none` と書きます。

**資料**（「条件と代入の区切り」の表）

- before: `guard`、`init`、`fact`、`invariant`、`reachable`、`if { … }` の条件
- after: `guard`、`init`、`fact`、`invariant`、`reachable`、`transition`、`if { … }` の条件（`transition` で `let` を使う場合は `let` の後に条件を並べる）

**資料**（「同じ部品を二度つなぐ」）

- before: 部品の `.component.json` に型断片、ポートを宣言するモデル、本体、読み書きを指定し、…
- after: 部品の `.component.json` に型断片、ポートを宣言するモデル（`model` 名と `var` だけ。`init` は書かない）、本体、読み書きを指定し、… `contract` は省略できる。部品の性質 `@P` は名前空間 `ns` で `ns_P` になる。

**診断**

- before: （`where` 違反の構築で何が出るか不明）
- after: `where` 違反の値を作る更新に `data_constraint_violation` を付け、どの `data` の制約かを位置付きで示す。

**構文**

- before: `all t: Ticket | all a: Agent | …`
- after: `all t: Ticket, a: Agent | …` を許す（Alloy 利用者が最初に書く形）。既に許すならチートシートの「量化と論理」に1例足す。
