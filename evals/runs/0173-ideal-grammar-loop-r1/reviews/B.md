# writing5 レビュー（書き手 B）

書いたモデルは3つとも最初の実行で読み込みが通り、指定された判定になった。

| ファイル                                   | 結果（`bin/idealis-check`、終了コード 0）                                                                         |
| ------------------------------------------ | ----------------------------------------------------------------------------------------------------------------- |
| `refund.ideal`                             | `WithinRefund` holds、`FullRefund` reachable（depth 3）、`AmendedAfterPay` reachable（depth 2）、`Declarations` holds |
| `handover.ideal`                           | `HandoverMoves` holds、`SloppyMoves` violated、`HandoverKeepsOthers` holds、`Consistent` violated、`Declarations` holds |
| `intake/system.ideal`                      | `InboxWasAccepted` holds、`BothBusy` reachable、`ProcessedTwice` reachable、`left_/right_OnlyFromInbox` violated |

自分で判定を決めた性質は次のとおり。`SloppyMoves` は前の担当者の受け持ちにチケットが残るので violated。`Consistent` は `sloppyHandover` の後に前の担当者の受け持ちが残るので violated。`OnlyFromInbox` は処理した後に `withdraw` すると受付箱から消えるので violated。`ProcessedTwice` は2つの処理の部品が互いを知らないので、同じ仕事を両方が処理でき reachable。`fmt --check` も全ファイルで差分なし。

## 1. 誤りの記録

課題を書く過程で検査器が報告した構文エラー・型エラーは **0 件**。書く前に `docs/grammar.md`、CHEATSHEET の「宣言と式」「読み方の規則」「値を扱う」「同じ部品を二度つなぐ」と `examples/model-patterns/payment-data/payment-refined.ideal`、`fixtures/composition/stores/` を読み、それに合わせて書いたため。

0 件では文法の評価にならないので、完成後に「TypeScript / Go / SQL の感覚で最初に書きそうな形」を、完成版を1か所ずつ書き換えた複製（作業後に削除）で試した。以下はその記録で、課題中に実際に踏んだ誤りではない。

| # | 書いた形 | メッセージ（短縮） | 実際の原因 | 直し方 | 役立ったか |
| - | -------- | ------------------ | ---------- | ------ | ---------- |
| 1 | `claim.paid = 2` | `comparison of different sorts: Set[Amount] and Set[Nat]` | `data Amount` は `Nat` と別の型で、リテラルと直接比べられない | `claim.paid = Amount(2)` か `claim.paid.value = 2` | partly（型名は出るが、単一値なのに `Set[...]` と出て、`.value` か `Amount(…)` を使えという案内がない） |
| 2 | `where { value >= 0 && value <= 2 }` | `expected ,, got "&"` | `&&` はなく、`and` かカンマ | `0 <= value <= 2` | partly（`,` を期待とは出るが `and` の案内がない） |
| 3 | `refunded == claim.refund.value` | `expected a name, got "="` | 等値は `=` 1つ | `=` | no（`==` を `=` と `=` に分けて読んだ位置を指すだけ。explain も一般論） |
| 4 | `refunded += 1` | `expected =, got "+"` | 複合代入はない | `refunded = refunded + 1` | yes |
| 5 | `claim.refund = Amount(…)` | `expected =, got "."` | フィールドだけの代入はない | `claim = Claim { paid: claim.paid, refund: … }` | partly（CHEATSHEET には書いてあるが、メッセージは位置だけ） |
| 6 | `Claim(p, r)` | `expected ), got ","` | フィールド付きの `data` は `Claim { paid: p, refund: r }`。1つ包む `data` だけが `Amount(2)` | 波括弧で構築 | no |
| 7 | `behavior pay { … }` | `expected (, got "{"` | 引数がなくても `()` が要る | `pay()` | yes |
| 8 | update の中の `no claim` | `expected a name, got "no"` | init では条件 `no claim`、update では代入 `claim = none` | `claim = none` | partly（explain は update の書き方を示すが `none` を案内しない） |
| 9 | `scope Int` を省略 | `Int and Nat need a scope Int = lo..hi` | `Int` を包む `data` にも `scope Int` が要る | `scope Int = 0..2` | yes |
| 10 | `claim.refund - 1` | `set operation of different sorts: Set[Amount] and Set[Nat]` | `data` の値に算術はない | `Amount(claim.refund.value - 1)` | partly |
| 11 | `refund: claim.refund.value - 1` | `Claim.refund needs one value of Amount` | フィールドには `Amount` を渡す | `Amount(…)` で包む | yes |
| 12 | `Nat where value <= 2` | `expected {, got "value"` | `where` の後に波括弧が要る（grammar.md の EBNF には波括弧がない） | `where { value <= 2 }` | partly（explain の why は「トップレベルの宣言」の一般論で場所に合っていない） |
| 13 | `guard { no claim && r.value <= p.value }` | `expected a name, got "&"` | `&&` はない | カンマか `and` | no |
| 14 | `update { claim = none and refunded = 0 }` | `a condition written as a value compares with = only inside parentheses` | update の区切りに `and` は使えない。`none and refunded = 0` を Bool 値として読んでいる | カンマで区切る | partly（本文は括弧の話で原因とずれる。explain の why に「Assignments are not separated by `and`」があり、そこで分かる） |
| 15 | `where { refund <= paid }` | `Claim: where field refund must be Int or Nat` | `where` は数値どうししか比べない | `refund.value <= paid.value` | yes |
| 16 | `transition X on act expect violated { … }` | `expected {, got "expect"` | `expect` は `on` より前 | `transition X expect violated on act { … }` | partly（explain の why が「トップレベルの宣言」の一般論） |
| 17 | `on handover` を書き忘れた transition が引数 `t` を読む | `unknown name t` | `on` がないと操作の引数が見えない | `on handover` を足す | partly（`on` を足せという案内がない） |
| 18 | `connect inbox -> left.inbox` | `expected connect INSTANCE.PORT <- STATE` | 向きは `<-` だけ | `connect left.inbox <- inbox` | yes |
| 19 | `instance left: Worker` | `expected instance NAME = MODEL` | `=` で書く | `instance left = Worker` | yes |
| 20 | 部品の `port write inbox` を `var inbox` にした | `front has no port inbox` | 共有するには port が要る | `port write` | yes |
| 21 | `types.ideal` の `export` を外した | `types.ideal does not export Job` | — | `export enum Job` | yes |
| 22 | 読み取りのポートに書いた | `left_process cannot write inbox` | `port read` は書けない | 書かない | yes |

