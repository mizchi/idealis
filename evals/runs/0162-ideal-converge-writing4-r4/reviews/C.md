# 読み手 C のレビュー（writing4 r4）

## 1. 課題ごとの迷いと決め方

### V7 refund.ideal
- 型の制約: `data Amount = Nat where { value <= 2 }`、`data Claim = {…} where { refund.value <= paid.value }`。CHEATSHEET「値を扱う」と `payment-refined.ideal` をそのまま写した。
- 「受け付けない申請」は guard に同じ比較を書いた（`r.value <= p.value`）。根拠は CHEATSHEET「`where` は値の型の定義域を決める…受け付けない入力は guard に同じ比較を書いて拒否する」。書かないと `Declarations` が violated になると読めた。
- `pay`: guard `some claim, refunded < claim.refund.value`。「`lone` のレコードを数値比較に使うときは、存在を先に確認する」に従い `some` を先に置いた。
- `amend`: 「返金済みより少なくできない」を「減らした後 ≥ 返金済み」と読み、guard `claim.refund.value > refunded`。フィールドだけの更新は書けないので `Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }` と全体を作り直した（CHEATSHEET「フィールドだけを書き換える構文はない」）。
- `close`: 「払い終えた」を `refunded = claim.refund.value` とした。空にするのは `claim = none`。
- `submit` で `refunded` を 0 にするかは迷ったが、申請がない状態では常に 0（初期と close）なので更新しなかった。
- 性質は `request.amount = Amount(1)` の形を真似た。`lone` との等値に `some` は要らないと書かれている。

### V8 handover.ideal
- `owner: Ticket -> lone Agent`、`load: Agent -> set Ticket`。
- `handover` の `load` 更新は `load - t.owner -> t + a -> t`。結合の表（`->` が `+`/`-` より強い、`+`/`-` は左結合）で `(load - (t.owner -> t)) + (a -> t)` と読めると確認した。`t.owner` を `->` の左に置ける（集合）と判断したのは推測。
- 「いまの担当者でない」は `a not in t.owner`。
- transition は CHEATSHEET の `MoveClearsSource`（`let source = before(item.place)` と `source.after(contents)`）をそのまま使った。`HandoverKeepsOthers` は `prev.after(load) = prev.before(load) - t`。
- 判定: `SloppyMoves` は violated（take→sloppy の2手で前任者に残る）。`Consistent` は、モデルに `sloppyHandover` を含む以上 violated。誤りを再現する操作を含めた全体の不変条件である、と解釈した。ここは課題の意図を推測した。
- `scope steps = 4` を単独の行に書いた（enum だけのモデルなので可と明記あり）。

### V9 intake/
- ファイル構成は `offline-merge/two-stores` を写した。インターフェースは `model InboxComponent` と `var inbox: set Job` だけにした（scope は使われないと表にある）。
- worker は `"inbox": "read"`。front は `write`（読むこともできる）。
- `@withdraw` の guard は `j in @inbox`。`@seen` は残すので、再受付は `j not in @seen` で拒否できる。
- `@OnlyFromInbox { @done in @inbox }` は violated（受付→処理→取り下げ）。`ProcessedTwice { some left_done & right_done }` は reachable（2つの部品は互いの `@done` を見ないので、同じ仕事を両方が処理できる）。steps 4（3手）で足りる。
- `InboxWasAccepted { inbox in front_seen }`。部品の状態をシステム側で接続後の名前で読めることは、表の「プロジェクト側のモデル」行を根拠にした。

## 2. 分かりにくかった点

| 課題 | 場所 | 迷ったこと | 重大度 |
| --- | --- | --- | --- |
| V7 | CHEATSHEET「値を扱う」 | `claim.refund.value` のように `lone` レコードのフィールドを2段たどった値を guard・構築子で使えるか。例は1段（`slot.start`）だけ | medium |
| V7 | 同上 | `Amount(claim.refund.value - 1)` の結果が `where` を満たすことを guard で保証する必要があるか。範囲内の構築子の例しかない | low |
| V8 | 結合の表 | `t.owner -> t` のように集合を `->` の左に置いた差分の例がない。`memberOf - u -> Group` だけ | medium |
| V8 | 判定の語 | 「誤りを再現する操作」を含むモデルで invariant をどう読むか（全操作が対象か）の説明がない | medium |
| V9 | 部品の表 | インターフェースのモデルに型断片が要るか（`types` で足りるか）が書かれていない | low |
| V9 | 部品の表 | システム側の `init` で共有変数を初期化すれば部品側は書かなくてよいか。部品は「自分の変数の init」としか書いていない | medium |
| 全体 | CHEATSHEET | `steps` は SAT だけと書かれ、課題の「steps は 6」が判定に効くのか分からない | low |

## 3. 変更提案

- 資料（CHEATSHEET「値を扱う」）
  - before: `guard { some slot }` の後なら、`lone` の `slot` のフィールドを単一の値として読み、構築に使える
  - after: `guard { some slot }` の後なら、`lone` の `slot` のフィールドを単一の値として読み、構築に使える。入れ子も同じで、`Amount(claim.refund.value - 1)` のように書ける
- 資料（CHEATSHEET 部品の表「プロジェクト側のモデル」）
  - before: `model` の行、共有変数の宣言と `init`、…
  - after: `model` の行、共有変数の宣言と `init`（共有変数の初期値はここだけに書き、部品の本体には書かない）、…
- 資料（判定の語の後）
  - before: （なし）
  - after: `invariant` はモデルのすべての操作を通る到達状態で評価する。誤りを再現する操作を同じモデルに置くと、その操作が壊す不変条件は `violated` になる
- 診断
  - before: 構築子が `where` の外の値を作ると `Declarations` が violated
  - after: 同じ診断に、どの `where` 条件が破れたかと構築した式の位置を含める
- 構文
  - before: `claim = Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }`
  - after: `claim = claim with { refund: Amount(claim.refund.value - 1) }`（フィールドの部分更新）
