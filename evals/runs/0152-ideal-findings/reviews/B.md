# 読み手 B のレビュー（0152）

## 1. 課題ごとの迷いと決め方

**W1 loans**
- 借り手を持たない返却: チュートリアルの `giveBack(c, m)` は会員を引数に取るが、課題は `giveBack(b)` だけ。CHEATSHEET「join の向き」の「キー `u` の行をすべて消すには `memberOf - u -> Group`」を貸出に読み替えて `loans - b -> Member` にした。
- 借り手の置き換え: 「キーの値を置き換えるには `++` を使う」（読み方の規則）から `loans ++ b -> m`。`->` が `++` より強いので括弧なし。
- `OneBorrower` は `lone` 宣言と同じ内容になる。宣言に反する更新は `Declarations` 側に出て、この問いは `unknown` になるとあるので、guard で違反を作らないことを優先した。式は `all b: Book | lone b.loans`。
- `SameMemberBoth` は量化子の本体を `and` でつないだ（「量化子の本体は次のカンマまで」）。

**W2 retry**
- 増やした後の値で分岐: CHEATSHEET の `let next = attempts + 1` / `phase = if { next = 3 } ...` の例がほぼそのまま使えた。
- `Int` と `Nat`: 課題が「整数」なので `one Int`。`scope Int = 0..3, steps = 8` を1つの `scope` 文に書いた（`scope Int = 0..2, steps = 3` の例から）。
- `let` の途中値が範囲外になったときに `scope_exit` になるかは書かれていない。今回は `next` が最大 3 なので、問題にならないと判断した（推測）。

**W3 jobs**
- `Finishes`: 「公平性の選び方」の (2) と (4) に従った。`toggle` が `work` を無効にできるので `strong work(*)`、`online` を戻す `toggle` には `weak toggle`。`J1` の実行が必要なので (3) から `(*)` を付けた。ただし `J2` は一度 `done` に入ると再投入できないので、`strong work` でも足りる可能性がある。「必要な」をどこまで最小にすべきかは推測。
- `FinishesWithoutFairness`: `with {}`。モデルに `fairness` は書いていない。
- `FinishesWeakOnly`: `toggle`/`serve` の例（「`toggle` だけが起き続ける実行が反例になり、`violated`」）と同じ形なので `violated` と考えた。
- 反転は「`not` は値には書けない。反転は `online = if { online } then false else true`」に従った。

**W4 access**
- 「join の向き」の段落が、この課題の `memberOf` と `revoked` をそのまま例にしている。`no revoked.memberOf` と `memberOf - u -> Group` はそこから取った。
- `TwoAdmins` は `#memberOf.Admin = 2`。結合の強さの表の「`#a.b` は `#(a.b)`」と、「`#A = 2` のような要素数の比較に `scope Int` は要らない」に頼った。

## 2. 分かりにくかった点・欠けていた点

| 場所 | 迷ったこと | 重さ |
| --- | --- | --- |
| CHEATSHEET「公平性」(3) | 「引数ごとに起きてほしいなら `a(*)`」だけでは、`a` で足りるのか `a(*)` が要るのか判断できない。`a(*)` が `a` より強い仮定なのかも書かれていない | 中 |
| CHEATSHEET 159行と394行 | 159行は `scope steps` を通常の書き方として説明している。394行は「従来の `scope steps = N` も読める」で、非推奨のようにも読める | 中 |
| CHEATSHEET「宣言に反する更新」 | `lone` 宣言と同じ内容の `invariant` を書く意味が説明されていない。違反は `Declarations` に出て、invariant 自体は `violated` にならないと読める | 中 |
| CHEATSHEET 466行 `let` | `let` で束縛した途中値が `scope Int` を外れたとき、`scope_exit` になるのか、代入先だけを検査するのかが分からない | 低 |
| チュートリアル | `one Int` / `one Bool` / `one` enum の `var` と `init { x = 0 }` の例がない。CHEATSHEET と examples を探す必要があった | 低 |
| CHEATSHEET 68行 | `sig` には `scope` が要るとあるが、`enum` には不要だと明記されていない | 低 |
| 「`scope steps` が効く検査器」 | `leads_to` を検査する rprob に `steps` が効かないなら、W3 の `scope steps = 6` が何に効くのか分からない | 低 |

## 3. 変更の提案

**資料1（公平性の (3)）**
- before: 「(3) 引数ごとに起きてほしいなら `a(*)`。`a` だけだと、ほかの引数の組で起き続ければ足りる。」
- after: 「(3) 後件が特定の引数の組（例: `work(J1)`）の実行を必要とし、ほかの引数の組が有効であり続け得るなら `a(*)`。`weak a(*)` は `weak a` を含む強い仮定なので、迷ったら `a(*)` を選ぶ。」

**資料2（steps の位置付け）**
- before: 「従来の `scope steps = N` も SAT の設定として読める。」
- after: 「`scope steps = N` は SAT のトレース長の既定値で、`--sat-steps` が上書きする。非推奨ではない。」

**資料3（引数のない返却）**
- 「join の向き」の後に1行足す: 「借り手を知らずに本 `b` を返すには `loans - b -> Member`。」

**診断1（宣言と同じ不変条件）**
- before: `invariant OneBorrower { all b: Book | lone b.loans }` には何も出ない。
- after: info「この条件は `var loans: Book -> lone Member` の宣言で常に成り立つ。違反は `Declarations` で報告される。」

**診断2（let の範囲外）**
- after: `let next = attempts + 1` が `scope Int` を外れたとき、診断 `scope_exit` で `let` の位置を指す。どちらの挙動かを文書にも書く。

**構文1（Bool の反転）**
- before: `online = if { online } then false else true`
- after: `online = not online`（値の位置で `not` を Bool 式として許す）
