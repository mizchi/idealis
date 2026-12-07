# 代理読み手 A のレビュー（TLA+ / Alloy 利用者）

読んだ資料: `docs/ideal-tutorial.md`、`crates/idealis-model/CHEATSHEET.md`、`docs/specification.md`、`docs/using-models.md`、`examples/model-patterns/README.md` と retry / outbox / semaphore の `.ideal`、クイズの `.ideal` と `questions.md`。

## わかりにくい点

### A-1 多重度に反する更新の扱いが書かれていない（high）

- 場所: チートシート「一つの操作内で更新値を選ぶ」の `++` の段落（「多重度は代入先で検査する」）、「宣言と式」の多重度の行。クイズ Q4（`retry-duplicate.ideal`）。
- 読み違え: `var effects: Request -> lone Effect` に `request -> Duplicate` を足して2値にする更新について、(1) Alloy の fact のように遷移が存在しないものとして捨てる、(2) TLA+ の TypeOK のように状態は作られて違反として報告する、(3) `Scope` と同様の組み込み診断が付く、(4) 静的に拒否する、のどれか資料から決められなかった。「検査する」は検査した結果どうなるかを述べていない。(1) なら `transition` は前提のない遷移を見ないので黙って `holds` になり、AGENTS.md の「成立していない検査を合格させない」方針と衝突しうる。資料に書かれていない。
- Q4 は (b) と推測したが根拠は弱い。

### A-2 公平性の意味論（stutter、未指定の操作、`(*)` の有無）が不足（high）

- 場所: チートシート「進行性と公平性」、チュートリアル「『貸出中なら、いずれ返却される』を書く」。Q6・Q8・Q9・Q10。
- 読み違え:
  - 無限の stutter（何も起きない遷移）が実行として許されるかが書かれていない。Q10 の反例は「grant が有効なまま止まり続ける」実行に依存する。TLA+ と同じだと推測したが、資料に書かれていない。
  - `with` に挙げていない操作（`crash`、`enqueue`）は無公平で、無限に繰り返してもよいのか、ただ強制されないだけなのか。読み手は前者と推測するしかない。
  - `weak restart` と `strong send(*)` のように `(*)` の有無が混在する。チートシートは `strong acquire`（グループ）と `strong acquire(*)`（引数の組ごと）の違いを1文で述べるだけで、引数のない操作で `(*)` を付けるべきか、weak 側でもグループ/組の区別があるのかが読めない。
  - 「`with` は既定の公平性を置き換える」とあるが、`fairness` 宣言がないファイルの既定が「なし」であることは推測。

### A-3 `scope steps` と判定の範囲の関係が検査器ごとにばらばら（high）

- 場所: チュートリアル「検査して、反例を読む」、チートシート「値を扱う」末尾（「従来の `scope steps = N` も SAT の設定として読める」）。
- 読み違え: `steps` が SAT の経路長だけを決めるのか、参照評価器・明示探索・`leads_to`（rprob/TLA+）の探索深さも制限するのかがわからない。Q7 の `unreachable` が「steps = 9 内で未発見」なのか「完全探索で到達しない」なのか、出力の `bounded` / `coverage` とどう対応するのかも書かれていない。時相性質に `steps` を付けた場合（outbox は `steps = 9`、semaphore は `steps = 12`）に lasso の長さを制限するのかも不明。資料に書かれていない。

### A-4 条件と代入の区切りが空白・改行・カンマ・`and` の4通りあり、境界の規則がない（high）

- 場所: チートシート「宣言と式」の `fact`/`init` の段落、各例。
- 読み違え: `init { no committed no pending ... offline = false }` や `update { committed = committed + request pending = pending + request }` のように区切りなしで並ぶ。`committed + request pending` が「`request` と `pending` の並置」ではなく新しい代入の始まりであることを、読み手は `=` の位置から逆算するしかない。チートシートは「次の条件が括弧で始まるとき、前の名前に続く呼び出しと区別できる」と書くが、これは区切りを省略したときに曖昧さが生じることを認めているだけで、どこで文が切れるかの規則（改行は区切りか、`no`/`not`/`some` は常に文頭か等）がない。semaphore はカンマ、outbox は空白、チュートリアルは改行とカンマで、同じリポジトリ内で揺れている。

