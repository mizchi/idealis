# 読者 C（DDD で要件を書く設計者）のレビュー

## 1. 課題ごとの迷いと決め方

**W1 loans**
- `giveBack` で行を消す式。チートシート「join の向き」の「キー `u` の行をすべて消すには `memberOf - u -> Group`」をそのまま使い `loans - b -> Member` とした。
- `transfer` の置換。「読み方の規則」の「キーの値を置き換えるには `++` を使う」から `loans ++ b -> m`。`+` だと `lone` 違反になる説明もあり、迷わなかった。
- `SameMemberBoth` は `some m: Member | m in B1.loans and m in B2.loans`。「量化子の本体は次のカンマまで」の規則を読んで、カンマではなく `and` にした。
- `OneBorrower` は宣言の `lone` と重複するが、`all b: Book | lone b.loans` と明示した。宣言違反は探索停止になるので、この invariant は実質常に holds になる、という理解で良いのかは推測。

**W2 retry**
- 増やした後の値で分岐する点。「一つの操作内で更新値を選ぶ」の `let next = attempts + 1` / `phase = if { next = 3 } then Failed else Trying` の例がほぼ答えだった。
- `fail` に `attempts < 3` のガードを足すかで迷ったが、仕様にないので足さなかった。`Trying` で attempts が 3 になる経路はないと手で確かめた（推測ではなく手計算）。
- `scope Int = 0..3, steps = 8` は SmallJournal の `scope Int = 0..2, steps = 3` に倣った。

**W3 jobs**
- 「必要な公平性」。チートシート「公平性」の選び方 (1)〜(4) と `toggle`/`serve` の例に従い、`with { strong work(*) weak toggle }`。`strong work` と `strong work(*)` のどちらで足りるかは、J2 の work が高々1回なので両方 holds と考えたが、規則 (3) に従い `(*)` を選んだ。
- `FinishesWithoutFairness` は `with {}`。モデルに `fairness` がないので省略でも同じだが、意図を残すため明示。
- `FinishesWeakOnly` の判定は violated と判断。toggle が起き続けると work(J1) はずっと有効ではないので、`weak` は効かない（チートシートの serve の説明と同型）。
- `toggle` の `guard` 省略可否は、チートシートの `behavior toggle() { update { … } }` から判断。

**W4 access**
- `RevokedHaveNoGroups` は「join の向き」にある `no revoked.memberOf` をそのまま使用。
- `TwoAdmins` は `#memberOf.Admin = 2`。結合表の「`#a.b` は `#(a.b)`」と「`#A = 2` に `scope Int` は要らない」で判断。
- `revoke` の全グループ除去は `memberOf - u -> Group`。

全体として、課題とチートシートの例がほぼ1対1で対応していたので、書く段階の迷いは少なかった。逆に、例がない書き方を自力で組み立てる場面の手掛かりは確認できていない。

## 2. 不明瞭・不足だった点

| 場所 | 迷った点 | 深刻度 |
| --- | --- | --- |
| CHEATSHEET「宣言に反する更新」 | 宣言の多重度と同じ内容の invariant を書く意味があるか分からない。違反状態は評価されないので、invariant は常に holds になるのか | 中 |
| CHEATSHEET「公平性」 | `strong a` と `strong a(*)` がこの課題のように結果を変えない場合に、どちらを選ぶべきか。指針 (3) は「引数ごとに起きてほしいなら」で止まっている | 中 |
| CHEATSHEET「宣言と式」 | `guard` を省いた behavior が「常に有効」であることは例から読むしかなく、本文に書かれていない | 低 |
| CHEATSHEET / tutorial | 性質を `scope` 行より後に置けるか（採点は末尾に性質を足す）。tutorial は「scope の前に追加」と書いており、後でも良いのか不明 | 中 |
| CHEATSHEET「宣言と式」 | `done`・`online` などが予約語でないか確認する一覧がない | 低 |
| tutorial「leads_to」 | 引数なしの `leads_to` はチートシートの1文にしかなく、tutorial は引数付きだけ | 低 |
| CHEATSHEET 先頭 | DDD の読み手には `invariant`・`reachable`・`leads_to` の選び方が「性質の選び方」の表まで出てこない。ドメインのルール（不変条件）と業務シナリオ（到達）との対応表がほしい | 低 |

## 3. 変更提案

**資料1**（CHEATSHEET「宣言に反する更新」の末尾）
- before: （記述なし）
- after: 「宣言の多重度と同じ条件を `invariant` に書いても、違反状態は評価しないので `holds` か `unknown` にしかならない。多重度の破れを見るには `Declarations` を使う。」

**資料2**（CHEATSHEET「公平性」の選び方 (3)）
- before: 「(3) 引数ごとに起きてほしいなら `a(*)`。」
- after: 「(3) 前件が特定の引数（例 `J1`）についての性質なら `a(*)` を選ぶ。ほかの引数の実行回数が有限だと分かっていれば `a` でも結果は同じだが、迷ったら `a(*)`。」

**資料3**（CHEATSHEET「宣言と式」の表に1行追加）
- before: （なし）
- after: `| いつでも実行できる操作 | guard を省く。behavior toggle() { update { … } } |`

**資料4**（tutorial「leads_to を書く」）
- before: 「元のモデルの `scope` の前に次の性質を追加します。」
- after: 「次の性質をモデルに追加します（宣言の順序は自由で、`scope` の後でもよい）。」（順序が自由でないなら、その旨を明記）

**診断1**
- before: invariant が宣言の多重度と同じ内容でも何も出ない。
- after: 「`OneBorrower` は `loans` の宣言 `lone` から常に成り立つ。違反は `Declarations` で報告される」という情報診断を出す。

**構文1**（予約語）
- before: 予約語の一覧なし。
- after: CHEATSHEET 末尾に予約語一覧を置き、予約語を変数名に使った場合の診断例（`done is a keyword` など）を載せる。
