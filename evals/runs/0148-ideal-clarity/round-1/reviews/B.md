# 代理読み手 B のレビュー（round 1）

読み手像: 形式手法を使ったことのない、TypeScript / Go の業務バックエンド開発者。集合論の記法には不慣れ。
読んだ資料: `docs/ideal-tutorial.md`、`crates/idealis-model/CHEATSHEET.md`、`docs/specification.md`、`docs/using-models.md`、`examples/model-patterns/README.md` と `retry/`・`outbox/`・`semaphore/` の例、クイズの `.ideal`。

## わかりにくい点

### B-1 多重度に反する更新が起きたときの扱いが書かれていない（high）

- 場所: CHEATSHEET「宣言と式」の多重度の行、「一つの操作内で更新値を選ぶ」の `++` の段落（「多重度は代入先で検査する」）。クイズ Q4。
- 読み違え: `effects: Request -> lone Effect` に `request -> Duplicate` を足すと1キーに2値が入る。業務コードの感覚では「型注釈があるので代入時に例外」か「DB の UNIQUE 制約違反でトランザクションが失敗（= その操作は起きない）」のどちらかを想像する。資料には「代入先で検査する」とだけあり、その結果が (1) 性質の `violated` になるのか、(2) その遷移を捨てるのか、(3) 判定とは別の診断（`Scope` のような組み込み診断）になるのか、(4) 静的エラーなのかが**資料に書かれていない**。整数範囲と列の最大長については `Scope` 診断の記述があるが、多重度が同じ扱いかは推測するしかない。Q4 は (c) と推測したが確信はない。
- 影響: guard の書き漏れを検査器が見つけてくれるのか、黙って無視するのかが分からないと、`holds` を信用できない。

### B-2 条件や代入の区切りが空白・カンマ・改行で揺れていて、どこで式が終わるか読めない（high）

- 場所: CHEATSHEET「宣言と式」の Locking 例 `guard { a in l.authorized no l.holder }`、Service 例 `update { waiting = waiting - c served = served + c }`、クイズ outbox の `init { no committed no pending ... offline = false }`、`guard { not offline request in pending request not in sent }`。一方 semaphore は `guard { client != Owner, no client.held, ... }` とカンマ。
- 読み違え: `waiting - c served = served + c` は初見で `waiting - (c served)` や `(waiting - c) served` と読みそうになった。`not offline request in pending` は `not (offline request in pending)` なのか `(not offline) and (request in pending)` なのか、`not` の結合範囲が**資料に書かれていない**。CHEATSHEET の「次の条件が括弧で始まるとき、前の名前に続く呼び出しと区別できる」という一文は、逆に「区切りを書かないと呼び出しと誤解される場合がある」ことを示していて不安になる。
- 影響: 1行に複数条件を並べた例が多いので、全モデルの読解速度に効く。

### B-3 `scope steps` の意味と、`unreachable` / `holds` がどこまでの保証かが検査器ごとに分からない（high）

- 場所: チュートリアル「検査して、反例を読む」（`--sat-steps`、「`unreachable` はその上限内での未発見」）、CHEATSHEET「値を扱う」末尾（「従来の `scope steps = N` も SAT の設定として読める」）、Shipment / Service 例の `scope steps = 4`、クイズの `steps = 9` / `steps = 12`。
- 読み違え: `scope steps = 9` を見ると「9手までしか探さない」と読む。では参照評価器（reference）や時相検査（rprob）の `holds` / `unreachable` も9手以内の結果なのか、状態空間を全部探した結果なのかが**資料に書かれていない**。CHEATSHEET 冒頭の「`bounded` は指定スコープ内の結果」「`unknown` は未確定」も、どの出力のどのフィールドに出るのか、`steps` が `bounded` の原因になるのかが分からない。Q7 は「どんな長さでも到達しない」と読めたので答えられたが、到達に10手必要なモデルなら判定を予測できない。
- 影響: CI で `--expect unreachable` を使うときに、その合格が何を保証するかを説明できない。

### B-4 公平性の意味（止まり続けてよいか、`(*)` の有無、`fairness` と `with` の関係）が散らばっている（high）

