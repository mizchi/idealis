# レビュー（B）

対象は `tasks/writing5.md` の V7・V8・V9。書いたファイルは `out/B/refund.ideal`、`out/B/handover.ideal`、`out/B/intake/{types,front,worker,system}.ideal`。どれも `bin/idealis-check` で読み込め、指定された判定になった（V7: `WithinRefund` holds、`FullRefund` reachable、`AmendedAfterPay` reachable。V8: `HandoverMoves` holds、`SloppyMoves` violated、`HandoverKeepsOthers` holds、`Consistent` violated。V9: `InboxWasAccepted` holds、`BothBusy` reachable、`ProcessedTwice` reachable、`left_OnlyFromInbox`・`right_OnlyFromInbox` violated）。`fmt --check` も全ファイルで差分なし。

## 1. 誤りの記録

課題のモデルを書く過程では、構文・型の誤りは 1 回も出なかった。**合計 0 件**。CHEATSHEET の例（`payment-refined.ideal`、`fixtures/composition/stores/`、`transition` の `a.after(load)` の例）をほぼそのまま写して書けたためで、文法が直感的だったからではない。

TS・Go・SQL の書き手が書きそうな別の形を、完成したモデルを複製して 1 か所ずつ変え、何が返るかを確かめた（`.probeB/` に置き、確認後に削除）。これは課題中に踏んだ誤りではないので合計には数えないが、文法のつまずきの根拠として載せる。

| 書いた形 | メッセージ（短縮） | 実際の原因 | 直し方 | 役に立ったか |
| --- | --- | --- | --- | --- |
| `where { value >= 0 && value <= 2 }` | `expected ,, got "&"` | `&&` はない。`and` かカンマ | `0 <= value <= 2` | partly（`,` しか示さず `and` を言わない） |
| `update { claim.refund = Amount(…) }` | `expected =, got "."` | フィールドだけの代入はない | `claim = Claim { paid: claim.paid, refund: … }` | no（何がだめかを言わない） |
| `Claim { paid: Amount(2), refund: 2 }`（34 行目） | `33:3: Type: Claim.refund needs one value of Amount` | 整数を `Amount` に自動では包まない | `refund: Amount(2)` | partly（内容は正しいが位置が性質の先頭行で、フィールドを指さない） |
| `update { claim = none and refunded = 0 }` | `a condition written as a value compares with = only inside parentheses: write (a = b) or bool { a = b }` | 代入の区切りに `and` を使った | カンマか改行で区切る | no（括弧を足せと案内され、`claim = none and (refunded = 0)` と従うと `Type: expected a comparison, or an expression of Bool; got none` という別の誤りになる） |
| `update { no claim, refunded = 0 }` | `update assigns: write claim = none to empty claim (no claim is a condition, for guard and init)` | 条件の語を代入に使った | `claim = none` | yes |
| `transition X on op expect violated { … }` | `expect comes right after the name: transition X expect … on op { … }` | `expect` は名前の直後 | 並べ替え | yes |
| `data Amount = 0..2` | `expected a name, got "0"` | `data` は型名しか取らない | `Int where { 0 <= value <= 2 }` | partly |
| `var refunded: Nat` | `expected ->, got "init"` | 1 項の形には多重度が必須 | `one Nat` | no（`->` を書けと読める） |
| `var load: Agent -> Ticket` | 誤りなし。全問 `empty` | `->` の右の多重度を省くと `one` 扱いになり、`init { no load }` を満たす初期状態がない | `Agent -> set Ticket` | no（構文も型も通り、判定が黙って `empty`） |
| `guard { refunded < claim.refund.value }`（`some claim` なし） | `an integer comparison needs exactly one integer on each side. This value may be empty. Check presence with some` | `lone` の読み出し | `some claim,` を前に置く | yes |
| `refunded < claim.refund` | `Amount wraps Int, so read its number as x.value` | 包んだ値を直接比較 | `.value` | yes |
| `behavior pay { … }` | `expected (, got "{"` | 引数なしでも `()` が要る | `pay()` | yes |
| `var owner: Map<Ticket, Agent>` | `expected ->, got "<"` | 関係は `->` で書く | `Ticket -> lone Agent` | partly |
| `t.owner == none` | `expected a name, got "="` | `==` はない | `t.owner = none` か `no t.owner` | no |
| `!(a in t.owner)` | `unexpected character '!'` | `!` はない | `a not in t.owner` | partly |
| `transition X on handover(t, a) { … }` | `expected {, got "("` | 引数は暗黙に同名で読める | `on handover` | partly |
| `enum Ticket { T1, T2 }` | `expected =, got "{"` | `enum` は `=` と `\|` | `enum Ticket = T1 \| T2` | partly（`entity X { A, B }` は波括弧なのでなおさら紛らわしい） |
| `connect inbox -> front.inbox` / `connect left.inbox = inbox` | `expected connect INSTANCE.PORT <- STATE` | 向きと記号が固定 | `<-` | yes |
| `instance front: Front` / `instance left, right = Worker` | `expected instance NAME = MODEL` | 1 行 1 インスタンス | 2 行に分ける | yes |
| `reachable X { left.done & right.done }` | `expected a comparison, or an expression of Bool; got Set[Job]` | 集合をそのまま条件にした | `some left.done & right.done` | yes |
| `connect right.inbox` を書き忘れ | `right is missing port inbox` | 接続漏れ | 追加 | yes |
| `Worker` の `update` に `inbox = inbox - j` | `left_process cannot write inbox` | read ポートへの書き込み | 削除 | yes（位置も部品のファイル） |
| 部品で `port` を書かず `var inbox` | `left has no port inbox` | 状態とポートの区別 | `port read inbox: set Job` | yes |
| `export model` に `scope steps = 4` | `scope is not allowed inside export model` | 部品は範囲を持たない | 根に書く | yes |
| `worker.ideal` を単独で検査 | `types.ideal:2:8: Syntax: expected model, got "enum"` | 部品のファイルは根のモデルを持たない | `system.ideal` を検査 | no（types.ideal の誤りに見える） |
| `worker.ideal` から `import { Job }` を消す | 誤りなし。`system.ideal` は通る | 構成側の `import` が部品にも見える | 部品にも `import` を書く | no（書き忘れが検出されない） |
| `Front` の `init` に `inbox = J1`（根は `no inbox`） | 誤りなし。全問 `empty` | 部品がポートの初期値を書け、根の `init` と矛盾 | 部品ではポートを初期化しない | no |