### A-5 演算子の優先順位表がない（medium）

- 場所: チートシート「集合と関係の演算」。チュートリアルの `borrower + (c -> m)` とクイズの `effects + request -> Posted`。
- 読み違え: チュートリアルは括弧を付け、チートシートと例は付けない。`->` が `+`/`-` より強く結合することは推測した。`iff` と `implies` の相対順位だけが文章で書かれ、`.`、`->`、`&`、`+`、`in`、`not`、`and`、`or` の順位はどこにもない。`if ... then A else if ... then B else C` の結合や、`if` 式の `else` 側がどこまで続くかも書かれていない。

### A-6 `unchanged` と前後位相の規則がまとまっていない（medium）

- 場所: チートシート「性質の選び方」、`transition ... on deliver` の例、`let candidate` の例。
- 読み違え: `unchanged(request.effects)` で引数 `request` は位相を持たず、`effects` だけが before/after になると読んだが、「操作の引数は位相を持たない」という規則は書かれておらず、`let` の例の「束縛名は `before(...)` の外に置く」から類推した。`unchanged` は「試作構文」とあり、使ってよいのか不安が残る。`on` のない `transition` が全操作を対象にするのか、stutter を含むのかも書かれていない。

### A-7 `+` と `++` と集合・関係の同一視（medium）

- 場所: チートシート「一つの操作内で更新値を選ぶ」の `loaded ++ tab -> version`、semaphore の `held ++ client -> permits`。
- 読み違え: `++` は Alloy の override と読めるが、右辺が集合（`client -> {Left, Right}`）のとき「右辺に同じキーの値が複数あればすべて残り」とあるので複数行で置き換わると理解した。`+` が多重集合ではなく集合和であること（Q3 の判断の根拠）は Alloy の知識で補った。資料には「和」とだけある。

### A-8 Bool 変数の書き方（low）

- 場所: outbox 例 `var offline: one Bool`、`not offline`、`offline = true`。
- 読み違え: Bool 値をそのまま条件として書けること、`true`/`false` リテラルがあることがチートシートの型表にない。Alloy では Bool はライブラリで、式として使えないので戸惑う。

### A-9 判定の語彙と期待値（low）

- 場所: チュートリアル、チートシート冒頭、using-models の終了コード。
- 読み違え: `holds`/`violated`/`reachable`/`unreachable`/`unknown`/`bounded` に加え、using-models の `complete`/`bounded`/`empty`、law の `matched`/`mismatch`/`invalid`/`unsupported` があり、どれがどの層の判定かを一覧した表がない。`leads_to` の判定が `holds`/`violated` であることもクイズで初めて確定した。

### A-10 `rel` と `fact` の数値の比較（low）

- 場所: semaphore 例の `rel weight: Client -> one Nat`、`fact { Owner.weight = 1 }`、`#(client.held) = client.weight`。
- 読み違え: `Owner.weight` は join で得た集合のはずが、整数と比較できる。`one` のときは単一値として扱うと推測した。チートシートには `lone` の値の比較に `some` を先に書く規則はあるが、`one` の場合は書かれていない。

## 提案

### P-1 多重度違反の扱いを資料に明記し、黙って遷移を捨てる場合は診断を出す（対象: A-1）

- 種類: 資料 + 診断
- 変更前（チートシート）: 「右辺に同じキーの値が複数あればすべて残り、多重度は代入先で検査する。」
- 変更後: 「代入結果が宣言の多重度（`lone` で2値など）に反すると、その遷移は〔起きない／`Multiplicity` 違反として操作列付きで報告される〕。`transition` の前提に関わる操作が多重度で捨てられた場合、検査結果に `multiplicity_pruned` を付ける。」と、実際の挙動を1文で書き、`retry-duplicate` 相当の最小例と判定を載せる。
- 互換性: 資料のみなら影響なし。診断の追加は既存の判定を変えず出力のフィールドが増える。