課題中の誤り: 0 件。試した書き方での誤り: 22 件（構文 13、型 6、構成の読み込み 3）。メッセージが役立ったのは yes 10、partly 9、no 3。

型エラーにならず意味が変わるものも1つ見つけた。`handover` の `owner[t] = a` を `owner = owner + t -> a` に替えると読み込みは通り、`Declarations` が violated、ほかの性質は `unknown`（`declaration_violation`）になる。

## 2. 文法のつまずき

課題中に止まったところはないが、書く前に資料を読んで回避した点と、上の試行で踏んだ点を挙げる。

### 2.1 関係への `+` は「追加」で「置き換え」ではない

- 構文: `owner = owner + t -> a`（`owner: Ticket -> lone Agent`）
- 期待した形: TypeScript の `map.set(t, a)`、SQL の `UPDATE ... SET owner = a` のように、キーの値を置き換える。
- 実際の規則: `+` は和集合で、既に担当者がいればもう1人足して `lone` に反する。置き換えは `owner[t] = a` か `owner ++ t -> a`。
- 重大度: high。型検査を通り、性質の判定が `unknown` になって初めて分かる。`take` では `+` で正しく、`handover` では誤りなので、同じ字面がガード次第で正誤を変える。
- 提案: `lone`・`one` の関係への `+` で、ガードからキーの行が空と分からない場合に警告を出す（`r ++ k -> e` で空の `e` を型エラーにしているのと同じ仕組みで、`+` を `r[k] = e` に案内する）。

### 2.2 `init` は条件、`update` は代入で、同じ「初期化・代入」の見た目が別の文法

- 構文: `init { no claim, refunded = 0 }` と `update { claim = none, refunded = 0 }`
- 期待した形: Go の構造体初期化や TS の代入と同じく、どちらも `名前 = 値`。
- 実際の規則: `init` の中は条件（`no claim` も `refunded = 0` も条件）で、`update` の中は代入（`no claim` は構文エラー、空にするのは `claim = none`）。`refunded = 0` だけは両方で書けるので、違いに気づきにくい。
- 重大度: medium
- 提案: `update` で `no x` を `x = none` の糖衣として受け付ける。少なくともエラーで `x = none` を案内する。

### 2.3 値の構築の書き方が型の種類で3通りある

- 構文: `Amount(2)`（1つ包む `data`）、`Claim { paid: p, refund: r }`（フィールド付きの `data`）、`Ready()`（引数のない variant）
- 期待した形: TS なら `{ paid, refund }` のオブジェクトリテラル、Go なら `Claim{Paid: p, Refund: r}` に統一。`Claim(p, r)` も書けそうに見えた。
- 実際の規則: 包む型は丸括弧、フィールド付きは波括弧、variant は引数がなくても丸括弧。`Claim(p, r)` は `expected ), got ","` で、何が悪いか分からない。
- 重大度: medium
- 提案: `Claim(p, r)` をフィールドの宣言順の位置引数として受け付けるか、エラーで `Claim { paid: …, refund: … }` を示す。

### 2.4 `data` の値はリテラルと比べられず、算術もできない

- 構文: `claim.paid = 2`、`claim.refund - 1`
- 期待した形: TS の branded type や Go の `type Amount int` のように、リテラルと比べたり `- 1` したりできる。
- 実際の規則: `Amount(2)` か `.value` を経由する。減らすには `Amount(claim.refund.value - 1)`。
- 重大度: medium（型エラーで止まるので誤ったモデルにはならないが、メッセージが `Set[Amount] and Set[Nat]` で解決策が出ない）
- 提案: 比較の片側が `Nat`/`Int` のリテラルで、もう片側が整数を包む `data` なら、型エラーに「`Amount(2)` か `.value`」を添える。

