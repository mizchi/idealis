# `.ideal` 初回利用のレビュー（writing5: V7・V8・V9）

書いたファイル: `out/C/refund.ideal`、`out/C/handover.ideal`、`out/C/intake/{types,front,worker,system}.ideal`。3つとも `bin/idealis-check` で終了コード 0、`fmt --check` も差分なし。

判定（reference 検査器、すべて `complete`）:

| モデル | 性質 | 判定 |
| --- | --- | --- |
| Refund | `WithinRefund` | holds |
| Refund | `FullRefund` | reachable（深さ 3） |
| Refund | `AmendedAfterPay` | reachable（深さ 2） |
| Handover | `HandoverMoves` / `HandoverKeepsOthers` | holds |
| Handover | `SloppyMoves` | violated（`expect violated` と書いた） |
| Handover | `Consistent` | violated（`sloppyHandover` が前の担当者の受け持ちを残すため。`expect violated` と書いた） |
| Intake | `InboxWasAccepted` | holds |
| Intake | `BothBusy` / `ProcessedTwice` | reachable |
| Intake | `left_OnlyFromInbox` / `right_OnlyFromInbox` | violated（受付・処理・取り下げの3手。部品の中に `expect violated` と書いた） |

## 1. 誤りの記録

### 作業中に出た誤り

**合計 0 件。** 3つのモデルは、最初に書いた版がそのまま構文と型の検査を通った。文法の正本と CHEATSHEET の「値を扱う」「同じ部品を二度つなぐ」「性質の選び方」を先に読み、`fixtures/composition/stores/` と `examples/model-patterns/payment-data/` の形をなぞったことが大きい。性質の判定で期待と違ったのは1回だけで、これは構文・型の誤りではない（`left_OnlyFromInbox: expected holds, checker reference returned violated`。部品の `invariant` に `expect violated` を足して解消）。

### 参考: DDD の利用者が最初に書きそうな形を、わざと試して出た誤り（11 件）

作業中には出なかったが、「最初にこう書きそうだ」と思った形を1つずつ差し替えて検査器にかけた。実際の初回利用で起きうる誤りとして記録する。

| # | 書いたもの | メッセージ（短縮） | 本当の原因 | 直し方 | 役立ったか |
| --- | --- | --- | --- | --- | --- |
| P1 | `data Amount = Int where value >= 0, value <= 2` | `Syntax: expected {, got "value"` | `where` の後は波括弧が必須（grammar.md の EBNF は波括弧なしの形を示している） | `where { 0 <= value <= 2 }` | partly（何を書けばよいかは分かるが、正本と食い違う） |
| P2 | `data Amount = 0..2` | `Syntax: expected a name, got "0"` | `data` の右辺は型名か `{ … }` だけ。範囲は `where` で書く | `data Amount = Int where { 0 <= value <= 2 }` | no（`where` を使えという案内がない） |
| P3 | `var refunded: Nat` | `Syntax: expected ->, got "init"`（位置は次の行） | 多重度 `one` の書き忘れ。`Nat` を関係の始点と読んで `->` を待った | `var refunded: one Nat` | no（`explain` も「トップレベルに書ける宣言」の一般論しか出さない） |
| P4 | `update { claim.refund = Amount(…) }` | `Syntax: expected =, got "."` | フィールドだけの代入は構文にない | `claim = Claim { paid: claim.paid, refund: Amount(…) }` と全体を作り直す | partly |
| P5 | `guard { …, refunded = claim.refund }` | `Type: comparison of different sorts: Set[Nat] and Set[Amount]`（位置は `behavior close()` の行） | `Amount` は `Int` を包む別の型で、`Nat` と直接比べられない | `claim.refund.value` | partly（型の違いは分かるが、位置が比較ではなく behavior の行で、`.value` の案内もない） |
| P6 | `guard { …, refunded < claim.refund }` | `Type: an integer comparison needs integers` | P5 と同じ | `.value` を付ける | partly |
| P7 | `update { claim = claim.refund - 1 }` 系（`Amount(claim.refund.value - 1)` の代わりに `claim.refund - 1`） | `Type: set operation of different sorts: Set[Amount] and Set[Nat]` | 包んだ型に算術はなく、`-` は集合の差として読まれた | `Amount(claim.refund.value - 1)` | partly（「集合演算」と言われて最初は意味が取れない） |
| P8 | `update { no claim, refunded = 0 }` | `Syntax: expected a name, got "no"` | `update` では空にするのに `claim = none` と書く（`init` では `no claim` が書ける） | `claim = none` | partly |
| P9 | `data Claim = { paid: Amount; refund: Amount }` | `Syntax: unexpected character ';'` | フィールドの区切りはカンマ | `,` | yes |
| P10 | `transition SloppyMoves on sloppyHandover expect violated { … }` | `Syntax: expected {, got "expect"` | `expect` は名前の直後で、`on` より前に置く | `transition SloppyMoves expect violated on sloppyHandover` | partly（順序の規則は示さない） |
| P11 | `load[t.owner] = t.owner.load - t` と `load[a] = a.load + t` を並べる | `Type: handover: load assigned twice` | 同じ変数への `r[k] = …` は1手に1回だけ。キーが異なっても不可 | `load = load - t.owner -> t + a -> t` | yes |

