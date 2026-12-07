# 代理読み手 B のレビュー（round 2）

人物像: 形式手法を使ったことがない業務アプリ（TypeScript / Go）のバックエンド開発者。集合論の記法には慣れていない。

読んだもの: `docs/ideal-tutorial.md`、`crates/idealis-model/CHEATSHEET.md`、`docs/specification.md`、`docs/using-models.md`、`examples/model-patterns/README.md`（該当節）、`examples/model-patterns/semaphore/README.md`、`semaphore/weighted-fifo.ideal`、`outbox/delivery.ideal`、クイズのモデルと `questions.md`。

## わかりにくい点

### B-1 同じ `lone` でも、宣言に書くと「holds + 診断」、invariant に書くと `violated` になる（high）

- 場所: チートシート「宣言に反する更新」、チュートリアル「貸出モデルを書く」の最終段落、クイズ `retry-duplicate.ideal` と `semaphore-no-capacity.ideal`
- 読み違え: `var effects: Request -> lone Effect` の `lone` に反する更新（Q4）は、探索を打ち切って他の判定は `holds` のまま診断が付く。一方 `invariant EachPermitHasOneHolder { all p: Permit | lone held.p }`（Q11）は普通に `violated` になる。TypeScript の感覚では型宣言の制約違反のほうが「重い」エラーなので、宣言違反こそ `violated` か静的エラー（Q4 の選択肢 (a) や (d)）と読みやすい。資料を最後まで読めば (c) に辿り着くが、チュートリアルでは1文で触れているだけで、「CI で `--expect holds` を付けたときに診断付きの holds が合格になるか」は資料に書かれていない。
- また、診断が付く検査器は「参照評価器と rprob」と書かれているが、SAT や explicit で同じモデルを検査したとき違反した遷移をどう扱うか、診断が付くかは資料に書かれていない。

### B-2 1行に並べた条件・代入の境目が見た目でわからない（high）

- 場所: チートシート「条件と代入の区切り」、クイズ `outbox*.ideal` の `guard { not offline request in pending request not in sent }`、`update { offline = true sent = none }`、`init { ... no duplicated offline = false }`
- 読み違え: 区切り記号なしで条件を並べるので、`not offline request in pending` が `not (offline request in pending)` のようにも見える。規則（`not` は直後の条件1つ、条件の終わりは次の字句が `+ ++ - & * -> .` でないところ）を知っていれば読めるが、空白で区切る言語に慣れていないと、1行を目で何度もパースし直すことになる。
- `=` は `guard` / `init` / `invariant` では比較、`update` では代入になる。`init { held = Owner -> Left }` と `update { held = held ++ ... }` が同じ見た目なので、`init` も代入だと誤解しやすい（`init` は条件ブロックなので、`init { offline = false or offline = true }` のような書き方もできるはずだと推測したが、資料に書かれていない）。

### B-3 公平性の weak / strong の違いを、断続的に有効になる操作に当てはめる例が足りない（high）

- 場所: チートシート「公平性」、クイズ `outbox-weak-send.ideal`（Q6）、`outbox-keep-sent.ideal`（Q8）
- 読み違え: 表の「有効であり続ける」と「有効になる機会が繰り返しある」の違いは文としては読めるが、「crash と restart の反復で send が有効と無効を行き来する」状況に当てはめるには推論が要る。さらにこの推論には「`with` にない crash が無限に繰り返されてもよい」という前提が要る。これは「with に挙げていない操作には仮定がない」からは読み取れるが、反例の形（crash → restart → crash … のループ）として示されていない。
- 「何もしない遷移は、有効の判定に数えない」は、何を指しているのか（stutter？ guard は真だが状態が変わらない操作？）わからなかった。

### B-4 クイズや例で、どの検査器の判定かと `scope steps` の効き方が結び付かない（medium）

- 場所: チートシート「`scope steps` が効く検査器」、クイズ全体（`scope steps = 6/9/12`）、チュートリアル「検査して、反例を読む」
- 読み違え: モデルに `steps = 9` が書いてあると、「9状態以内で探索した結果」と読みがち。資料では SAT だけが読み、参照評価器などは無視するとあるが、モデル内に書いた設定が検査器によって無視されることは直感に反する。`questions.md` も検査器を指定していないので、`leads_to` は rprob、`invariant` は参照評価器だと推測して答えた。SAT で `steps` が足りないとき `reachable` が `unreachable`（bounded）になり得ることも考えると、問いの答えが検査器に依存する。

