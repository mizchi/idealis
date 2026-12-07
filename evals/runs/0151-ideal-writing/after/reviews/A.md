# 読者 A のレビュー（0151 after）

## 1. 課題ごとの迷いと判断

### W1 loans
- `giveBack` のキー削除。CHEATSHEET「join の向き」の「キー `u` の行をすべて消すには `memberOf - u -> Group`」を `loans - b -> Member` に当てはめた。
- `transfer` の置換。「読み方の規則」の「キーの値を置き換えるには `++` を使う」に従い `loans ++ b -> m`。今の借り手と異なることはガードの `m not in b.loans` で表した。
- `OneBorrower` は `all b: Book | lone b.loans`。`lone` を条件の前置に使えるかは、結合の強さの表（強さ7）に `lone` があるので書けると判断した。ただし前置 `lone` を条件に使った例は見つからず、半分は推測。
- `B1.loans` のように enum の要素を join の左に置けるか。`stages.Running`（右側）の例はあったが、左側の例は確認していない。推測。

### W2 retry
- `fail` は CHEATSHEET「`update` の先頭で `let nextRevision = revision + 1`」を使い、`phase = if { next = 3 } then Failed else Trying`。`let` の束縛を `if` の条件で読めるかは明記がなく、推測。
- 整数範囲は CHEATSHEET「`Int` と `Nat` には `scope Int = 0..3` が要る」から `scope Int = 0..3, steps = 8`。`attempts = 3` で `fail` が無効なので範囲外にならないと考えた。

### W3 jobs
- 公平性は CHEATSHEET「公平性の選び方」(2)(3)(4) と `toggle`/`serve` の例をそのまま当てはめた。`work` は `toggle` が無効にできるので `strong work(*)`、`toggle` には `weak toggle`。
- `FinishesWeakOnly` は同じ節の「`weak serve` は……`toggle` だけが起き続ける実行が反例になり、`violated`」から `violated` と判断した。
- 引数のない `leads_to` の書き方は「引数のない性質は `leads_to Served with { … } { 前件 } { 後件 }`」に従った。
- `toggle` にガードを書かなかった。ガードの省略は同じ例の `behavior toggle() { update { … } }` を根拠にした。

### W4 access
- `revoke` の全グループ削除と `no revoked.memberOf` は「join の向き」節にほぼそのまま載っていた。迷わなかった。
- `TwoAdmins` を `#memberOf.Admin = 2` と書くと、`scope Int` が無くても要素数を整数リテラルと比べられるかがわからなかった。そこで `U1 in memberOf.Admin, U2 in memberOf.Admin` に逃げた。

## 2. 書くうえで不明瞭・不足だった点

| 場所 | 内容 | 重大度 |
| --- | --- | --- |
| CHEATSHEET 多重度・量化と論理の表 | `lone e` / `one e` を条件の前置として使えるかが、結合の強さの表にしか現れない。例がない | 中 |
| CHEATSHEET「一つの操作内で更新値を選ぶ」 | `update` の `let` を同じ `update` の `if` 条件で読めるかが書かれていない。「後続の束縛や複数の代入から参照できる」とあるだけ | 中 |
| CHEATSHEET 整数と真偽値 | `#A = 2` のような要素数の比較に `scope Int` が要るか書かれていない。`#` が Alloy で上界15の制約を受けるとはあるが、`scope Int` との関係は不明 | 中 |
| CHEATSHEET 名前の付いた個体 | enum の要素を join の左（`B1.loans`）や単独の集合として使えるかが明記されていない | 低 |
| CHEATSHEET 公平性の表 | `strong a(*)` を、引数のない操作（`toggle`）と並べて書くときの区切り例は出力例にあるが、本文の表にない | 低 |
| specification.md / tutorial | `scope steps` だけを書くモデル（`scope` に個体数がない）が合法かは examples で確認するしかない | 低 |

## 3. 変更案

**資料 1**（CHEATSHEET 多重度の行）
- before: `` `set` は任意個、`lone` は0か1個、`one` は1個、`some` は1個以上。``
- after: `` `set` は任意個、`lone` は0か1個、`one` は1個、`some` は1個以上。条件の前置にも使え、`all b: Book | lone b.loans` は「どの本も借り手は高々1人」。``

**資料 2**（`let` の段落）
- before: `` 更新前の状態から得る同じ式を後続の束縛や複数の代入から参照できる。``
- after: `` 更新前の状態から得る同じ式を、後続の束縛、複数の代入、値の `if` の条件から参照できる（`phase = if { next = 3 } then Failed else Trying`）。``

**資料 3**（集合についての条件の表）
- before: `` `#A` 集合の要素数 ``
- after: `` `#A` 集合の要素数。整数リテラルと比べる（`#memberOf.Admin = 2`）ときは `scope Int` に値が入っている必要がある / ない ``（実際の仕様に合わせて片方を残す）

**資料 4**（名前の付いた個体の行）
- before: `` `enum Carrier = Post | Courier`。各メンバーが一つの個体になる。``
- after: `` `enum Carrier = Post | Courier`。各メンバーが一つの個体になり、式では1要素の集合として使える（`Post.route`、`Post in s`）。``

**診断 1**: `#e` を `scope Int` の外の値と比較したとき、型検査で `scope Int` の追加を提案する診断を出す。現状は書き手が実行するまで分からない。

**構文 1**: `fairness` の `with` 内で項目をカンマ区切りにすると誤りになる。CHEATSHEET に明記されてはいるが、条件ブロックとの非対称は書き間違えを誘う。カンマも区切りとして受け付けるか、誤ったときに「`with` では空白で区切る」と具体的に示す診断を出す。
