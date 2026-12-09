# レビュー A（TLA+ / Alloy 経験者）

## 1. 課題ごとの迷いと判断

**W1 loans**
- 返却で行を消す書き方: `loans - b -> Member`。根拠はチートシート「join の向き」の「キー `u` の行をすべて消すには `memberOf - u -> Group`」。型名を値として書けるかは、この1文だけが根拠。
- 借り手の置換: `loans ++ b -> m`。根拠は「読み方の規則」の「キーの値を置き換えるには `++` を使う」。
- 「今の借り手と異なる」: `some b.loans, m not in b.loans`。`m != b.loans` も書けそうだが、`lone` の値との比較の扱いが不明なので包含で書いた（推測）。
- `OneBorrower` は `lone` 宣言で自明に成り立つ。宣言違反は `Declarations` に出るので、性質としては `all b: Book | lone b.loans` で足りると判断。

**W2 retry**
- 増やした後の値で分岐: チートシート「一つの操作内で更新値を選ぶ」の `let next = attempts + 1` の例をそのまま使った。課題文とほぼ同じ例があったので迷いはなかった。
- `scope Int = 0..3, steps = 8` を1文に書く形は `cancellation/worker-retry.ideal` の `scope Int = 0..2, steps = 3` に倣った。
- `attempts = 3` で `Failed` になり `fail` が無効になるので、`scope_exit` は起きないと手で確認した。

**W3 jobs**
- `toggle` に `guard` を省く: 「公平性」節の `behavior toggle() { update { ... } }` を根拠にした。
- 反転: 「`not` は値には書けない。反転は `online = if { online } then false else true`」。
- `Finishes`: 「公平性の選び方」(1)〜(4) に従った。`toggle` が `work(J1)` を無効にできるので `strong work(*)`。`toggle` は常に有効なので `weak toggle`。`work` だけでも J2 の処理は1回で尽きるので成り立つはずだが、(3) に従って `(*)` を付けた。「必要な」が最小を指すかは判断できなかった。
- `FinishesWeakOnly`: `violated` と判断した。根拠は `serve`/`toggle` の例の「`weak serve` はずっと有効な操作にしか効かないので…`violated`」。
- `with {}` と `with` の省略は、モデルに `fairness` がないので同じ。明示のため `with {}` と書いた。

**W4 access**
- チートシート「join の向き」が課題の `memberOf`/`revoked` をそのまま例にしていたので、`no revoked.memberOf` と `memberOf - u -> Group` を使った。
- `TwoAdmins`: `#memberOf.Admin = 2`。根拠は優先順位表の「前置 `#`（`.` までを取る）」と「`#A = 2` のような比較に `scope Int` は要らない」。

## 2. 不明・不足な点

| 場所 | 迷ったこと | 重要度 |
| --- | --- | --- |
| CHEATSHEET「宣言と式」 | 型名（`Member`、`Group`）をそのまま全体集合として式に書けるかが、表に書かれていない。「join の向き」の削除例から推測するしかない | 中 |
| CHEATSHEET「集合についての条件」 | `lone` の値と単一値の `=`/`!=` を比べたとき、値がない場合にどうなるか（偽か型エラーか）が書かれていない | 中 |
| CHEATSHEET「公平性」 | `weak a` と `weak a(*)` のどちらを選んでも結果が変わらない場合に、どちらを書くべきかの指針がない | 低 |
| CHEATSHEET「宣言に反する更新」 | 宣言の多重度と同じ内容の `invariant`（W1 の `OneBorrower`）が冗長かどうか、`Declarations` との関係が書かれていない | 低 |
| CHEATSHEET「条件と代入の区切り」 | `update` 内で1行に複数の代入を書けるが（例: outbox `committed = … pending = …`）、推奨されない。例と推奨が食い違っている | 低 |
| tutorial「leads_to」 | 引数のない `leads_to` の書き方がチュートリアルになく、チートシートの公平性節の中にしかない | 低 |
| CHEATSHEET「整数と真偽値の状態」 | `Bool` の初期値（`online = true`）の書き方は例のファイル（outbox）を開かないとわからない | 低 |

## 3. 変更提案

**資料1（型名を集合として使う）** CHEATSHEET「宣言と式」の「名前の付いた個体」行の末尾に追記。
- before: `メンバーは1要素の集合として式に書ける（…）。`
- after: `メンバーは1要素の集合として式に書ける（…）。型名は全要素の集合になる（`loans - b -> Member` は本 `b` の行をすべて消す）。`

**資料2（lone との比較）** 「集合についての条件」の後に追記。
- before: （記述なし）
- after: （実際の意味論を確認したうえで）`A = B` / `A != B` は集合の比較か単一値の比較かを明記し、`b.loans` が空のときの `m != b.loans` の真偽を書く。あわせて「借り手がいて、それが `m` 以外」の推奨形 `some b.loans, m not in b.loans` を例示する。

**資料3（Bool の初期値）** 「整数と真偽値の状態」行に追記。
- before: `var online: one Bool。`
- after: `var online: one Bool。初期値は init { online = true }。`

**資料4（引数のない leads_to をチュートリアルへ）** tutorial「いずれ返却される」節に1行追加。
- before: （記述なし）
- after: 引数のない性質は `leads_to Name with { weak a } { 前件 } { 後件 }` と書く。

**診断1（冗長な invariant）** 多重度宣言から自明に成り立つ `invariant` に情報診断を出す。
- before: （何も出ない）
- after: `info: invariant OneBorrower は宣言 loans: Book -> lone Member から常に成り立つ`

**診断2（fairness の過不足）** `with` に `weak a` を書いたが、ほかの操作が `a` を無効にできる場合に注意を出す。
- before: `violated`（理由の説明なし）
- after: `violated`。`note: toggle が work(J1) を無効にするので、weak work(*) は効かない。strong を検討`