### 2.5 `transition` の `expect` と `on` の順序

- 構文: `transition SloppyMoves expect violated on sloppyHandover { … }`
- 期待した形: `on 操作` は名前に付く修飾なので `transition X on act expect violated` と書きたくなる（SQL の `CREATE TRIGGER x AFTER UPDATE ON t` のように対象が名前の直後）。
- 実際の規則: `expect` は名前の直後に固定で、`on` はその後。
- 重大度: low
- 提案: `on` と `expect` をどちらの順でも受け付ける。

### 2.6 `transition` の中の `before`・裸の名前・`after` の組み合わせ

- 構文: `let prev = before(t.owner)` と `prev.after(load)`、`prev.before(load)`
- 期待した形: 関数呼び出し `after(x)` だけ。`prev.after(load)` のようにメソッド風に join の右辺の時点を指定する形は予想しなかった。
- 実際の規則: 裸の `t.owner` は操作前、`before(…)` も操作前、`x.after(r)` は `x` と操作後の `r` の join。`after(a.load)` と `a.after(load)` は同じ判定になった。
- 重大度: low（例を読めば書ける）
- 提案: どちらか一方を推奨形として fmt か lint で揃える。

### 2.7 `&&`・`==`・`+=` のエラーが原因を示さない

- 構文: `&&`、`==`、`+=`
- 期待した形: TS / Go の演算子。
- 実際の規則: `and`、`=`、`x = x + 1`。
- 重大度: low（書く前に気づけば済む）
- 提案: 字句解析で `&&`・`||`・`==`・`+=` を認識し、「`and` / `or` / `=` / `x = x + 1` と書く」と案内する。今は `==` が `expected a name, got "="` で、2文字目の `=` を指すだけ。

### 資料の説明不足

- `docs/grammar.md` の `data` の EBNF は `[ "where" refinement { "," refinement } ]` で波括弧がなく、`refinement` の定義もない。実際は `where { … }` の波括弧が要る（`Nat where value <= 2` は `expected {, got "value"`）。正本の文法が実装と合っていない。
- `docs/grammar.md` の `model_file` は `import` をファイルの先頭に置く形だけを示すが、`fixtures/composition/stores/system.ideal` は `model Stores { import … }` とモデルの中に書いている。どちらも通るのか、正本に書いていない（CHEATSHEET の「一つのファイルに複数のモデル」節の文中にだけある）。
- 接続後の名前について、課題文と CHEATSHEET は `left_done` と書くが、構成のモデルの中で書く例は `east.head` だった。試すと `left.done` と `left_done` の両方が通る。どちらで書くべきかが資料にない。
- 部品の中の `invariant … expect violated` が接続後の `left_OnlyFromInbox` と `right_OnlyFromInbox` の両方の期待になるかが資料から読めなかった（実際はなる）。
- `explain` の `why` が、場所によらず「At the top level, write declarations: …」を出すことがある（`where` と `transition … expect` の誤り）。宣言の途中の誤りでトップレベルの説明が出ると、どこが悪いか分からない。
- `export behavior` と `behavior` の違いが検査結果に出ない。課題の「公開する」に合わせて `export` を付けたが、外しても `system.ideal` の検査は同じだった。何が変わるのか（`generate --public` だけか）を部品の節に書いてほしい。

## 3. 同じことの別の書き方・覚えにくい特例

- 接続後の名前が `left.done`（構成のモデルの中、`config` の `expect`）と `left_done`（検査結果の名前。ソースでも書ける）の2通り。
- 行の置き換えが `owner[t] = a` と `owner = owner ++ t -> a` の2通りで、さらに `++` は右辺が空でありうると型エラーになるという特例がある。`[k] =` は update の中でだけ書ける。
- 空にするのが init/guard では `no x`、update では `x = none`。
- 範囲の書き方が `0 <= value <= 2`、`value >= 0, value <= 2`、`value >= 0 and value <= 2`、`Nat where { value <= 2 }` と4通りあり、CHEATSHEET 自身が「短い `Nat` で書けば足ります」と言っている。課題は「0 から 2 の整数を包む」なので `Int where { 0 <= value <= 2 }` にした。
- 値の構築が `Amount(2)`、`Claim { … }`、`Ready()` で、括弧の種類が型の種類で変わる。
- 条件の区切りがカンマ・改行・空白のどれでもよい一方で、update では `and` だけが誤り。そのうえ `claim = none and refunded = 0` は区切りの誤りではなく「Bool 値の `=` は括弧の中だけ」という別の規則のメッセージになる。
- `transition` の本体で、裸の名前が操作前の値を指す（`t.owner` と `before(t.owner)` が同じ）。`invariant` の裸の名前は「現在」なので、同じ字面がブロックで時点を変える。
- `import` をファイルの先頭にもモデルの中にも書ける。
- `expect` の位置が性質の種類ごとに「名前（と引数）の直後」で固定され、`transition` では `on` より前、`leads_to` では `with` より前、`deadlock` では `unless` より前。規則は一貫しているが、`on`・`with`・`unless` を名前の一部と感じると間違える。
