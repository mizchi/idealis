# 読者 C のレビュー（要件だけから書く）

## 1. 課題ごとの迷いと決め方

### V1 queue

- 規則→guard: 「2枚まで」→`len(line) < 2`、「2度並ばない」→`t not in elements(line)`、「呼ばれた券は並べない」→`t not in served`。`serve` は「先頭がある」→`some at(line, 0)`、`leave` は「並んでいる」→`t in elements(line)`。
- 規則→update: 最後尾は `append`、先頭を外すのは `tail`、順を保って抜けるのは `removeAll`（CHEATSHEET「`removeAll(waiting, item)` は…残りの順序と重複を保つ」）。
- 迷い: `served + at(line, 0)` を `lone` のまま足してよいか。`semaphore/cancel-reservation.ideal` の `reserve`（guard `some at(waiting, 0)` + `let next = at(waiting, 0)`）を写した。`let` は代入より前（CHEATSHEET「`let` は代入より前に」）。
- 性質は CHEATSHEET の有限列の行（`#elements(log) = len(log)`、`no served & elements(log)`）をそのまま使った。
- 「抜けた券はまた並べる」は `leave` で `served` を触らないことで表した。guard を足さないことが規則の実装になる点は推測。

### V2 seats

- 規則→guard: `hold` は `no s.held, no s.booked, no held.c`。「予約済みの席は数に入らない」は、確定で押さえが消えるので `held` だけ数えれば足りると判断（推測、ただし確定の規則から導ける）。`confirm` は「本人だけ」→`c in s.held`。`release` は「押さえられている」→`some s.held`。
- 規則→update: `confirm` は `held - s -> c` と `booked + s -> c` を同時代入。`release` は `held - s -> Customer`（CHEATSHEET「型の全体」の行）。`booked` は代入しないので保たれる（「代入を省いた変数は値を保つ」）。
- 迷い: `confirm` に `no s.booked` が要るか。`hold` が予約済みを弾くので不要と判断。`+` が `lone` 違反を作らないかは `hold` の guard に依存している。
- `BothBookedBySame` は `booked.c = Seat`（「型名はその型の全要素の集合」の例）。

### V3 quota

- `request`: guard `c.used < 2`、update `used ++ c -> (c.used + 1)`。括弧は結合表（`->` は `+` より強い）と `stream-terminal/retention.ideal` の `acknowledge` から。括弧なしだと `(c -> c.used) + 1` になるはずで、ここが一番怖かった。
- `tick`: guard なし、`used = Client -> 0`（CHEATSHEET「`guard` のない操作」の行がほぼ答え）。
- 公平性: CHEATSHEET「公平性」節の `tick` の段落が課題そのもので、`with { weak tick }` / `with {}` をそのまま採用。モデル直下に `fairness` を置かないので、`NoFairness` の `with {}` は省略しても同じだが、意図を明示するため書いた。
- `WithinLimit` は guard による。`scope Int = 0..2` の外へ出ないことも guard 次第（`scope_exit` の表）。

## 2. 書くうえで不明瞭・不足だった点

| 場所 | 混乱した点 | 重大度 |
| --- | --- | --- |
| CHEATSHEET「有限列」 | `at(log, 0)` の結果（`lone`）を集合の `+` にそのまま渡せるかが書かれていない。`let` を挟む例しか見つからない | 中 |
| CHEATSHEET「宣言と式」 | 「規則から guard を決める」指針がない。不変条件を守る guard と、規則そのものの guard を区別する説明がない（V2 の `confirm` に `no s.booked` を書くべきか） | 中 |
| CHEATSHEET「型の全体」と結合表 | `used ++ c -> c.used + 1` が誤読される落とし穴が結合表から推論するしかない。「宣言と式」側に括弧が必須と書かれていない | 中 |
| CHEATSHEET「有限列」 | `removeAll` と `removeAt` の使い分け（重複がないなら同じか）が明示されていない | 低 |
| tutorial | `sequence` と `Client -> one Nat` の書き方がチュートリアルに無く、チートシートと例に散っている | 低 |
| CHEATSHEET「scope steps」 | `scope steps = 6` を単独で書けるかは例（Shipment）から推測した | 低 |

## 3. 変更提案

### 資料: 列の先頭を集合に移す例

- before: 「`guard { some at(log, 0) }` を置くと、`update` の `let first = at(log, 0)` を単一の値として扱える。」
- after: 上に続けて「先頭を取り出して集合へ移すときは `let first = at(line, 0)`、`line = tail(line)`、`served = served + first` と書く。`served + at(line, 0)` と直接書いてもよいか」を可否つきで明記する。

### 資料: 規則から guard と update を決める手順

- before: （なし）
- after: CHEATSHEET「宣言と式」の後に節を追加。「(1) 『〜できるのは…だけ』は guard に書く。(2) 『〜すると…になる』は update に書く。(3) 『…は変えない』は代入しないことで表す。(4) 宣言の多重度を守るための条件も guard に必要（`hold` の `no s.held`）。(5) 規則にない guard を足すと、到達できる状態が減り `reachable` が変わる」。

### 資料: キー付き整数の増分

- before: 「`pending ++ tab -> revision` はそのタブの版の設定・置換になる」
- after: 「増やすときは `used ++ c -> (c.used + 1)` と括弧を付ける。`->` は `+` より強いので、括弧がないと `(c -> c.used) + 1` になる」

### 診断: 関係と整数の `+`

- before: 型エラーの位置だけを示す（推測）
- after: `relation + Int` を検出したら「`->` の右辺を括弧で囲んでください: `c -> (c.used + 1)`」と候補を出す。

### 構文: 先頭取り出し

- before: `let first = at(line, 0)` / `line = tail(line)`
- after: `head(line)` を `some` 確認後の単一値として読める関数として追加し、`served = served + head(line)` を書けるようにする（任意、低優先）。