### P-2 公平性の意味論を TLA+ との対応表で書く（対象: A-2）

- 種類: 資料
- 変更後の例:

  | `.ideal`               | TLA+ での意味                                        |
  | ---------------------- | ---------------------------------------------------- |
  | （仮定なし）           | stutter を無限に許す。`with` にない操作は無公平      |
  | `weak a`               | `WF_vars(\E args: a(args))`                          |
  | `weak a(*)`            | 各引数の組 `x` について `WF_vars(a(x))`              |
  | `strong a` / `a(*)`    | 同様に `SF`                                          |

  「引数のない操作では `a` と `a(*)` は同じ」も明記する。
- 互換性: なし。

### P-3 `steps` の効く範囲を検査器ごとの表にし、`unreachable` の出力に完全/有界を必ず添える（対象: A-3, A-9）

- 種類: 資料 + 診断
- 変更前: 「従来の `scope steps = N` も SAT の設定として読める。」
- 変更後: 検査器（reference / explicit / sat / rprob）ごとに「`steps` を使うか」「結果が完全探索か有界か」を表で示し、判定 JSON の `coverage` がどの値なら `unreachable`/`holds` を証明として読めるかを1行添える。可能なら `unreachable (bounded: steps=9)` のように判定文字列にも範囲を出す。
- 互換性: 資料は影響なし。判定文字列の変更は CI の `--expect` に影響するので、別フィールドで出すほうが安全。

### P-4 文の区切り規則を明文化し、formatter と lint で1種類に寄せる（対象: A-4）

- 種類: 資料 + 診断（lint）
- 変更前: `update { committed = committed + request pending = pending + request }`
- 変更後（推奨形）:

  ```ideal
  update {
    committed = committed + request
    pending = pending + request
  }
  ```

  資料に「ブロック内の文は改行かカンマで区切る。空白だけで続けた場合は `=` やキーワード（`no`/`not`/`some`/`all`）の位置で切る」と規則を書く。1行に区切りなしで複数文を置いた場合に lint の警告を出す。
- 互換性: lint 警告のみなら既存モデルは通る。区切りを必須にする構文変更は、quiz と多数の例（outbox ほか）を書き換える必要があるので避ける。

### P-5 演算子の優先順位表を追加し、例の `->` と `+` の混在には括弧を付ける（対象: A-5, A-7）

- 種類: 資料
- 変更後: チートシートに「強い順: `.` / `->` / `&` / `++` / `+` `-` / `#` / 比較 `in` `=` / `not` / `and` / `or` / `implies` / `iff`」のような表（実際の順位で）を置く。`+` は集合和で重複を持たないことと、`++` は左辺のキーの行を右辺で置き換えることを、それぞれ1文で書く。
- 互換性: なし。

### P-6 前後位相の規則を一か所にまとめる（対象: A-6）

- 種類: 資料
- 変更後: 「`transition` では、状態変数は `before(...)`/`after(...)` で位相を指定する。操作の引数と `let` の束縛名は位相を持たない。`unchanged(e)` は `e` 内の状態変数だけを前後で比較する。`on` を省くと全操作の各遷移が対象で、stutter は含まない（実際の挙動で）。」
- 互換性: なし。`unchanged` を試作から正式な構文と扱うなら、その旨も書く。

### P-7 型表に Bool の使い方と単一値の比較規則を加える（対象: A-8, A-10）

- 種類: 資料
- 変更後: 型表の Bool の行に「`true`/`false`。`one Bool` の変数はそのまま条件に書ける（`not offline`）」と追記。`one` の関係の join は単一値として比較でき、`lone` は `some` の確認が要る、と対で書く。
- 互換性: なし。

### P-8 判定の語彙を層ごとの一覧表にする（対象: A-9）

- 種類: 資料
- 変更後: 「性質の判定（holds/violated/reachable/unreachable）」「探索の完了度（complete/bounded/unknown/empty）」「例の照合（matched/mismatch/invalid/unsupported）」を1つの表にし、どのコマンドがどれを返すか、終了コードを並べる。
- 互換性: なし。