構成（V9）で試したものはどれも分かりやすかった: 処理の部品から受付箱へ書くと `left_process cannot write inbox`、`connect` を逆向きに書くと `expected connect INSTANCE.PORT <- STATE`、つなぎ忘れると `right is missing port inbox`。形の違う変数につなぐと `front.inbox requires set Job, but inbox has lone Job` で、これだけは行番号がない（ファイル名だけ）。

## 2. 文法のつまずき

### 2.1 値オブジェクトの制約（`where`）が、別々の引数からの構築を拒まない（重大度: high）

- 構成: `data Claim = { paid: Amount, refund: Amount } where { refund.value <= paid.value }` と `behavior submit(p: Amount, r: Amount) { update { claim = Claim { paid: p, refund: r } } }`
- 期待した形: DDD では値オブジェクトの不変条件はファクトリ（構築子）が守る。条件に反する構築は失敗し、その操作は起きない、と読む。だから `where` を書けば `submit` のガードは要らないと考えた。
- 実際の規則: `where` は引数の型の定義域を絞るだけで、構築子が `where` に反する値を作ると `Declarations` が `violated`、`WithinRefund` は `unknown` になる。ガード `r.value <= p.value` を自分で重ねて書く必要がある（試して確認した）。CHEATSHEET の「値を扱う」に説明はあるが、型の制約とガードに同じ比較を2回書くのは間違えやすく、書き忘れると判定が `unknown` に落ちるだけで、`--expect` を付けない限り気づきにくい。
- 提案: `update` の中の構築子 `Claim { … }` について、ガードが `where` を含意しなければ型エラーにする（`Claim { paid: p, refund: r } may violate Claim's where; add guard { r.value <= p.value } or take c: Claim`）。あるいは、構築子が `where` に反する組を「その引数では実行できない」として扱う明示の形 `Claim? { … }` を足す。

### 2.2 包んだ整数（`data Amount = Int`）を数として比較・計算できない（重大度: medium）

- 構成: `refunded = claim.refund`、`refunded < claim.refund`、`claim.refund - 1`
- 期待した形: 金額の値オブジェクトは TypeScript の branded number や Kotlin の value class のように、比較や算術は中身でできると考えた。少なくとも比較は通ると思った。
- 実際の規則: 毎回 `.value` で取り出し、作り直すときは `Amount(… )` で包む。`claim.refund - 1` は集合の差と読まれ、`set operation of different sorts` になる。
- 提案: 比較（`= < <= …`）の片側が `data X = Int|Nat` のときは中身で比べる、か、少なくとも型エラーに `use claim.refund.value` の案内を付け、位置を `behavior` の行ではなく比較の項にする。

### 2.3 フィールドの部分更新が書けない（重大度: medium）

