# レビュー A（TLA+ / Alloy 経験者、資料のみで記述）

## 1. 課題ごとの迷いと決め方

### V1 queue
- 規則→guard/update: 「2枚まで」→ `len(line) < 2`。「同じ券は2度並ばない・呼ばれた券は並べない」→ `t not in elements(line), t not in served`。`serve` は `some at(line, 0)` を guard にし、`served + at(line, 0)` と `tail(line)`。`leave` は `t in elements(line)` を guard にし `removeAll(line, t)`。served は触らないので再度並べる。
- 根拠: CHEATSHEET「有限列」の行（`elements(log)`、`no served & elements(log)`、`#elements(log) = len(log)`）、`guard { some at(log, 0) }` の段落、`rotate-queue.ideal`、`backpressure/channel.ideal` の `removeAll`。
- 迷い: `leave` に `removeAt` と `removeAll` のどちらを使うか。重複がない前提なら同じだが、「残りの順は変えない」の保証が明記されているのは `removeAll`（「残りの順序と重複を保つ」）なのでこちらにした。`at` が `lone` を返す値を `+` に渡してよいかは、rotate-queue の `append(…, at(pending, 0))` からの類推（推測）。

### V2 seats
- `held`/`booked` は `Seat -> lone Customer`（チュートリアルの `borrower` と同形）。
- hold: 「押さえも予約もない席」→ `no s.held, no s.booked`。「一人1席、予約は数えない」→ `no held.c`（確定で押さえが消えるので予約は自然に数から外れる）。
- confirm: `c in s.held` → `held - s -> c`、`booked ++ s -> c`。
- release: `some s.held` → `held - s -> Customer`（CHEATSHEET「型の全体」の行をそのまま使用）。
- 性質: `no keys(held) & keys(booked)`、`all c | lone held.c`、`some c | booked.c = Seat`（同じ行の例 `booked.c = Seat` をそのまま使った）。
- 迷い: `no keys(held) & keys(booked)` が `no (… & …)` と読まれるかを結合表（`no` は7、`&` は4）で確認した。`scope` に enum しかないとき `scope steps = 6` 単独で書けるかは Shipment 例を根拠にした。

### V3 quota
- `used: Client -> one Nat`、`init { used = Client -> 0 }`。request: `c.used < 2` → `used ++ c -> (c.used + 1)`（multi-stream.ideal と同形）。tick は guard なし（CHEATSHEET「`guard` のない操作」）。
- 公平性: CHEATSHEET「公平性」の段落にこの課題とほぼ同じ文（`with { weak tick }` で holds、`with {}` で violated）があり、そのまま採用した。`NoFairness` はモデルに `fairness` がないので `with` を省いても同じだが、意図を明示するため `with {}` と書いた。
- 迷い: `request` に公平性を付けなくてよいか。前件が成立している間 `request(A)` は無効で、`tick` だけで後件に届くので不要と判断した。

## 2. 資料の不明点

| 場所 | 迷ったこと | 重要度 |
|---|---|---|
| CHEATSHEET「有限列」 | `removeAt` と `removeAll` で残りの順序が保たれるかの記述が別々の段落に散っている。`removeAt` 側は順序に言及がない | 中 |
| CHEATSHEET「有限列」/ `at` | `at` の結果（lone）を集合演算 `+` にそのまま渡せるかが明示されていない。`append` の例のみ | 中 |
| CHEATSHEET「宣言と式」 | 二項関係の逆向き join（`held.c`）が `lone` 宣言下でも集合を返すことは join の段落から推測するしかない | 低 |
| CHEATSHEET `scope` | enum だけのモデルで `scope steps = N` 単独行が正式に書けるかが例（Shipment）頼み | 低 |
| CHEATSHEET 公平性 | 課題 V3 の答えがほぼそのまま本文に載っている。読み手が理由を理解したかを測れない | 低（評価設計） |
| tasks.md V2 | 「予約済みの席は押さえの数に入らない」が、確定で押さえが消える設計なら自明なのか、別の数え方を要求しているのか読み取りにくい | 中 |

## 3. 変更提案

- 資料: CHEATSHEET「有限列」の行に順序の保証を集約する。
  - before: `removeAt(log, 1)`、`removeAll(log, ids)`
  - after: `removeAt(log, 1)`（範囲外なら列を保つ）、`removeAll(log, ids)`（どちらも残りの順序を保つ）
- 資料: `at` の段落に集合演算の例を足す。
  - before: 「`guard { some at(log, 0) }` を置くと、`update` の `let first = at(log, 0)` を単一の値として扱える。」
  - after: 同文に「`served = served + at(line, 0)` のように集合へ加える場合も同じ guard を置く。」を追記。
- 資料: join の段落に lone 関係の逆向き例を追加。
  - before: 「`memberOf.Admin` は `Admin` に属する利用者の集合」
  - after: 「…の集合。`held: Seat -> lone Customer` でも `held.c` は `c` が押さえる席の集合で、`lone held.c` で一人1席を書ける。」
- 診断: `scope` に `steps` しかないモデルで参照評価器を使ったとき「`steps` は SAT 以外では使わない」という情報診断を出す。
  - before: （診断なし）
  - after: `info: scope steps is read only by --checker sat`
- 構文: `removeAt` / `removeAll` に加え、値を1つ除く `remove(log, t)` の別名があれば「抜ける」規則を直訳できる。
  - before: `line = removeAll(line, t)`
  - after: `line = remove(line, t)`（最初の一致を除く。残りの順序を保つ）