### B-5 関係への `+` で、既にある組を足しても変化しないことが明記されていない（medium）

- 場所: チートシート「演算子の結合の強さ」直後の段落、チュートリアル「関係への `+` は和集合」、クイズ `retry-union.ideal`（Q3）
- 読み違え: 「同じキーの値を置き換えずに加える」「`lone` に反する」という説明が先に来るので、`effects + request -> Posted` を2回実行すると要素が2つになる（配列への push や multiset のように）と読みやすい。和集合なので同じ組は1つのままという性質は、集合に慣れていれば自明だが、資料には書かれていない。Q3 は推論で `holds` と答えた。

### B-6 `one` / `some` / `no` / `lone` / `#` に複数の役割がある（medium）

- 場所: チートシート「宣言と式」「演算子の結合の強さ」、クイズ `semaphore.ideal` の `one (Permit - Client.held)`
- 読み違え: `one` は宣言の多重度（`var offline: one Bool`）、式の要素数の判定（`one (Permit - Client.held)`）、量化子（`one x: T | ...` があるのかは資料に書かれていない）の役割を持つ。`some` も多重度・存在判定・存在量化の3つ。表7「`no`、`some`、`one`、`lone`、`not`」は前置演算子の強さだけを示し、「`one e` は `#e = 1`」のような意味の対応表がない。`#` が要素数と参照の2つの意味を持つことは書かれているが、上と合わせると記号の意味が文脈頼りになる。

### B-7 join（`.`）の向きと、型名が全要素の集合を表すことの説明がない（medium）

- 場所: チートシート「集合と関係の演算」（`l.holder` join の1例のみ）、クイズ `semaphore.ideal` の `Client.held`、`held.p`、`outbox.ideal` の `delivered = Request`
- 読み違え: `c.borrower` はオブジェクトのプロパティ参照と同じ感覚で読めるが、`held.p`（右から join して「p を持つクライアント」）や `Client.held`（型名を左に置いて全クライアントの許可の和）はプロパティ参照の比喩が崩れる。型名 `Request` や `Permit` が式の中で「その型の全要素の集合」になることも、例からの推測でしか読めない（資料に書かれていない）。

### B-8 複数行にまたがる `let ... = if ... else if ...` の継続規則（low）

- 場所: クイズ `semaphore.ideal` の `grant`、チートシート「条件と代入の区切り」
- 読み違え: `update` の代入は改行で区切ると書かれているが、`let permits = if { ... } then free` の次の行の `else if ...` が同じ式の続きになる規則は、「条件の終わり」の字句リスト（`+ ++ - & * -> .`）に `else` が含まれていないため、規則からは導けない。また `then free`（集合）と `then Left`（1要素）を同じ `if` の腕に混ぜてよいこと、その型が何になるかは資料に書かれていない。

### B-9 transition の `request` がどこで束縛されるか（low）

- 場所: チートシート「性質の選び方」の `on deliver` の例、クイズ `retry.ideal` の `RetryPreservesEffect`
- 読み違え: `transition ... on deliver { request in before(receipts) ... }` の `request` が操作の引数を指すことは1文で説明されているが、`on` を付けない transition で引数名を使ったらどうなるか、`unchanged(request.effects)` の `request` に `before` / `after` が要らない理由（引数は時点によらない）は資料に書かれていない。

### B-10 コマンド例のファイル拡張子が `.model` と `.ideal` で揺れる（low）

- 場所: チートシート「目的からコマンドを選ぶ」（`model.model`）、チュートリアル（`library.ideal`）、チートシート「実行と構文の変更」（`shipment.model`）
- 読み違え: `.model` は別形式（旧形式や IR）なのかと迷う。

## 提案

### P-1（対象 B-1、種類: 資料 / 診断）

- 変更前（チートシート「宣言に反する更新」）: 「ほかの問いの判定（`holds`、`unreachable` など）は、違反しなかった状態と遷移だけで決まる。」
- 変更後: 宣言の多重度と invariant の対比表を追加する。

  | 書いた場所 | 例 | 違反したとき |
  | --- | --- | --- |
  | 宣言 | `var effects: Request -> lone Effect` | `Declarations` が `violated`。他の問いは `holds` のまま `declaration_violation` 付き |
  | invariant | `invariant { all r: Request \| lone r.effects }` | その invariant が `violated` |

  あわせて「`--expect holds` は `declaration_violation` 付きでも成功する／失敗する」の一文と、SAT・explicit の扱いを明記する。診断としては、`--expect holds` 時に `declaration_violation` が付いたら終了コードを非0にするオプション（例 `--deny-declaration-violation`）を加える。