- 構成: `claim.refund = Amount(claim.refund.value - 1)`
- 期待した形: 値オブジェクトは不変なので作り直すこと自体は自然。ただ、多くの言語には「コピーして1フィールドだけ変える」形（C# の `with`、Kotlin の `copy`、TS のスプレッド）がある。
- 実際の規則: 構文エラーで、`Claim { paid: claim.paid, refund: … }` と全フィールドを並べ直す。フィールドが増えると写し間違い（`paid` を落とす・取り違える）が起きやすい。
- 提案: `claim = claim with { refund: Amount(claim.refund.value - 1) }` を足す。意味は全体の作り直しと同じにする。

### 2.4 部品の性質の期待を、接続する側で書けない（重大度: medium）

- 構成: 処理の部品の `invariant OnlyFromInbox { done in inbox }`
- 期待した形: 部品は再利用する単位なので、性質の期待（成り立つか破れるか）は、つなぎ方を決める `system.ideal` 側で書くものだと考えた。読み取りポートの値は接続先の受付が取り下げで減らすので、判定は配線で決まる。
- 実際の規則: `system.ideal` の側では `config 名前 { … } expect { left.OnlyFromInbox violated }` と構成を作るしかなく、構成を足すと `--config` が要るコマンドが増える。結局、部品の中に `invariant OnlyFromInbox expect violated { … }` と書いた。これは「この部品はつなぎ方によっては破れる」という意味にならず、別の構成で使うと嘘になる。
- 提案: 根のモデルに構成なしで書ける期待の宣言 `expect left.OnlyFromInbox violated`（または `instance left = Worker expect { OnlyFromInbox violated }`）を足す。

### 2.5 多重度の書き忘れが関係の誤りとして報告される（重大度: medium）

- 構成: `var refunded: Nat`
- 期待した形: 整数1つの状態は `refunded: Nat` と書くと思った（TS / Rust の型注釈の感覚）。
- 実際の規則: `one Nat` と多重度が必須。書かないと `Nat` を関係の始点と読み、次の行で `expected ->, got "init"` になる。
- 提案: 多重度を省いた `var x: T`（`->` が続かない）を `one T` と読むか、省略を誤りのままにするなら `write a multiplicity: one Nat, lone Nat or set Nat` と、書いた行を指して案内する。

### 2.6 同じ関係の2つのキーの行を、1手で別々に置き換えられない（重大度: medium）

- 構成: 引き継ぎで、前の担当者の行と新しい担当者の行を `load[t.owner] = …` と `load[a] = …` で書き換える。
- 期待した形: 集約ごと（担当者ごと）の受け持ちを更新する、と読みたいので、キーごとの代入を並べたい。ガード `a not in t.owner` でキーが異なることは分かっている。
- 実際の規則: `load assigned twice`。関係全体の式 `load = load - t.owner -> t + a -> t` に書き直す。`->` が `-`・`+` より強いことを覚えていないと読めない式になる。
- 提案: キーが異なると型検査で示せる（ガードで `a not in k` など）`r[k1] = …`・`r[k2] = …` を許す。示せない場合だけ `assigned twice` にする。

### 2.7 `expect` と `on` の順序が固定（重大度: low）

- 構成: `transition SloppyMoves on sloppyHandover expect violated { … }`
- 期待した形: 「`sloppyHandover` の1歩について、破れることを期待する」と英語の語順で書いた。
- 実際の規則: `transition 名前 expect … on 操作 { … }` だけ。`leads_to` でも `expect` は `with` より前。
- 提案: 名前と本体の間の修飾（`expect`・`on`・`with`）を任意の順で受け付ける。

### 2.8 範囲の型を `data` で直接書けない（重大度: low）

- 構成: `data Amount = 0..2`
- 期待した形: 「0 から 2 の整数」なので範囲で書けると思った。`entity Month = 1..maxMonth` は書けるので、なおさらそう思う。
- 実際の規則: `data Amount = Int where { 0 <= value <= 2 }`（または `Nat where { value <= 2 }`）。
- 提案: `data Amount = 0..2` を `Int where { 0 <= value <= 2 }` の略記として受け付ける。

### 2.9 空にする書き方が `init` と `update` で違う（重大度: low）

- 構成: `update { no claim, refunded = 0 }`
- 期待した形: `init { no claim, refunded = 0 }` と同じ形で書けると思った。
- 実際の規則: `update` は代入だけなので `claim = none`。`init` は条件なので `no claim` も `claim = none` も書ける。
- 提案: `update` の中の `no x` を `x = none` の略記として受け付けるか、誤りに `write claim = none` を出す。