- 場所: チュートリアル「『貸出中なら、いずれ返却される』を書く」、CHEATSHEET「進行性と公平性」、クイズ Q6・Q8・Q9・Q10。
- 読み違え:
  - 公平性のない操作は「実行しなくてもよい」、さらに「何もせず永遠に止まってよい」（stuttering）という前提が、チュートリアルの反例の説明（「返却せず留まり続ける」）から間接的に読み取れるだけで、規則として**資料に書かれていない**。Q10 はここから推測した。
  - 逆に、公平性を課していない `crash` を無限回起こせることも明記がない。Q6 はそれを前提に答えた。
  - `weak send` と `weak send(*)` の違いは CHEATSHEET の `strong acquire` の段落でしか説明されず、チュートリアルの「実行可能なままに留まる引数の組について」は日本語として一度で読めなかった。
  - モデル直下の `fairness weak serve` と性質の `with { ... }` の関係（置き換え）は1文だけで、`with` のない `leads_to` は何を仮定するかを探す必要がある。
- 影響: 進行性の判定は直感と逆になりやすいのに、Q6（weak だと crash/restart の繰り返しで負ける）のような典型例が資料にない。

### B-5 `+` と `->` の優先順位、`+` が「追加」ではなく和集合であることが曖昧（medium）

- 場所: チュートリアルは `borrower + (c -> m)` と括弧付き、CHEATSHEET の Locking 例とクイズは `holder + l -> a`、`effects + request -> Posted` と括弧なし。クイズ Q3。
- 読み違え: 優先順位表が**資料に書かれていない**ので、`(effects + request) -> Posted` と読む可能性がある。また TS の `array.push` の感覚で「同じ組をもう一度足すと2件になる」「lone に反する」と考えやすく、Q3 で迷った。和集合なので同じ組を足しても変化しないことは、演算子表の「`A + B` 和」から推論はできるが、関係（Map のようなもの）に適用したときの具体例がない。
- 影響: retry 系の「再送しても変わらない」性質の読解に直結する。

### B-6 関係の操作（`++`、`withoutKeys`、`select`、`keys`）が演算子表になく、本文の段落に散っている（medium）

- 場所: CHEATSHEET「宣言と式」の演算子表、`++` は「一つの操作内で更新値を選ぶ」や自動保存の段落、`withoutKeys` は `select` の段落の中。クイズ semaphore の `held ++ client -> permits`、`withoutKeys(held, client)`。
- 読み違え: `held ++ client -> permits` で `permits` が空集合だったとき、その client の行を消すのか、何もしないのかが**資料に書かれていない**（「右辺に現れないタブの行は維持する」とあるので、右辺に現れない client の行も維持されると読める）。Map の `set` と考えるとどちらとも取れる。
- 影響: 演算子表だけ見て書き始める読み手は `++` の存在に気づかない。

### B-7 `#` が要素数と参照 ID の二つの意味を持つ（medium）

- 場所: CHEATSHEET の演算子表（`#A` 要素数）、`docs/specification.md`「名前で取り込む」（`var #inFlight: set Delivery`、「式で `#inFlight` と書くと集合の要素数になります」）。
- 読み違え: `#inFlight` が宣言では「ID 付きの名前」、式では「要素数」になる。`claim #AckAfterWrite holds` の `#` は ID。semaphore の `#(Permit - Client.held)` は要素数。同じ記号の意味が位置で変わる規則が初見では掴めない。
- 影響: 仕様ファイルとモデルを行き来する読み手が式を誤読する。

### B-8 `transition ... on B` の本体で、B の引数名や `before`/`after` のない式がどう解釈されるか（medium）

- 場所: チュートリアルの `ReturnKeepsRecord`、CHEATSHEET「性質の選び方」の `RetryPreservesEffect`（「`request` は `deliver(request: Request)` の引数」）。クイズ Q1・Q3・Q4。
- 読み違え: `request in before(receipts) implies unchanged(request.effects)` で、`request` は本体のどこでも使えるのか、`unchanged` の中の `request.effects` は前後どちらの `effects` と結合するのか（両方）を確信するのに時間がかかった。`before`/`after` を書かない状態変数（たとえば `invariant` のように `receipts` と書く）が transition 内で許されるか、許されるならどちらの時点かは**資料に書かれていない**。
- 影響: transition は業務開発者にとって一番「テストの assert」に近く書きたくなる性質なので、規則を短く明示してほしい。

### B-9 同じものに複数の書き方・拡張子がある（low）