## 2. 文法のつまずき

### 2.1 二項関係の右の多重度を省くと `one` になる
- 構文: `var load: Agent -> Ticket`
- 期待した形: TS の `Record<Agent, Ticket[]>` や SQL の中間テーブルのつもりで書くと、多対多の集合を思い浮かべる。少なくとも「省けば `set`」か「省けない」を期待した。
- 実際: 文法は `shape = … | name "->" [ multiplicity ] name` で省略を許し、意味は `one`（推測: `init { no load }` で全問 `empty` になったことから inferred）。CHEATSHEET にも grammar.md にも既定値の記述が見当たらない。1 項の `var refunded: Nat` は逆に省略できず構文エラー。
- 重大度: high（誤りが出ず、判定が `empty` になる。`init` が偶然満たされれば別の意味のモデルが黙って通る）
- 提案: `name "->" multiplicity name` として多重度を必須にする。1 項と同じ規則になり、省略時の意味を覚えなくて済む。

### 2.2 `update` で `and` を区切りに書くと、別の直し方を案内される
- 構文: `update { claim = none and refunded = 0 }`
- 期待した形: `guard` や `init` では条件の区切りに `and` も使えるので、`update` でも同じ並べ方が使えると考えた。
- 実際: `update` の区切りは空白・改行・カンマだけで、`and` は右辺の「値としての条件」の一部と読まれる。メッセージは `(a = b)` と括弧で書けと案内し、従って `claim = none and (refunded = 0)` にすると今度は `expected a comparison, or an expression of Bool; got none` になる（measured）。代入する変数が Bool なら、括弧を足した形が型検査を通り、2 つの代入のつもりが 1 つの Bool 代入になる（inferred、未確認）。
- 重大度: medium（今回は別の誤りで止まるが、Bool の変数なら意図と違うモデルが通りうる）
- 提案: `update` の代入の右辺に、代入の形 `名前 = 値` を含む `and` が来たら「`update` の代入はカンマか改行で区切る」と専用の誤りにする。文法としては、`update` の直下で `and` を区切りとして受けるか、明示的に禁止の字句にする。

### 2.3 レコードのフィールド単位の更新がない
- 構文: `claim = Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }`
- 期待した形: TS の `{ ...claim, refund: … }`、SQL の `UPDATE … SET refund = …`。`claim.refund = …` と書きたい。
- 実際: 全体を作り直す。`claim.refund = …` は `expected =, got "."`。
- 重大度: medium（フィールドの多いレコードでは写し間違いの元になる。V7 では 2 フィールドなので実害は小さかった）
- 提案: `update` に `name "." name "=" value` を足し、`name = Rec { …name, f: value }` の略記として定義する。`r[k] = e` を足したのと同じ扱い。

### 2.4 `transition` で前後の状態を混ぜる読み方
- 構文: `t not in t.owner.after(load)`
- 期待した形: Go や TS では「前の値を変数に取ってから後の値と比べる」ので、`let prev = t.owner` のあと `after.load[prev]` のような読みを想定した。
- 実際: 修飾しない名前は前の状態、`after(e)` を join の右に置くと後の状態で join する。`t.owner.after(load)` は `(t.owner).after(load)` で、関数呼び出しの形が join の右辺に来る。CHEATSHEET の `a.after(load)` の例を見つけるまで書けなかった。
- 重大度: medium
- 提案: 文法の変更は小さくてよいので、`after` を接頭の修飾子 `load'`（`primed_assignment` で既に `x'` がある）として `transition` 本体でも使えるようにし、`t.owner.load'` と書けるようにする。`'` は `includes` の代入後の値で既に使っており、意味が揃う。

