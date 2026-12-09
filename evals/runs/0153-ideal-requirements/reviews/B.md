# 読者 B のレビュー（要件だけの3課題）

## 1. 課題ごとの迷いと決め方

### V1 queue
- 規則→guard/update: 「2枚まで」→ `len(line) < 2`、「同じ券が2度並ばない」→ `t not in elements(line)`、「呼ばれた券は並べない」→ `t not in served`、「最後尾」→ `append`。`serve` は `guard { some at(line, 0) }` で先頭の存在を確かめ、`served + at(line, 0)` と `tail(line)` を同時に代入。`leave` は `t in elements(line)` と `removeAll(line, t)`。
- 根拠: チートシート「有限列」の表、`removeAll` は「残りの順序と重複を保つ」、`some at(pending, 0)` をガードに置く段落、`fifo/mailbox.ideal` の dequeue。
- 迷い: `len(line) > 0` と `some at(line, 0)` のどちらが推奨か。型検査の都合が書かれている後者にした。`NoDuplicates` は「`#elements(applied) = len(applied)`」の段落をそのまま使った。`#elements(line)` が `#(elements(line))` と読まれるかは結合表に関数呼び出しがなく推測。

### V2 seats
- 規則→guard/update: 「押さえも予約もない席」→ `no s.held, no s.booked`。「一人1席」→ `no held.c`（join の向きの段落から逆向き join）。「予約済みは数えない」は確定で押さえが消えるので追加の条件は不要と判断。確定は `c in s.held` で本人確認、`held - s -> c` と `booked + s -> c`。解放は `some s.held` と `held - s -> Customer`（「キー `u` の行をすべて消す」の例）。
- 迷い: `booked` への `+` が `lone` に反しないか。hold の guard に `no s.booked` があるので確定時に空と推論した（チュートリアル「関係への `+` は和集合」）。`BothBookedBySame` を `booked.c = Seat` と書けるか不明で、`S1.booked = c and S2.booked = c` にした（推測回避）。
- `scope` に個体数が不要か（enum だけのとき）は明記がなく、`scope steps = 6` を Shipment 例から借りた。

### V3 quota
- 規則→guard/update: 「2回まで」→ `c.used < 2`、「その客だけ1増える」→ `used ++ c -> (c.used + 1)`（`multi-stream.ideal`）。`tick` は guard なし（チートシートの `toggle` 例）で `used = Client -> 0`（`checkout.ideal` の init と同形）。
- 公平性: 公平性の選び方 (1)(2) に従い、後件に必要な操作は `tick`、それを無効にする操作はないので `with { weak tick }`。`NoFairness` は `with {}`。モデル直下に `fairness` を書かないのは「この性質だけに付ける」の指示から。
- 迷い: 全員0のときの `tick` は状態を変えない1歩になる。「状態を変えない1歩は…有効だったとも数えない」とあるが、`A.used = 2` の間は必ず状態が変わるので影響しないと判断。`update` の右辺に関係全体の `Client -> 0` を代入してよいかは init の例からの類推。

## 2. 書くときに不明・不足だった点

| 場所 | 迷ったこと | 重要度 |
| --- | --- | --- |
| チートシート「演算子の結合の強さ」 | 関数呼び出し（`elements(x)`, `at(x,0)`）と前置 `#` の関係が表にない | 中 |
| チートシート「宣言と式」 | guard の書き方の推奨（`len > 0` と `some at(...,0)`）の使い分けがない | 低 |
| チートシート「有限列」 | 「要素が列に含まれるか」の書き方（`t in elements(line)`）が表にない。段落を探す必要があった | 中 |
| チートシート「固定の設定・変化する状態」 | `Client -> one Nat` の全キーを1つの値に代入する書き方（`Client -> 0`）が init でも update でも説明されていない。例ファイルにしかない | 高 |
| `scope` の説明 | enum だけのモデルで `scope 型 = n` が不要か書かれていない | 低 |
| 公平性 | 引数なし操作で、値を変えない実行（全員0の `tick`）が `weak` にどう効くかの例がない | 中 |
| 課題全般 | `behavior` に guard を省けることが本文で明言されていない（`toggle` 例のみ） | 中 |

## 3. 変更提案

- **資料**（チートシート「固定の設定・変化する状態」）
  - before: `初期値は init { attempts = 0, online = true }`
  - after: `初期値は init { attempts = 0, online = true }。キーごとの整数 var used: Client -> one Nat は、全員を同じ値にするとき init でも update でも used = Client -> 0、一人だけ変えるときは used ++ c -> (c.used + 1) と書く。`
- **資料**（チートシート「有限列」の表）
  - before: `… len(log)、at(log, 0)、elements(log)`
  - after: `… elements(log)。含まれるか t in elements(log)、重複がないか #elements(log) = len(log)`
- **資料**（演算子の結合の強さ）
  - before: 表の1行目が `.`（join）
  - after: 0行目に「関数呼び出し `f(x)` と括弧。`#elements(x)` は `#(elements(x))`」を追加
- **資料**（宣言と式）
  - before: なし
  - after: `guard を省いた behavior はいつでも有効。値を変えない実行は公平性の上では起きたと数えない。`
- **診断**: guard なしで `+` により `lone` 違反が起きうるとき、`Declarations` の witness に加えて「この代入の前に `no s.booked` などの guard が必要」と代入位置を指す提案を出す。
  - before: `declaration_violation`
  - after: `declaration_violation at booked = booked + s -> c: 'booked' may get two values for one key; add a guard like 'no s.booked' or use '++'`
- **構文**: 列の所属に `t in line` を許す（`elements` を暗黙に適用）。
  - before: `t not in elements(line)`
  - after: `t not in line`
