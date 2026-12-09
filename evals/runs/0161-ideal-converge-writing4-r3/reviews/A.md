# レビュー A（writing4 r3）

## 1. 課題ごとの迷いと判断

### V7 Refund
- 型: `data Amount = Int where { value >= 0, value <= 2 }`。CHEATSHEET「値を扱う」の `data Level = Int where { value >= 0, value <= 2 }` をそのまま使った。`Claim` は `payment-refined.ideal` の `data Request = {…} where { fee.value <= amount.value }` に倣った。
- `submit`: guard `no claim, r.value <= p.value`。`where` は引数の定義域しか絞らず、別引数から構築した違反は `Declarations` が `violated` になる（「`where` は値の型の定義域を決める」段落）ので guard に同じ比較を書いた。
- `pay`: guard `some claim, refunded < claim.refund.value`、update `refunded = refunded + 1`。「高々一つの値を読むときは `some` を先に」に従った。
- `amend`: 「返金済みより少なくできない」を `claim.refund.value > refunded`（減らした後 `>= refunded`）にした。`Amount(claim.refund.value - 1)` は「構築子には式も渡せる（`Hour(slot.end.value - 1)`）」が根拠。`paid` は `claim.paid` を写す。
- `close`: guard `refunded = claim.refund.value`、update `claim = none` と `refunded = 0`。
- 性質: `reachable` のレコード等値は「`lone` のレコードとの等値比較には `some` は要らない」に依拠。`WithinRefund` は holds、2つの reachable は `submit(2,2)→pay→pay`、`submit(2,2)→pay→amend` で到達すると見た。

### V8 Handover
- `owner: Ticket -> lone Agent`、`load: Agent -> set Ticket`。
- `handover` の update `load = load - t.owner -> t + a -> t` は結合表（`->` が `+`/`-` より強く、`+`/`-` は左結合）から `(load - (t.owner -> t)) + (a -> t)` と読めると判断。guard の「いまの担当者でない」は `a not in t.owner`。
- transition は CHEATSHEET の `MoveClearsSource`（`let source = before(item.place)` → `source.after(contents)`）をそのまま流用。`HandoverKeepsOthers` は `prev.after(load) = prev.before(load) - t`。
- 判定: `SloppyMoves` は `take(T1,A1)→sloppyHandover(T1,A2)` で前担当の受け持ちに残るので violated。`Consistent` も同じ2手で A1 の受け持ちに T1 が残り violated。`invariant` は全操作の到達状態で評価されるため、`sloppyHandover` を含むモデルでは成り立たないと判断した。
- `iff` の書き方は「量化と論理」の `g in u.memberOf iff u in g.members` を真似た。`scope steps = 4` は「`enum` だけのモデルでは単独の行に書ける」に依拠。

### V9 Intake
- ポート宣言は「`model` の行と `var` が要る」に従い `model InboxPort` + `var inbox: set Job`。`scope` は書かなかった（使われない）。
- `withdraw` は `@inbox` を読む。「`write` のポートは読むこともできる」に依拠。`@seen` は残すので再受付は `j not in @seen` で拒否される。
- `@OnlyFromInbox` は `@done in @inbox`。判定は violated（`front_accept(J1)→left_process(J1)→front_withdraw(J1)`）。「読み取りのポートの値をほかの部品が書き換えれば… `violated` になりうる」と一致。
- `ProcessedTwice` は `some left_done & right_done`。`&` が `some` より強いことは結合表から。accept→left→right の3手（4状態）で reachable。`steps = 4` に収まる。
- `contract` は「省ける」ので書かなかった。

## 2. 不明瞭・不足だった点

| 課題 | 箇所 | 迷った点 | 重大度 |
| --- | --- | --- | --- |
| V9 | CHEATSHEET「同じ部品を二度つなぐ」 | ポート宣言ファイルが `Job` を参照するとき、型断片をどう見せるか（`.component.json` の `types` で足りるか）が明記されていない。例から推測 | medium |
| V9 | 同上 | 1段落にポート・init・scope・性質・contract が詰め込まれ、必要なファイル一覧を拾いにくい | medium |
| V7 | 「値を扱う」 | `where` の複数比較で `Int` 版に `value >= 0` を付けるか `Nat` を使うか、どちらが推奨か不明（同値とは書いてある） | low |
| V7 | 同上 | 構築子 `Amount(x - 1)` の `x - 1` が範囲外のとき guard で防ぐべきことは書かれているが、`lone` レコードのフィールドを読む構築の完全な例が無い | low |
| V8 | 「宣言と式」 | `invariant` が `transition ... on` と違い全操作の状態を見ることは自明扱い。誤り再現用の操作を含めた場合の判定への影響に一言欲しい | low |
| V8 | 結合表 | `load - x -> t + a -> t` のような混在式の具体例が無い | low |

## 3. 変更提案

**資料** CHEATSHEET「同じ部品を二度つなぐ」に最小構成の列挙を追加。
- before: （段落のみ）
- after: 「最小構成: `types.ideal`（共有の型）、`port.ideal`（`model P` と `var x: set T`。`T` は `.component.json` の `types` から読む）、`body.ideal`（`@` 付きの本体）、`body.component.json`（`interface`・`types`・`body`・`ports`）、プロジェクト側 `.ideal`（共有変数・`init`・性質・`scope`）、`model.project.json`」

**資料** 結合表の `-` 行に例を追加。
- before: `a - b + c` は `(a - b) + c`
- after: `a - b + c` は `(a - b) + c`。`r - k -> v + k2 -> v2` は `(r - (k -> v)) + (k2 -> v2)`

**資料** 「性質の選び方」に注記。
- before: `初期状態を含む、到達可能なすべての状態で成立するか`
- after: `初期状態を含む、到達可能なすべての状態で成立するか（どの操作で到達した状態も含む。特定の操作だけを見るなら transition … on）`

**診断** 部品の `invariant` が他部品の書き込みで破れたとき、違反を起こした操作の名前空間（例 `front_withdraw`）を診断に出すと、部品単体の誤りと接続の誤りを区別しやすい。
