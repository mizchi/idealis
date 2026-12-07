# レビュー B（writing4 r3）

## 1. 課題ごとの迷いと決め方

### V7 Refund
- `Amount`: チートシート「値を扱う」の `data Level = Int where { value >= 0, value <= 2 }` をそのまま使った。`Nat where { value <= 2 }` と同値と書かれているので、範囲が読み取りやすい方を選んだ。
- `Claim`: `payment-refined.ideal` の `data Request = {…} where { fee.value <= amount.value }` を写した。
- `submit`: `where` に反する構築は除かれず `Declarations` が `violated` になる（「`where` は値の型の定義域を決める」段落）ので、guard に `r.value <= p.value` を重ねて拒否した。
- `pay`: guard `some claim, refunded < claim.refund.value`。`some` を先に書く規則（「高々一つの値を読むときは…」）に従った。上限 2 を超えないので `scope_exit` も起きない。
- `amend`: 「1減らす・返金済みより少なくしない」を `claim.refund.value > refunded` にした。`Amount(claim.refund.value - 1)` と `paid: claim.paid` は「`guard { some slot }` の後なら…構築に使える」と `Hour(slot.end.value - 1)` を根拠にした。`refunded` は代入しないので保たれる。
- `close`: `refunded = claim.refund.value` で有効、`claim = none` と `refunded = 0`。
- 性質: `reachable` はレコードの等値比較（`some` 不要の段落）で書いた。

### V8 Handover
- `handover` の更新を `load - (t.owner -> t)` にするか `load - (Agent -> t)` にするか迷った。規則の「前の担当者の受け持ちから外れ」に合わせて前者にした。`sloppy` の後の状態では両者が異なりうるが、`a` 以外は前の担当者しかいないので結果は同じになると判断した（推測）。
- `transition` はチートシートの `MoveClearsSource`（`let source = before(item.place)`、`source.after(contents)`）をそのまま流用した。`KeepsOthers` は `prev.before(load)` を使った（`candidate.before(claimed)` の記述）。
- `Consistent` は量化子の入れ子と `iff` の例を使った。
- 判定: `SloppyMoves` は `take → sloppyHandover` で `violated`、`Consistent` も同じ2手で `violated`。

### V9 intake
- 全体を `two-stores` 例に倣った。ポートを宣言するファイルは `model` と `var` だけで、`scope` は省いた（「`scope` は要らない」）。
- `@OnlyFromInbox` は `accept → left_process → front_withdraw` で `violated` と判断した。読み取りのポートを他の部品が書き換えれば `violated` になりうる、という記述と合う。
- `ProcessedTwice` は2つの処理の部品が互いを知らないので、同じ仕事を両方が処理でき `reachable`（3手、`steps = 4` に収まる）。
- `system.ideal` で部品の状態を `front_seen` のように接続後の名前で読めることは、チートシートの段落を根拠にした。

## 2. 不明・不足だった点

| 課題 | 場所 | 迷った点 | 重さ |
| --- | --- | --- | --- |
| V7 | チートシート「値を扱う」 | `lone` レコードの1フィールドだけを変える書き方（`claim.refund = …` のような部分代入）があるかどうか書かれていない。全体を作り直したが、それで正しいかの確信がない | 中 |
| V7 | 同上 | `where` の中でカンマ区切りが使えるのは「フィールドの比較」の話か、`value` の比較にも当てはまるのか読み分けにくい | 低 |
| V8 | 「宣言に反する更新」 | `transition` の中で、`let` で束縛した lone の値が空のときに `prev.after(load)` が何になるか（空集合で、`t not in` が真になるのか）が明記されていない | 中 |
| V9 | 「同じ部品を二度つなぐ」 | 1段落に情報が詰め込まれていて、ポート宣言ファイル・本体・`component.json`・`project.json` のどこに何を書くかを分けて読むのに時間がかかった。最小例が `two-stores` の README にしかない | 高 |
| V9 | 同上 | `fragments` に `{ "path": …, "namespace": … }` と `{ "component": … }` の2形式が出てくるが、どちらを使えばよいかの違いが説明されていない | 中 |
| V9 | 同上 | 部品の `invariant` は部品の自分の変数と自分のポートしか読めないのか、他の部品の状態も読めるのかが書かれていない | 低 |

## 3. 変更の提案

**資料（チートシート「同じ部品を二度つなぐ」）**
- before: 1段落の長文。
- after: 「ファイルごとに書くもの」の表を置く。行は「ポート宣言: `model` 名と `var` のみ」「本体: `@` 付きの `var`・`init`・`behavior`・性質。`scope` は書かない」「`.component.json`: `interface`・`types`・`body`・`ports`（`read`/`write`）」「`model.project.json`: `fragments` に共有変数のファイル、型、`{ component, namespace, ports }`」。あわせて共有の集合を書く部品1つと読む部品2つの最小例を載せる。

**資料（チートシート「値を扱う」）**
- before: 「`guard { some slot }` の後なら、`lone` の `slot` のフィールドを単一の値として読み、構築に使える」
- after: 上の文に続けて「フィールドだけを代入する構文はない。1つのフィールドを変えるときは `slot = Slot { start: slot.start, end: Hour(slot.end.value - 1) }` のように全体を作り直す」と書く。

**資料（`transition` の `let`）**
- before: 「`some candidate` は候補が空の場合に含意の前提が成立するのを防ぐ」
- after: 続けて「束縛した値が空のとき、`candidate.after(r)` は空集合になり、`x not in …` は真になる」と書く。

**診断**
- `fragments` の要素に `component` と `path` の両方があるときや、どちらもないときに「`component`（部品）か `path`（ソース断片）のどちらか一つを書く」という診断を出す。