- 互換性: 資料は影響なし。オプションは既定で無効にすれば既存の CI は変わらない。

### P-2（対象 B-2、種類: 診断 / 資料）

- 変更前: `guard { not offline request in pending request not in sent }`
- 変更後: 1行に2つ以上の条件や代入を書くときにカンマか改行を求める lint 警告を出す。`guard { not offline, request in pending, request not in sent }`、`update { offline = true, sent = none }` は `update` でカンマが誤りなので、代入は改行を推奨する書き方に統一して資料・例も揃える。
- 互換性: 警告のみなら既存モデルはそのまま通る。例を書き換える場合は期待値ファイルの更新が要る。

### P-3（対象 B-3、種類: 資料）

- 変更前: 公平性の表のみ。
- 変更後: 表の下に「断続的に有効になる操作」の小例を置く。

  ```text
  crash と restart が交互に起き続けると、send(r) は restart の後だけ有効になる。
  weak send(*)   → 有効であり続けないので、送らずに crash→restart を繰り返す実行が反例
  strong send(*) → 有効になる機会が繰り返しあるので、いずれ送られる
  ```

  「何もしない遷移」は「状態を変えない遷移（stutter）」のように用語を具体化する。
- 互換性: なし。

### P-4（対象 B-4、種類: 資料 / 構文の変更）

- 変更前: `scope Int = 0..2, steps = 12`
- 変更後: 短期的には `scope steps` の説明に「モデルに書いても SAT 以外は読まない」と冒頭で書き、クイズや例の README には検査器を併記する。長期的には `steps` を `sat { steps = 12 }` のような検査器名付きの設定に分ける。
- 互換性: 資料は影響なし。構文の変更は旧表記 `scope steps` を当面受理し、非推奨の警告を出す移行が必要。

### P-5（対象 B-5、種類: 資料）

- 変更前: 「関係への `+` は和集合で、同じキーの値を置き換えずに加える。」
- 変更後: 「関係への `+` は和集合で、同じキーの値を置き換えずに加える。既にある組を足しても組は増えない（`{r -> Posted} + (r -> Posted)` は `{r -> Posted}`）。」を加える。
- 互換性: なし。

### P-6（対象 B-6、種類: 資料）

- 変更前: 表7に `no`、`some`、`one`、`lone` が並ぶだけ。
- 変更後: 3つの役割を並べた表を追加する。

  | 語 | 宣言の多重度 | 式の判定 | 量化 |
  | --- | --- | --- | --- |
  | `some` | `-> some T`（1個以上） | `some e`（`#e >= 1`） | `some x: T \| 条件` |
  | `one` | `one Bool` | `one e`（`#e = 1`） | （あるなら記載） |
  | `lone` | `-> lone T` | `lone e`（`#e <= 1`） | （あるなら記載） |
  | `no` | なし | `no e`（`#e = 0`） | （あるなら記載） |
- 互換性: なし。

### P-7（対象 B-7、種類: 資料）

- 変更前: `l.holder` join のみ。
- 変更後: join の向きを3例で示す。`c.held`（c が持つ許可）、`held.p`（p を持つクライアント）、`Client.held`（誰かが持つ許可すべて）。あわせて「式の中の型名はその型の全要素の集合（`delivered = Request` は全要求が配送済み）」を明記する。
- 互換性: なし。

### P-8（対象 B-8、種類: 資料）

- 変更前: 「条件の終わりは、式の次の字句が `+ ++ - & * -> .` のどれでもないところ。」
- 変更後: 「`if` の `then` / `else` / `else if` は改行を挟んでも同じ式の続きとして読む。」と、腕の値が集合と単一の値で混ざる場合の型を追記する。
- 互換性: なし。

### P-9（対象 B-9、種類: 資料）

- 変更前: 「`request` は `deliver(request: Request)` の引数。」
- 変更後: 「`on 操作` を付けた transition では操作の引数名を使える。引数は1歩の間変わらないので `before` / `after` を付けない。`on` のない transition では引数名は使えない（使えるなら挙動を記載）。」
- 互換性: なし。

### P-10（対象 B-10、種類: 資料）

- 変更前: `idealis-check model.model --question 名前`
- 変更後: `idealis-check model.ideal --question 名前` に統一するか、`.model` が旧拡張子で同じ形式として読めることを冒頭に1文書く。
- 互換性: なし（`.model` を引き続き受理する限り）。
