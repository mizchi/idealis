# 読み手 C（DDD で要件を書く設計者）のレビュー

## 1. 課題ごとの迷いと決め方

### V7 返金
- `Amount` を `Nat where { value <= 2 }` にした。下限 0 は `Nat` に任せた。`Int where { value >= 0, value <= 2 }` とどちらが「型の制約として書く」に合うか迷った（CHEATSHEET「値を扱う」と payment-refined.ideal に倣った）。
- `Claim` の `where { refund.value <= paid.value }` に加えて、`submit` の guard にも `r.value <= p.value` を書いた。CHEATSHEET「`where` は値の型の定義域を決める…受け付けない入力は guard に同じ比較を書いて拒否する」に従った。
- `pay`: guard `some claim, refunded < claim.refund.value`、update `refunded + 1`。`some` を先に書く規則（「高々一つの値を読むときは、`some` を先に書く」）に従った。
- `amend`: 「返金済みより少なくできない」を、減らした後の値が `refunded` 以上になること、つまり `claim.refund.value > refunded` に置き換えた。構築は `Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }`。`guard { some slot }` の後なら構築に使えるという記述と、`Hour(slot.end.value - 1)` の例を頼りにした。
- `close`: guard `refunded = claim.refund.value`、update で `claim = none` と `refunded = 0`。
- `submit` で `refunded` を 0 に戻すかで迷った。申請がない状態では常に 0 なので、戻さなかった。
- 到達条件では、`Amount(2)` を構築して等値で比べた（payment.ideal の `Submitted` に倣った）。

### V8 引き継ぎ
- `owner: Ticket -> lone Agent`、`load: Agent -> set Ticket`。`handover` の更新は `(load - (t.owner -> t)) + (a -> t)`。結合の強さは表で確かめたうえで、括弧を付けた。
- transition で前の担当者を指すため `let prev = before(t.owner)` と `prev.after(load)` を使った。CHEATSHEET の `candidate.after(claimed)` の例に倣った。`a` の受け持ちは `after(a.load)` にした。引数を `after(...)` の中に置いてよいかは、`before(reader.observed)` の例から推測した。
- 判定は `SloppyMoves`=violated（take→sloppy の2手）、`Consistent`=violated（同じ経路の後の状態）とした。`sloppyHandover` もモデルの操作なので探索に入ると判断した。
- `iff` を量化子の本体に置けるかが書かれていない（「`and`・`or`・`implies` を含められる」とだけある）。そのため本体を括弧で囲んだ。

### V9 受付と処理
- library-membership 例（`eligibility-interface.ideal`、`library.component.json`、`direct.project.json`）を写した。ポートは interface に `@` なしで宣言し、本体では `@inbox` と書く。
- interface に `scope` を書くかで迷った。CHEATSHEET に「`scope` は要らない」とあるので省いたが、例には書いてある。
- 判定は `left_OnlyFromInbox`=violated（accept→left_process→withdraw の3手）、`ProcessedTwice`=reachable（3手）とした。`steps = 4` は4状態で3手まで届くので、SAT でも収まると判断した。
- 部品の `init`（`no @seen`）は本体に書き、共有変数の `init` は system に書いた（CHEATSHEET「共有変数の宣言と `init` はプロジェクト側」）。

## 2. 不明点

| 課題 | 場所 | 困ったこと | 重さ |
|---|---|---|---|
| V7 | CHEATSHEET 値を扱う | 「0 から 2 の整数」の型を `Nat` に頼るのか、`Int` に `value >= 0` を書くのか。`where` で使える比較の形の一覧がない | 中 |
| V7 | 値を扱う | `lone` レコードの等値比較（`claim.paid = Amount(2)`）の前に `some` が要るか。数値比較についてだけ書かれている | 低 |
| V8 | 条件と代入の区切り | 量化子の本体に `iff` を置けるか | 中 |
| V8 | transition の let | 束縛した集合を `after(...)` と join する形（`prev.after(load)`）を、引数・関係の両方について一般に使えるか | 中 |
| V9 | 同じ部品を二度つなぐ | interface に `scope` は要らないとあるが、例にはある。どちらでも通るのかが書かれていない | 低 |
| V9 | 同上 | `ports` の左が部品のポート名、右が共有変数名であることを、文で明記していない（例から推測した） | 中 |
| 全般 | 判定 | 期待判定をモデルに書く場所がない（コメントで代用した） | 低 |

## 3. 変更提案

**資料**（CHEATSHEET 条件と代入の区切り）
- before: 「量化子の本体は次のカンマまでの条件1つで、`and`・`or`・`implies` を含められる」
- after: 「…`and`・`or`・`implies`・`iff` を含められる（`all t: T | all a: A | (a in t.owner iff t in a.load)`）」

**資料**（同じ部品を二度つなぐ）
- before: 「共有変数は `ports` で接続し、`read` と `write` を指定する。」
- after: 「プロジェクトの `ports` は `{ "部品のポート名": "共有変数名" }`。部品の `.component.json` の `ports` は `{ "ポート名": "read" | "write" }`。」

**資料**（値を扱う）
- before: 「`data Amount = Nat where { value <= 1000 }` は支払額の上限を定義します。」
- after: 上の文に続けて「下限は `Nat` が 0 を保証する。0 から 2 の範囲を `Int` で書くなら `data Amount = Int where { value >= 0, value <= 2 }`。」

**資料**（transition の let）
- 2状態をまたぐ例として、次を追加する: `let prev = before(t.owner)` / `prev.after(load) = prev.before(load) - t`（前の担当者の受け持ちから1件だけ抜けた）

**診断**
- 部品の interface で `scope` を書いた場合と書かない場合で結果が変わるなら、不要な `scope` を警告する。
- before: 黙って受理
- after: `warning: scope in an interface fragment is ignored`

**構文**
- 期待判定をソースに書けるようにする。
- before: `// 期待: violated`
- after: `invariant Consistent expect violated { … }`。`--expect` と同じ判定語を使う。