### 資料の説明不足

- grammar.md の `data` の EBNF は `[ "where" refinement { "," refinement } ]` で、波括弧がない。実際は `where { … }` が必須で（P1）、`refinement` はどこにも定義がない。正本と実装が食い違っている。
- grammar.md の `model_file` では `import` はファイルの先頭だけで、`declaration` に `import`・`instance`・`connect` がない。一方 CHEATSHEET と `fixtures/composition/stores/system.ideal` は `model Stores { import … instance … connect … }` とモデルの中に書き、どちらも通る（試して確認）。`composition` の EBNF がモデルの中に入るのか外に並ぶのかが読み取れない。
- ideal-tutorial.md の末尾が `record Amount { units: Nat }` を勧めているが、grammar.md と CHEATSHEET はこれを誤りの綴りとしている。
- CHEATSHEET の部品の表に「`export model Storage { … }` … `scope` と `model` の行は書かない」とあり、`export model` の行そのものと矛盾して読める。
- `export behavior` が「接続後も単独の手になるか」を決めないこと（`export` を外しても `left_process` は手として残り、`BothBusy` は reachable のまま。試して確認）が書かれていない。課題文の「操作は構成の外から呼べるように公開する」が検査の結果に影響しないと、初見では分からない。
- 部品の性質の期待を、構成なしで根から上書きする方法（2.4）が書かれていない。
- 形の違う変数につないだ誤り（`front.inbox requires set Job, but inbox has lone Job`）は行番号がない。

## 3. 同じことの別の書き方・覚えにくい特例

- 部品の状態を根から読む形が2つある: `left.done`（CHEATSHEET の書き方）と `left_done`（課題文の「接続後の名前」）。どちらも通った。構成の `expect` と `checks` では `east.Inv` のドット形だけ、と書かれているので、どこでどちらを使えるかを覚える必要がある。
- 整数の範囲の値型: `Int where { 0 <= value <= 2 }`、`Int where { value >= 0, value <= 2 }`、`Int where { value >= 0 and value <= 2 }`、`Nat where { value <= 2 }` がすべて同じ。一方で `entity X = 0..2` は個体の型で、`data X = 0..2` は誤り。
- 関係の行の置き換え: `owner[t] = a`、`owner = owner - t -> Agent + t -> a`、`owner = owner ++ t -> a`（右辺が空になりうると型エラー）の3通り。`r[k] = …` は1手に1変数1回だけ。
- 遷移の性質で後状態を読む形: `t in a.after(load)` と `t in after(a.load)`、`prev.before(load)` と印なしの `load`（`before(load)` と同じ）。どれも同じ意味になる。
- `export` が3つの別の意味を持つ: `export enum`（ほかのファイルから import できる）、`export model`（部品になる）、`export behavior`（公開 API。単独の手になるかどうかは `instance … steps` が決める）。
- 空の書き方: 条件では `no claim`、`update` では `claim = none`、`init` ではどちらも書ける。
- 引数のない `variant` のタグは `Ready()` と括弧が要るが、`enum` のメンバーは `T1` と括弧なし。
- 区切り: `guard`・`init`・性質の本体は空白・改行・カンマのどれでもよく `and` も書けるが、`update` では `and` が誤り。`data` のフィールドはカンマだけ（`;` は誤り）。`where { … }` はカンマと `and` のどちらでもよい。
- `expect` の位置は「名前の直後」で統一されているが、その後ろに続く `on`・`with`・引数との順序は固定（`leads_to Y(x: T) expect violated with { … }`）。
- `import` はファイルの先頭にもモデルの中にも書ける。
- 型（`enum` など）は普通のモデルの中に書けるが、`export model` の中には書けず、最上位で `export enum` にする。
- 探索の深さは `scope steps = 4`（`enum` だけなら単独行）、`scope Int = 0..2, steps = 6`（同じ行）、コマンドの `--sat-steps` の3か所で指定でき、`steps` は `scope` の中だけ予約語。