- 場所: CHEATSHEET 冒頭のコマンド表は `model.model`、チュートリアルは `library.ideal`、「実行と構文の変更」は `.model` に保存。`sig` と `entity`、`behavior` と旧表記 `action`、`set Nat` の `union(pending, x)` と集合の `+`。
- 読み違え: `.model` と `.ideal` が別物か、`union` と `+` で意味が違うのか（`Nat` 集合だけ `+` が算術になる？）を疑った。CHEATSHEET の「整数の `+` と `-` は単一の値の算術に使う」で `+` の意味が型で変わると知ったが、`#A + 1` のような混在で迷いそう。
- 影響: 小さいが、検索や写経のたびに引っかかる。

### B-10 `Bool` の変数をそのまま条件に書けること、`if ... else if ...` の連鎖が説明されていない（low）

- 場所: クイズ outbox の `var offline: one Bool`、`guard { not offline ... }`、semaphore の `let permits = if { ... } then free else if { ... } then Left else Right`。
- 読み違え: `not offline` が `offline = false` と同じか、`else if` が書けるのかは例から推測した。**資料に書かれていない**。
- 影響: 推測は当たりやすいが、資料だけで書こうとすると試行錯誤になる。

## 提案

### P-1 多重度違反の扱いを1節にまとめ、診断名を固定する（対象: B-1、種類: 資料 / 診断）

- 変更前（CHEATSHEET）: 「右辺に同じキーの値が複数あればすべて残り、多重度は代入先で検査する。」
- 変更後: 「性質と組み込み診断」の節を追加し、表で並べる。

  | 起きたこと | 結果 |
  | --- | --- |
  | 整数が `scope Int` を外れた | 組み込み診断 `Scope`。`witness model Scope` で経路を取れる |
  | 列が `max` を超えた | 同上 |
  | `lone` / `one` の関係に2値を代入した | （実際の挙動を記載。例: `Scope` と同じく診断し、その状態からは探索しない／性質の判定は …） |

  あわせて retry に `Duplicate` を足す例を「guard を書き忘れるとこうなる」として載せ、出力 JSON の該当フィールドを示す。
- 互換性: 資料のみなら影響なし。診断名を新設する場合は既存の JSON 出力に項目が増える。

### P-2 条件の区切りをカンマか改行に寄せ、`not` の範囲を明記する（対象: B-2、種類: 資料 / 診断 / 構文の変更）

- 変更前: `guard { not offline request in pending request not in sent }`、`update { waiting = waiting - c served = served + c }`
- 変更後（資料と例の書き方）:

  ```ideal
  guard { not offline, request in pending, request not in sent }
  update {
    waiting = waiting - c
    served = served + c
  }
  ```

  CHEATSHEET に「ブロック内の条件・代入は改行かカンマで区切る。`not` は直後の1条件だけにかかる」と1行で書く。将来的には、1行に空白区切りで複数の条件や代入を並べたときに formatter / lint で警告する。
- 互換性: 資料と例の書き換えだけなら影響なし。空白区切りを禁止すると既存モデル（outbox、retry、Service 例など）が壊れるので、まず警告と自動整形から始める。

### P-3 `steps` と判定の保証範囲を検査器ごとの表にする（対象: B-3、種類: 資料 / 診断）

- 変更前: 「従来の `scope steps = N` も SAT の設定として読める。」（参照評価器や rprob との関係は書かれていない）
- 変更後:

  | 検査器 | `steps` の効き方 | `holds` / `unreachable` の意味 | 打ち切り時 |
  | --- | --- | --- | --- |
  | reference | （実際の挙動） | 到達可能な全状態を探した | `unknown` / `coverage: bounded` |
  | sat | 経路長の上限 | その長さ以内で未発見 | — |
  | rprob | （実際の挙動） | … | … |

  判定 JSON の例（`verdict` と `coverage` が並んだもの）を1つ載せる。さらに、`unreachable` が steps 上限による場合は判定文字列自体を区別するか、`coverage: bounded` を必ず併記する診断にする。
- 互換性: 資料のみなら影響なし。判定の出し分けを変えると CI の `--expect` に影響する。

### P-4 公平性の「既定の前提」を3行で書き、weak/strong の典型反例を載せる（対象: B-4、種類: 資料）

