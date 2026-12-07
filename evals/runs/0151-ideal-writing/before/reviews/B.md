# 読者 B のレビュー（before）

## 1. 課題ごとの迷いと判断

**W1 loans**
- 返却の書き方: `loans - (b -> b.loans)`。チートシート「削除はガードで `some tab.pending` を確認して `pending - tab -> tab.pending`」に倣った。
- 借り手の付け替え: `loans ++ (b -> m)`。チートシート「キーの値を置き換えるには `++`」。
- `OneBorrower` を `all b: Book | lone b.loans` と書いた。`lone` を条件の前置に使えるのは結合表の強さ7からの推測。宣言の `lone` で既に保証されるので、この invariant が何を検査するのか（宣言違反なら `unknown` になるのか）は分からなかった。

**W2 retry**
- `attempts` の型を `one Int` か `one Nat` か迷い、例（`worker-retry.ideal` の `var effects: one Nat`）がある `Nat` にした。`one Int` の例が無い。
- 「増やした結果が3なら」は `let next = attempts + 1` を使い、`if { next = 3 }` で分岐（チートシート「`update` の先頭で `let`」）。
- `scope Int = 0..3, steps = 8` は `worker-retry.ideal` の書式に倣った。

**W3 jobs**
- 公平性の選択が最大の迷い。チートシートの `toggle`/`serve` の例（weak は断続的に有効な操作に効かない、`weak toggle` を外すと止まる）を当てはめ、`Finishes` は `strong work(*) weak toggle`、`FinishesWeakOnly` は `violated` と判断した。`strong work`（`(*)` なし）で足りるかは推測できず、安全側で `(*)` を付けた。
- 「この性質だけに付ける」は `with { … }` と解釈（公平性の表「モデルの `fairness` を置き換える」）。
- 引数なしの `leads_to 名前 with {…} {…} {…}` はチートシートに無く、`crash-recovery/transaction.ideal` の例で確認した。
- `not online` の代入が書けるか不明で、`if { online } then false else true` にした（公平性の節の例）。

**W4 access**
- `revoke` で全グループを外す式に `memberOf - (u -> Group)` を使った。型名を集合として使えるのは `competitive.ideal` の `waiting = Worker` からの推測。`withoutKeys(memberOf, u)` も候補だったが、引数が1要素でよいか書かれていない。
- `TwoAdmins` は逆向きの join（`memberOf.Admin`）が使えるか不明で、`Admin in U1.memberOf, Admin in U2.memberOf` と列挙した。

## 2. 分かりにくい・欠けている点

| 箇所 | 内容 | 重さ |
| --- | --- | --- |
| チートシート「宣言と式」 | 状態変数として `one Int`・`one Nat`・`one Bool` を宣言する例が表に無い。`Int` と `Nat` のどちらを使うべきかの指針も無い | 高 |
| チートシート「公平性」 | 「必要な公平性」を選ぶ手順が無い。`strong a` と `strong a(*)` の差がこの種のモデル（引数ごとに終わる仕事）で効くかが読めない | 高 |
| チートシート「進行性と公平性」 | 引数なしの `leads_to` の書式が例に無い。チュートリアルも引数付きのみ | 中 |
| チートシート「集合と関係の演算」 | あるキーの行をすべて消す定番の書き方（`r - (k -> T)`、`r - k -> k.r`、`withoutKeys`）が散在し、どれを使うべきか分からない | 中 |
| 同上 | `r.atom`（右側からの join）が使えるか書かれていない | 中 |
| 「宣言に反する更新」 | 宣言の多重度と同じ内容の invariant を書く意味（常に `holds` か、違反時は `unknown` か）が分からない | 低 |
| 公平性の表 | `with` のある性質でモデルの `fairness` が無いときの意味は書いてあるが、「性質だけに付ける」という言い方との対応が無い | 低 |
| 全体 | Bool の否定代入（`x = not x`）が書けるか不明 | 低 |

## 3. 変更提案

**資料1（状態変数の宣言）** 「宣言と式」の表に行を追加。
- before: `固定の設定・変化する状態 | rel authorized: …、var holder: …`
- after: 上に加えて `単一の値の状態 | var count: one Nat、var flag: one Bool。整数の範囲は scope Int = 0..3。負にならないなら Nat、負を許すなら Int`

**資料2（公平性の選び方）** 公平性の節の末尾に追記。
- before: （なし）
- after: 「必要な公平性の選び方: (1) 後件を起こす操作 A を特定する。(2) A がずっと有効なままなら `weak`、別の操作で無効になり得るなら `strong`。(3) 引数ごとに起きてほしいなら `(*)`。(4) A を有効に戻す操作（例: `toggle`）が止まると困るなら、それにも `weak`。」

**資料3（引数なしの leads_to）** 進行性の例に1行追加。
- after: `leads_to Recovers with { weak restart } { phase = Offline } { phase = Idle }`

**資料4（キーの削除）** 「集合と関係の演算」の下に追記。
- after: 「キー `k` の行をすべて消すには `r - (k -> T)`（`T` は値の型）か `withoutKeys(r, k)`。値の型名は全体の集合として使える。」

**診断1** invariant が宣言の多重度と同じ内容のとき、「この invariant は宣言で保証済み」と情報診断を出す。
- before: （無言で `holds`）
- after: `info: OneBorrower is implied by the declaration "loans: Book -> lone Member"`

**構文1** Bool の否定代入を許す（既に許されるならチートシートに明記）。
- before: `online = if { online } then false else true`
- after: `online = not online`
