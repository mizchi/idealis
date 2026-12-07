# 読み手 C のレビュー（DDD で要件を書く設計者）

## 1. 課題ごとの迷いと判断

**W1 loans**
- 返却で行を消す書き方。チートシート「join の向き」の「キー `u` の行をすべて消すには `memberOf - u -> Group`」に従い `loans - b -> Member` とした。
- `transfer` の置き換え。「関係への `+` は和集合…キーの値を置き換えるには `++` を使う」に従い `loans ++ b -> m`。
- `OneBorrower` は `all b: Book | lone b.loans`。`lone` を条件の前置に使えるかは演算子表（強さ 7）と `worker-deque/ring-reuse.ideal` の `lone ticket.claimed` で確認。
- `SameMemberBoth` の `B1.loans` のように enum の要素を直接 join の左辺に置く例は見当たらず、推測。

**W2 retry**
- `scope Int = 0..3` が必要なことは「整数と真偽値の状態」の行で分かった。
- 「増やした結果が 3 なら」は `update` 先頭の `let`（チートシート「`let nextRevision = revision + 1`」と `offline-merge/retry.ideal`）で `let next = attempts + 1` にし、`next = 3` で分岐。`let` と後続代入の区切りが改行だけでよいかは例からの推測。
- `fail` の結果が 4 になる経路はない（3 で `Failed`）ので `scope_exit` は出ないと判断。

**W3 jobs**
- 公平性は「公平性の選び方」(1)〜(4) と `toggle`/`serve` の例をほぼそのまま当てはめた。`toggle` が `work` を無効にできるので `strong work(*)`、有効化する側の `toggle` に `weak toggle`。
- `work` に `(*)` が必要かは迷った。J2 は一度しか処理されないので `strong work` でも成り立つと思うが、確実な `(*)` を選んだ。課題の「必要な公平性」が最小を求めるのかは不明。
- `FinishesWeakOnly` は `violated` と判断。根拠は「`weak serve` はずっと有効な操作にしか効かないので、`toggle` だけが起き続ける実行が反例になり、`violated`」。
- `with {}` を明示した（「`with {}` は公平性なし」）。

**W4 access**
- `no revoked.memberOf` は「join の向き」の段落にそのまま書いてあった。課題とほぼ同じ例で、迷いはない。
- `TwoAdmins` は `#memberOf.Admin = 2` も考えたが、`scope Int` がないモデルで整数リテラルと `#` を比較できるかが書かれていないため、`U1 in memberOf.Admin, U2 in memberOf.Admin` にした。

## 2. 資料の不明点

| 場所 | 迷った点 | 重要度 |
| --- | --- | --- |
| チートシート「整数と真偽値の状態」 | `scope Int` のないモデルで `#A = 2` を書けるか。要素数の比較に整数範囲が要るのか分からない | 中 |
| チートシート「宣言と式」 | enum の要素（`B1`）を join の左辺や `->` の右辺の集合として使えるかが明示されていない。例は変数か型のみ | 中 |
| チートシート「公平性」 | 「必要な公平性」の最小形が `strong work` か `strong work(*)` か。引数が一度しか起きない場合の判断基準がない | 低 |
| チートシート「条件と代入の区切り」 | `let` が `update` の区切り規則（空白・改行）に含まれるか書かれていない | 低 |
| `ideal-tutorial.md` | 型 `Bool` の変数・`Int` 変数を使うモデル例がない。チュートリアルだけでは W2/W3 を書けない | 中 |

## 3. 変更提案

**資料 1**（チートシート「宣言と式」の表に行を足す）
- before: （行なし）
- after: `| 名前付きの個体を式で使う | enum の要素は1要素の集合。`B1.loans` は `B1` の借り手、`b -> Member` は `b` から全会員への組。 |`

**資料 2**（「集合についての条件」の行の末尾）
- before: `#A` 集合の要素数、`#r` 二項関係の組数
- after: `#A` 集合の要素数、`#r` 二項関係の組数。`#A = 2` のような要素数と整数リテラルの比較には `scope Int` が（要る／要らない）。

**資料 3**（「公平性の選び方」(3) の後に追記）
- before: (3) 引数ごとに起きてほしいなら `a(*)`。`a` だけだと、ほかの引数の組で起き続ければ足りる。
- after: (3) 引数ごとに起きてほしいなら `a(*)`。`a` だけだと、ほかの引数の組で起き続ければ足りる。ほかの引数の組が有限回しか起きられない場合は `a` でも足りるが、迷ったら `a(*)` を選ぶ。

**資料 4**（チュートリアルに Int / Bool の短い例を追加）
- before: 貸出モデルのみ
- after: 「状態に数と真偽値を持たせる」節を足し、`var attempts: one Int`、`scope Int = 0..3`、`online = if { online } then false else true` を含む10行程度のモデルを置く。

**診断 1**
- before: enum 要素を join に使えない場合（使えないなら）の一般的な型エラー
- after: `B1 is an enum member; use B1.loans only if …` のように、要素を集合として読む規則を示す診断。

**構文 1**（任意）
- before: `online = if { online } then false else true`
- after: `online = not online` を値として許す。現状「`not` は条件にだけ書け、値には書けない」と書いてあり、反転のたびに `if` を書くのは要件を読む人にとって冗長。
