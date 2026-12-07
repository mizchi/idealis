# 読者 C（DDD で要件を書く設計者）のレビュー

## 1. 課題ごとの迷いと決め方

### V7 返金

- 型の制約: `data Amount = Nat where { value <= 2 }`、`data Claim = { … } where { refund.value <= paid.value }`。CHEATSHEET「値を扱う」と `payment-refined.ideal` をそのまま写した。`Nat` なので下限 0 は書かなかった。
- `submit`: 「申請がないときだけ」は guard `no claim`。「超える申請は受け付けない」も guard `r.value <= p.value` に置いた。型の `where` だけで弾けるかは資料に書かれておらず、`where` に反する値を構築した場合の扱い（`declaration_violation` か、ただの未生成か）が分からないので、guard を足した。
- `pay`: guard `some claim and refunded < claim.refund.value`、update `refunded + 1`。`some` を先に書く規則は CHEATSHEET「lone のレコードを数値比較に使うときは、存在を先に確認する」に従った。
- `amend`: 「返金済みの額より少なくできない」は `refund - 1 >= refunded`、つまり guard `claim.refund.value > refunded`。この guard から `refund >= 1` も出るので、`Amount(… - 1)` が負になることはない。update では `let current = claim` を経由して `Claim { paid: current.paid, refund: Amount(current.refund.value - 1) }` を組み立てた。guard の `some` によって lone を単一値として構築子に渡せるかは、`some at(log, 0)` と `let first` の段落から推測した。`payload` は渡せないという段落もあるので、ここがいちばん不安。`Amount(式)` に算術を渡せるかも推測。
- `close`: guard `refunded = claim.refund.value`、update `claim = none` と `refunded = 0`。`= none` は例題の grep で確認した。
- 性質: `WithinRefund` は文をそのまま式にした。2 つの reachable には `some claim and` を前に付けた。

### V8 引き継ぎ

- `owner: Ticket -> lone Agent`、`load: Agent -> set Ticket`。
- `handover`: guard `some t.owner, a not in t.owner`。update `owner ++ (t -> a)`、`load - (t.owner -> t) + (a -> t)`。右辺は操作前の状態を読む（チュートリアル「右辺はすべて操作前の状態を読み」）ので、`t.owner` は前の担当者になる。
- transition: `let prev = before(t.owner)` と `prev.after(load)` は CHEATSHEET の `FreshCandidateClaimsItsTicket` を写した。transition の本体に複数の条件を書いたときに and になるかは区切り表に載っていないので、`and` で 1 つの式にした。`KeepsOthers` の右辺は、`prev.before(load)` が書けるか分からなかったので `before(t.owner.load) - t` にした。
- 判定: `SloppyMoves` は violated。sloppy の 1 歩では前の担当者に t が残る。`Consistent` も violated。take の後に sloppyHandover すると、2 人の受け持ちに t が入る。`HandoverMoves` と `KeepsOthers` は、sloppy の後に到達した状態からの handover でも成り立つことを手で確かめた。
- 2 変数の量化 `all t: T, a: A |` が書けるかは資料にないので、入れ子の `all` にした。

### V9 受付

- 部品の形は `library-membership` と `two-stores` の例を写した。interface には `model` と `scope` を置いた。ポートは本体側で `@inbox` と書いた。受付箱の初期値は `system.ideal` に書いた（直接参照版の `activeMembers` と同じ置き方）。
- `write` ポートは読み取りも含むと判断した（`storage.ideal` は write ポートを guard で読んでいる）。
- 判定: `@OnlyFromInbox` は violated（accept → process → withdraw の 3 手、4 状態）。`ProcessedTwice` は reachable（accept → left → right）。どちらも steps 4 に収まる。
- `some left_done & right_done` は優先順位表（`&` は 4、`some` は 7）に頼った。`some (…)` は呼び出しとして読まれるのが怖かったので、括弧を外した。

## 2. 不明・不足

| 課題 | 場所                               | 迷った点                                                                                                                        | 重大度 |
| ---- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | ------ |
| V7   | CHEATSHEET「値を扱う」             | `where` に反する値を構築したときの判定（違反か、遷移が無効になるか）が書かれていない                                            | high   |
| V7   | 同上                               | guard で `some x` を確かめた lone レコードを構築子に渡せるか。`payload` は不可と明記されていて、lone 変数のほうは書かれていない | high   |
| V7   | 同上                               | `Amount(式)` に算術式を渡せるか。例は `Amount(1)` だけ                                                                          | medium |
| V8   | 区切り表                           | `transition` の本体に条件を並べたとき and になるか                                                                              | medium |
| V8   | 量化                               | `all a: A, b: B \|` の複数束縛が書けるか                                                                                        | low    |
| V8   | transition の let                  | `x.before(r)` が書けるか（`x.after(r)` だけ例がある）                                                                           | low    |
| V9   | CHEATSHEET「同じ部品を二度つなぐ」 | interface に `model` と `scope` が要るか、ポート変数の init をどこに書くか、`write` が読み取りを含むか。どれも例から推測した    | medium |
| V9   | 同上                               | プロジェクトの性質から `front_seen` のような接続後の名前を読めるか（`contract.ideal` の例だけが根拠）                           | medium |

## 3. 変更提案

**資料**（CHEATSHEET「値を扱う」）

- before: `data Amount = Nat where { value <= 1000 }` は支払額の上限を定義します。
- after: `data Amount = Nat where { value <= 1000 }` は支払額の上限を定義します。制約に反する値を作る更新は〈判定〉になります。受け付けない入力は guard で弾きます。`guard { some claim }` の後なら `Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }` と書けます。

**資料**（区切り表）

- before: `` `guard`、`init`、`fact`、`invariant`、`reachable`、`if { … }` の条件 ``
- after: `` `guard`、`init`、`fact`、`invariant`、`reachable`、`transition`、`if { … }` の条件 ``（`transition` が実際にそう読まれる場合）

**資料**（同じ部品を二度つなぐ）

- before: 共有変数は `ports` で接続し、`read` と `write` を指定する。
- after: 共有変数は `ports` で接続し、`read` と `write` を指定する。`write` は読み取りも含む。共有変数の宣言と `init` はプロジェクト側に書き、interface には型の宣言だけを置く。本体ではポートを `@inbox` と書き、プロジェクト側の性質は `front_seen` のように接続後の名前で読む。

**診断**

- before: lone を構築子に渡したときに `expected one Carrier` だけが出る。
- after: `expected one Carrier: guard に some を置くか let で束縛すると単一値として渡せます`（実際の規則に合わせた文言にする）。

**構文**

- before: `all t: Ticket | all a: Agent | …`
- after: `all t: Ticket, a: Agent | …` を受け付ける。受け付けないなら、その旨を量化の行に書く。
