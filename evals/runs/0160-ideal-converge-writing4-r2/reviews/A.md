# 読み手 A のレビュー（writing4 r2）

## 1. 課題ごとの迷いと決め方

### V7 返金
- `Amount` の土台: 「整数を包む」とあるので CHEATSHEET「値を扱う」の `data Level = Int where { value >= 0, value <= 2 }` に倣った。`Nat where { value <= 2 }` でも同じ値域だが、どちらが採点上「正しい」かは推測。
- `Claim` の制約は `payment-refined.ideal` の `where { fee.value <= amount.value }` をそのまま写した。
- guard/update:
  - submit: `no claim, r.value <= p.value`。「where に反する構築は除かれず Declarations が violated」（「値を扱う」）とあるので guard にも同じ比較を書いた。refunded は申請がない間は常に 0 なので触らない。
  - pay: `some claim, refunded < claim.refund.value` → `refunded + 1`。「高々一つの値を読むときは some を先に書く」に従った。
  - amend: `claim.refund.value > refunded` を guard にし、`Amount(claim.refund.value - 1)` で再構築（`Hour(slot.end.value - 1)` の例）。paid は `claim.paid` を引き継ぐ。
  - close: `refunded = claim.refund.value` → `claim = none`、`refunded = 0`。
- 性質: `reachable` はレコード等値 `claim = Claim { … }` で書いた。「lone のレコードとの等値比較には some は要らない」に依拠。

### V8 引き継ぎ
- handover の load 更新 `(load - t.owner -> t) + a -> t` は結合表（`->` が `-`/`+` より強い）から組んだ。`t.owner` が lone のまま `->` に使えるかは書いていない（guard に `some t.owner` があるので通ると推測）。
- transition は「transition の先頭で let」「`a.after(load)` と書ける」の段落を使い、`let prev = before(t.owner)` → `t not in prev.after(load)`。
- 判定: SloppyMoves は `take`→`sloppyHandover` の 2 手で violated。Consistent も同じ 2 手で violated（モデルに sloppy が含まれるため）。多重度違反は起きないので unknown にはならないと判断。

### V9 受付
- `two-stores` を雛形にした。interface は `model` + `var` のみ（「scope は要らない」）。ports は `{ "inbox": "inbox" }`。ポート名とプロジェクト変数名が同じでも衝突しないかは書かれておらず推測。
- `@OnlyFromInbox` は accept→left_process→withdraw の 3 手で violated と判断。ProcessedTwice は accept→left→right の 3 手で reachable（steps=4 は 4 状態 = 3 手で足りる、「scope steps が効く検査器」）。
- `some left_done & right_done` は `&`(4) が `some`(7) より強い表から。

## 2. 不明点

| 課題 | 場所 | 迷ったこと | 重大度 |
| --- | --- | --- | --- |
| V7 | CHEATSHEET「値を扱う」 | `Int where` と `Nat where` のどちらを選ぶべきか、`where` で `>= 0` を書かないと `Int` が負を含むかの説明がない | medium |
| V7 | 同上 | `where` 付き型の値を構築子 `Amount(x)` で作り範囲外になったとき、scope_exit か Declarations かが不明 | medium |
| V8 | 「join の向き」 | lone の値 `t.owner` を `->` の左に置いた集合式が guard なしでも型検査を通るか | low |
| V8 | transition の `let` | `let` の後の改行区切りが許されるかは表にあるが、`let` を複数書く例がない | low |
| V9 | 「同じ部品を二度つなぐ」 | ポート名と共有変数名が同じ場合（`"inbox": "inbox"`）の例がない | medium |
| V9 | 同上 | interface に `scope` を書かない例が実ファイルにない（two-stores は書いている） | low |
| V9 | 同上 | read ポートの部品の invariant が、他部品の書き込みで破れるときの判定（部品単体か接続後か） | medium |

## 3. 変更提案

- 資料: CHEATSHEET「値を扱う」
  - before: 「`Int` を土台にして `data Level = Int where { value >= 0, value <= 2 }` とも書けます。」
  - after: 「…とも書けます。`Nat` は 0 以上を含意するので `Nat where { value <= 2 }` と同じ値域です。構築子で範囲外の値を作る更新は `Declarations` の違反になります。」
- 資料: 「同じ部品を二度つなぐ」
  - before: 「プロジェクトの `ports` は `{ "receipt": "eastReceipt" }` のように…」
  - after: 「…書く。ポート名と共有変数名は同じでもよい（`{ "inbox": "inbox" }`）。」
- 資料: 同節に追記
  - after: 「読み取りポートの部品の性質は接続後の全体で検査する。別の部品の書き込みで破れれば `left_X` は `violated` になる。」
- 診断: `where` 制約に反する構築を guard なしで書いた場合、`Declarations` の反例に「どの `data` の `where` か」を示す。
  - before: `Declarations: violated`
  - after: `Declarations: violated (Claim.where: refund.value <= paid.value)`
- 構文: lone の値を `->` に使う前提を明示する例を追加
  - after: 「`load - t.owner -> t` は `t.owner` が空なら何も除かない」