### 2.5 `expect` の位置が性質の種類で揃わない
- 構文: `transition SloppyMoves expect violated on sloppyHandover { … }`
- 期待した形: `on sloppyHandover` までが「何についての性質か」なので、期待は本体の直前 `… on sloppyHandover expect violated { … }` と考えた。
- 実際: `expect` は名前の直後。`leads_to Y(x: T) expect violated with { … }` では引数の後なので、「名前の直後」でもない。
- 重大度: low（メッセージが正しい形を示すので 1 回で直る）
- 提案: `expect` を本体の直前（`block` の前）に固定する。どの性質でも「最後の `{` の前」になる。

### 2.6 部品のファイルが型を `import` しなくても通る
- 構文: `worker.ideal` で `import { Job } from "./types.ideal"` を消しても `system.ideal` の検査が通る
- 期待した形: Go や TS のモジュールのように、ファイルごとに使う名前を取り込む必要がある。
- 実際: 構成側の `import` が部品にも見える（measured）。
- 重大度: low（今回は困らないが、部品を別の構成で使うと壊れる）
- 提案: 部品のファイルの名前解決をそのファイルの `import` に限る。

### 2.7 部品がポートを `init` でき、根の `init` と矛盾すると `empty`
- 構文: `Front` の `init { no seen, inbox = J1 }`
- 期待した形: ポートの初期値は持ち主（根）が決めるもので、部品が書いたら誤りになる。
- 実際: 誤りなしで全問 `empty`。
- 重大度: medium
- 提案: `port` を `init` で書くことを誤りにする（`write` ポートでも初期値は接続先の `var` が持つ）。

### 資料の説明不足

- 二項関係の右の多重度を省いたときの意味が grammar.md・CHEATSHEET のどちらにもない（2.1）。
- `data Amount = Int where { 0 <= value <= 2 }` と `Nat where { value <= 2 }` のどちらを使うべきかは CHEATSHEET に「同じ」とあるが、課題文の「0 から 2 の整数を包む」をどちらで書けばよいか迷った。
- `instance … steps` を省いたとき部品の操作が単独の手になるのか（なる、と結果から inferred）が grammar.md の 1 文からは読み取りにくい。`export behavior` が手の有無に関係しないと書いてあるので、では何もしなければどうなるかを明記してほしい。
- 部品のファイル（`export model` だけのファイル）を単独で検査したときに `types.ideal:2:8: expected model, got "enum"` になることと、検査は根のファイルに対して行うことの説明がない。
- 部品の中で `invariant OnlyFromInbox expect violated` と書いてよいか（部品の性質の期待は部品に書くのか構成に書くのか）が明記されていない。部品に書いて期待どおり動いたが、同じ部品を別の構成で使うと期待が変わりうる。

## 3. 同じことの別の書き方・覚えにくい特例

- 空の確認が少なくとも 2 通りある: `no t.owner` と `t.owner = none`（どちらも通った）。代入側は `claim = none` だけで、`update { no claim }` は誤り。メッセージは親切だが、条件と代入で語彙が分かれる。
- 波括弧と `|` の使い分け: `enum Ticket = T1 | T2` と `entity Handler { H1, H2 }`。どちらも「名前付きの個体」なのに区切りが違う。
- 区切りの規則がブロックで違う: `guard`・`init`・性質は空白・改行・カンマ・`and` のどれでもよく、`update` は `and` だけ不可、`binders` の量化子本体は次のカンマまで（`all x: R | x in a, r in b` の `r in b` は外側）。
- 行の更新が 3 通りある: `owner[t] = a`、`owner = owner ++ t -> a`、`owner = owner - t -> Agent + t -> a`。`++` は右辺が空でありうると型エラー、`r[k] = e` は同じ変数の他の代入と併用不可、と特例がそれぞれにある。
- 名前空間の書き方が 2 通り: ソースは `left.done`・`on left.process`、結果は `left_done`。`left_done` もソースで読める（measured: `front_seen` で通った）ので、同じものに 2 つの綴りがある。
- 多重度の省略: 1 項（`var x: Nat`）は不可、2 項の右（`A -> B`）は可で `one` 扱い（2.1）。
- `data` の値は `Amount(2)` と包む必要があるが、`where` の中では `value`、外では `x.value` と読み方が変わる。`variant` の引数なしのタグは `Ready()` と括弧が要るのに、`enum` のメンバーは `T1` と括弧なし。
- `expect` の位置: `invariant X expect … { }`、`transition X expect … on op { }`、`leads_to Y(x: T) expect … with { } { } { }` と、性質ごとに「名前の直後」「引数の後」が混ざる（2.5）。
- `scope` の `steps` は特別な語で、`enum` だけのモデルでは `scope steps = 4` を単独で書く。`steps` を entity 名にできないという特例がある。
