# 読み手 B のレビュー（0154 要件だけの課題）

## 1. 課題ごとの迷いと決め方

### V1 queue.ideal

- 規則→guard/update: 「2枚まで」→ `len(line) < 2`。「同じ券が2度並ばない」→ `t not in elements(line)`。「呼ばれた券は並べない」→ `t not in served`。最後尾に付く → `append(line, t)`。`serve` は guard `some at(line, 0)`、update `served = served + at(line, 0)` と `line = tail(line)`。`leave` は guard `t in elements(line)`、update `removeAll(line, t)`（順序を保つ）。`served` は変えないので「また並べる」が満たされる。
- 迷い: `served + at(line, 0)` で `lone` の値を集合に足してよいか。CHEATSHEET 490行「`some at(pending, 0)` をガードに置くと、`append` に渡す値が1つあることを型検査でも示せる」に倣ってガードを置いた。
- `NoDuplicates` は CHEATSHEET 371行・494行の `#elements(log) = len(log)` をそのまま使った。`ServedNotWaiting` は 371行の `no served & elements(log)`。
- `var line: one Line`、`init { line = Line[] }` は SmallJournal の例を写した。
- `join` という名前が「join の向き」と衝突してキーワード扱いにならないかは推測（予約語一覧が見当たらない）。

### V2 seats.ideal

- 規則→guard/update: 「押さえも予約もない席だけ」→ `no s.held, no s.booked`。「一人が同時に押さえられるのは1つ、予約済みは数えない」→ `no held.c`（`held` だけを見るので予約は数えない）。確定は「本人だけ」→ `c in s.held`、update で `held - s -> c` と `booked + s -> c` を同時に。解放は guard `some s.held`、update `held - s -> Customer`（CHEATSHEET 71行の「キー `s` の行をすべて消す」）。
- 迷い1: `held.c` の向き。CHEATSHEET「join の向き」の `memberOf.Admin` から「`c` を押さえている席の集合」と判断。
- 迷い2: `confirm` で `booked ++` と `+` のどちらか。押さえ中の席は予約されていない（hold の guard で保証）ので `+` で `lone` に反さないと判断。不変条件に頼った推論で、文書で確認できる根拠はない。
- `BothBookedBySame` は CHEATSHEET 71行の `booked.c = Seat` をそのまま使った。整数を使わないので `scope steps = 6` だけ書いた（Shipment の例）。

### V3 quota.ideal

- 規則→guard/update: 「2回まで」→ `c.used < 2`、「その客だけ1増える」→ `used ++ c -> next`（`let next = c.used + 1`）。`tick` は guard なしで `used = Client -> 0`（CHEATSHEET 78行そのまま）。
- 迷い1: 結合の強さ。`->` は `+` より強い（表の3と5）ので `used ++ c -> c.used + 1` は `(c -> c.used) + 1` になると読んだ。`let` に逃がした（466〜468行）。ここは文書で気づけたが、罠として明示されていない。
- 迷い2: `var used: Client -> one Nat` が書けるか。CHEATSHEET には `one Nat` と `Tab -> lone Nat` はあるが `-> one Nat` の例はない。推測。
- 公平性は CHEATSHEET 174行の記述が課題とほぼ同じ（`with { weak tick }` で holds、`with {}` で violated）で、迷わなかった。正直、答えが文書に書いてあるのは評価として甘いと思う。

## 2. 書くときに不明・不足だった点

| 場所 | 迷ったこと | 重大度 |
| --- | --- | --- |
| CHEATSHEET「宣言と式」 | 二項関係の値側に `one Nat` / `one Int` を置けるかの例がない | 中 |
| CHEATSHEET 演算子表 | `r ++ k -> v + 1` が `(k -> v) + 1` になる罠の注意がない。整数の更新で踏みやすい | 高 |
| CHEATSHEET 全体 | 予約語の一覧がない（`join` などを操作名にできるか分からない） | 中 |
| CHEATSHEET 371行 | `lone` の値（`at(...)`）を集合の `+` に渡すとき guard が必要か不明。`append` の場合しか書いていない | 低 |
| CHEATSHEET「宣言に反する更新」 | 不変条件に依存して `+` を選んだとき、それが安全かを書き手がどう確かめるか（`Declarations` を見る）が操作の書き方の節から辿れない | 低 |
| tutorial | `sequence` の宣言から操作までの最小例がチュートリアルになく、チートシートへ飛ぶ必要がある | 低 |

## 3. 変更提案

### 資料: 関係の値側に整数を置く例

- before: `var attempts: one Int`、`var count: one Nat`、`var online: one Bool`。
- after: `var attempts: one Int`、`var count: one Nat`、`var online: one Bool`。キーごとの整数は `var used: Client -> one Nat` と書き、`c.used` で読む。

### 資料: `->` と算術の結合

- before: （演算子表の後に記述なし）
- after: `->` は `+` より強い。`used ++ c -> c.used + 1` は `used ++ ((c -> c.used) + 1)` と読まれる。値を計算するときは `used ++ c -> (c.used + 1)` と括弧を付けるか、`let next = c.used + 1` で束縛する。

### 診断: 関係と整数の `+`

- before: （型エラーの文言が不明）
- after: `c -> c.used + 1` のように関係に整数を足す式には「`->` が先に結合しています。`c -> (c.used + 1)` ですか」と提案を付ける。

### 資料: 予約語

- before: （なし）
- after: 「名前に使えない語: `model`, `var`, `guard`, `update`, … 。`join` や `served` は使える」の一覧を「宣言と式」の末尾に置く。

### 構文: キーの値を1増やす略記（任意）

- before: `used = used ++ c -> (c.used + 1)`
- after: `used = used ++ c -> c.used + 1` を書けないままにし、上の診断で補う。略記を足すより誤読の検出が先だと考える。