- 変更前（チュートリアル）: 「`weak giveBack(*)` は、実行可能なままに留まる引数の組について、返却がいずれ実行されるという仮定です。」
- 変更後:
  - 「公平性を課していない操作は、何度でも起きてよく、一度も起きなくてもよい。どの操作も起きずに止まり続ける実行も含む。」
  - 「`weak op(*)`: ある引数で `op` が**ずっと**有効なら、いずれその引数で実行される。`weak op`: 引数を問わず、どれか一つが実行される。」
  - 「`strong op(*)`: ある引数で `op` が**何度も**有効になるなら、いずれ実行される。」
  - outbox の例で「crash/restart を繰り返すと `send` は有効と無効を行き来するので weak では足りず strong が要る」を示す（Q6 の内容そのもの）。
  - `with` がない性質は、モデル直下の `fairness` 宣言を使い、それもなければ公平性なし、と明記する。
- 互換性: なし。

### P-5 演算子の優先順位表を置き、関係への `+` を Map の言葉で説明する（対象: B-5、種類: 資料 / 診断）

- 変更前: 演算子表に優先順位なし。`holder + l -> a` と `borrower + (c -> m)` が混在。
- 変更後: 「`->` は `+` `-` より強く結合する（`holder + l -> a` は `holder + (l -> a)`）」などの優先順位表を追加し、例は括弧付きに統一する。関係については「`r + (k -> v)` は組の集合の和。同じ組が既にあれば変わらない。キー `k` に別の値がある場合は値が2つになる（上書きは `++`）」と書く。
- 互換性: 資料のみ。括弧の統一は意味を変えない。

### P-6 関係・集合・列の関数を一つの表にまとめる（対象: B-6、種類: 資料）

- 変更前: `++`、`withoutKeys`、`keys`、`select`、`union`/`difference` が本文の段落に散在。
- 変更後: 「関係を Map として扱う」表を追加。

  | 書き方 | Map での意味 | 空の右辺 |
  | --- | --- | --- |
  | `k.r` | `get(k)`（集合で返る） | — |
  | `r ++ (k -> v)` | `set(k, v)`（k の既存の行を置換） | （`v` が空のとき k の行を消すか保つかを明記） |
  | `withoutKeys(r, ks)` | `delete` を ks 全部に | 変化なし |
  | `keys(r)` | `keys()` | 空集合 |
- 互換性: なし。

### P-7 `#` の二義を解消する（対象: B-7、種類: 資料 / 構文の変更）

- 変更前: `var #inFlight: set Delivery` と、式中の `#inFlight`（要素数）。
- 変更後（資料）: specification.md に「宣言と仕様での `#name` は ID 参照。式中の `#e` は常に要素数で、ID 参照にはならない」と並べて書く。構文を変えるなら要素数を `count(e)` / `size(e)` でも書けるようにし、式中の `#name` には lint で `count` を勧める。
- 互換性: `count(e)` の追加は後方互換。`#e` の廃止は既存モデルの多くに影響するので行わず、別名の追加に留める。

### P-8 transition の本体で使える名前と時点の規則を明記する（対象: B-8、種類: 資料 / 診断）

- 変更前: 「`request` は `deliver(request: Request)` の引数。」
- 変更後: 「`transition 名前 on B { ... }` の本体では B の引数名を使える。状態変数は必ず `before(...)` か `after(...)` で囲む。`unchanged(e)` は `before(e) = after(e)` で、`e` に含まれる引数は両方の時点で同じ値。」状態変数を裸で書いた場合は、その旨の型エラーを出す（現状の挙動に合わせて記載）。
- 互換性: 資料のみなら影響なし。

### P-9 拡張子と別名を1か所で整理する（対象: B-9、種類: 資料）

- 変更前: CHEATSHEET のコマンドは `model.model`、チュートリアルは `library.ideal`。
- 変更後: CHEATSHEET のコマンド例を `model.ideal` に揃え、冒頭に「`.model` は旧拡張子で同じ文法」「`sig` = 説明なしの `entity`」「`action` は旧表記」「`union`/`difference` は `Nat` 集合用で、atom の集合は `+` `-`」の対応表を置く。
- 互換性: なし。

### P-10 `Bool` の条件と `else if` を値の表に加える（対象: B-10、種類: 資料）

- 変更前: 値の表に `Bool` の型名だけ。
- 変更後: 「`var offline: one Bool` は条件にそのまま書ける（`not offline` は `offline = false`）。`if { a } then x else if { b } then y else z` と連鎖できる」を値の表に1行ずつ追加。
- 互換性: なし。
