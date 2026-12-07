# 読者 C のレビュー（要件から書く版）

## 1. 課題ごとの迷いと判断

### V1 queue.ideal
- 決まり→guard/update: 「2枚まで」「同じ券は2度並ばない」「呼ばれた券は並べない」を `join` の guard 3条件（`len(line) < 2`、`t not in elements(line)`、`t not in served`）にし、「最後尾に付く」を `append(line, t)` にした。`serve` は「先頭を呼ぶ」を guard `some at(line, 0)`、update `served = served + at(line, 0)` と `line = tail(line)` にした。`leave` は guard `t in elements(line)`、update `removeAll(line, t)`。served は触らないので「また並べる」は自然に成り立つ。
- 根拠: CHEATSHEET「有限列」表、`tail`/`at` の説明、「列の先頭を末尾へ移す式」節（`some at(pending, 0)` をガードに置く）、`wait-notify/shared-queue.ideal`（`worker not in elements(queue)`）、`deduplicate-batch.ideal`（`#elements(applied) = len(applied)`）。
- 迷い: `served + at(line, 0)` のように `lone` の値を集合に足してよいか。`backpressure/channel.ideal` の `delivered + buffer`（`buffer: lone Item`）から推測した。`removeAll` は重複を全部消すが、guard で重複を作らないので `removeAt` との差は出ないと判断。

### V2 seats.ideal
- 決まり→guard/update: 「押さえも予約もない席だけ」を `no s.held, no s.booked`、「一人1席」を `no held.c`（join の向きの節で `memberOf.Admin` が逆引きと読んだ）。「予約済みは数えない」は held から外れるので自動的に満たす。`confirm` は「本人だけ」を `c in s.held`、update は held から外して booked に足す。`release` は「誰でも」なので引数に客がなく、`held - s -> s.held`（CHEATSHEET の `memberOf - u -> u.memberOf`）。
- 迷い: `confirm` の guard に `no s.booked` を足すか。hold の guard で押さえ中の席は未予約が保たれるので省いた。足さなくても `lone` 違反（`Declarations`）にならない根拠は自分の推論だけ。
- `reachable BothBookedBySame` の `booked.c = Seat` で型名を集合として書けるかは `worker-counter` の `finished = Worker` から推測。

### V3 quota.ideal
- 決まり→guard/update: 「2回まで」を `c.used < 2`、「その客だけ1増える」を `used ++ c -> (c.used + 1)`（`multi-stream.ideal`）。`tick` は「いつでも」なので guard なし（CHEATSHEET の `toggle`）、update `used = Client -> 0`（`checkout.ideal` の init）。
- 公平性: CHEATSHEET「公平性の選び方」(1)(2) に従い、後件に要るのは `tick`、`tick` を無効にする操作はないので `weak tick`。引数なしなので `(*)` は不要。モデル直下の `fairness` は書かず、性質の `with` だけに付けた。`NoFairness` は `with {}`。
- 迷い: 全員0のときの `tick` は状態を変えない。「状態を変えない1歩は…有効だったとも数えない」とあるが、前件（`A.used = 2`）が成立中は `tick` が状態を変えるので影響しないと判断。ここは推測。

## 2. 書く上で不明瞭・不足だった点

| 場所 | 迷った内容 | 重要度 |
| --- | --- | --- |
| CHEATSHEET「有限列」表 | `elements` の戻り値の型、`lone` 値を `set` 変数に `+` してよいかの明記がない | 中 |
| CHEATSHEET「公平性」表の後の段落 | 状態を変えない1歩を「有効と数えない」が、`weak` の「有効であり続ける」判定にどう効くか（常に有効だが時々無変化になる操作）が書かれていない | 高 |
| CHEATSHEET「宣言と式」 | 型名（`Seat`, `Client`）を全要素の集合として式に書けることが例でしか分からない | 中 |
| CHEATSHEET「宣言と式」 | guard を持たない `behavior` が許されることは `toggle` の例からの推測 | 低 |
| CHEATSHEET「join の向き」 | 二項関係の右側から逆引きする `held.c` が「左辺の個数の制約」とどう対応するか、`lone held.c` の例がない | 低 |
| tutorial 全体 | 要件文から guard と update を切り分ける手順（「〜だけが」は guard、「〜に変わる」は update）の説明がない | 中 |

## 3. 変更提案

**資料** CHEATSHEET「公平性」表の後に追記
- before: `状態を変えない1歩（何も変えない操作の実行を含む）は、その操作が起きたとも有効だったとも数えない。`
- after: 上の文に続けて `たとえば guard のない reset() は、全値が既に初期値のときだけ無変化になる。前件が成り立つ間に reset が値を変えるなら、weak reset で後件に進む。`

**資料** CHEATSHEET「宣言と式」表に行を追加
- before: （なし）
- after: `| 型の全要素 | 型名をそのまま集合として書く（finished = Worker、used = Client -> 0） |`

**資料** CHEATSHEET「有限列」表
- before: `elements(log)`
- after: `elements(log)`（列の要素の集合。`lone` の `at(log, 0)` は guard で `some` を確かめると `set` へ `+` できる）

**資料** tutorial「貸出モデルを書く」の後に節を追加
- before: （なし）
- after: `## 業務の決まりを guard と update に分ける` — 「〜のときだけできる」「〜は2回まで」は guard、「〜に変わる」「〜だけ増える」は update、「誰でも」は引数を減らす、と貸出例で対応表を示す。

**診断** 無変化の1歩しか起きない公平性の仮定に注意を出す
- before: `holds`/`violated` だけ
- after: `with` に挙げた操作が前件の状態で無変化になる場合に `note: weak tick is a stutter in some antecedent states` を出す。

**構文** 1つのキーの全行を消す専用の書き方
- before: `held = held - s -> s.held`
- after: `held = withoutKeys(held, s)` が単一キーで使えることを明記する（既にあるなら CHEATSHEET の例に `s` 単独版を加える）。
