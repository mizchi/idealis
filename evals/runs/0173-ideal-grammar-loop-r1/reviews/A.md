# `.ideal` レビュー（TLA+ / Alloy 利用者、初回）

成果物 `refund.ideal`・`handover.ideal`・`intake/` は、CHEATSHEET の該当節を先に読んでから書いたので、最初の版がそのまま読み込めた。判定は次のとおりで、どれも `complete`。

- V7: `WithinRefund` holds、`FullRefund` reachable（深さ 3）、`AmendedAfterPay` reachable（深さ 2）、`Declarations` holds
- V8: `HandoverMoves` holds、`HandoverKeepsOthers` holds、`SloppyMoves` violated（`expect violated` を付けた）、`Consistent` violated（`sloppyHandover` のため。`expect violated` を付けた）
- V9: `InboxWasAccepted` holds、`BothBusy` reachable、`ProcessedTwice` reachable、`left_OnlyFromInbox`・`right_OnlyFromInbox` violated（処理後に `withdraw` できるため。部品側に `expect violated` を付けた）

下の誤りは、TLA+ / Alloy の感覚で最初に書きそうな形を、別ファイル（作業用の probe）で検査器にかけて出たもの。成果物そのものでは構文・型の誤りは出ていない。

## 1. 誤りの記録

合計 **17 件**（成果物の初版では 0 件、試し書きで 17 件）。

| # | メッセージ（短縮） | 実際の原因 | 直し方 | 役立ったか |
| - | - | - | - | - |
| 1 | `Syntax: expected {, got "value"`（`data A = Int where value <= 2`） | `where` の後は `{ … }` が必須。grammar.md の EBNF `"where" refinement { "," refinement }` には波括弧がない | `where { value <= 2 }` | partly（`{` が要ることは分かるが、EBNF と食い違う） |
| 2 | `Type: an integer comparison needs integers`（`x <= A(2)`） | `data A = Nat` で包んだ値は整数ではない | `x.value <= 2` | partly（`.value` で読むことを示さない） |
| 3 | `Type: an integer comparison needs exactly one integer on each side. This value may be empty`（`n <= x.value`、`x` は `lone`） | `lone` の値を数値比較に使う前に存在を確かめていない | `some x implies n <= x.value` | yes（`explain` は `some x and …` まで示す） |
| 4 | `Syntax: expected =, got "."`（`update { t.owner = a }`） | join を左辺にした代入はない | `owner[t] = a` | partly（行の置き換え構文を案内しない） |
| 5 | `Type: transition binding prev must be used outside before/after`（`let prev = t.owner` の後に `after(prev.load)`） | `let` の名前を `after(…)` の中で使えない | `prev.after(load)` | yes |
| 6 | `Syntax: expected {, got "expect"`（`transition X on h expect violated { … }`） | 期待は `on` より前に書く（`transition X expect violated on h`） | 語順を入れ替える | no（`explain` の why が「最上位に書ける宣言の一覧」で、位置の規則に触れない） |
| 7 | `Syntax: expected a name, got "4"`（`scope 4`） | 長さは `steps = 4` と書く | `scope steps = 4` | partly |
| 8 | `left_process cannot write inbox`（`read` ポートへ代入） | 処理の部品のポートは `read` | 代入を外す | yes（意図的な確認） |
| 9 | `Syntax: expected a numeric comparison in where`（`where { value in 0..2 }`） | `where` は数値比較しか書けない | `where { 0 <= value <= 2 }` | yes |
| 10 | `Syntax: expected =, got "."`（`update { c.r = A(0) }`） | レコードのフィールドだけを書き換える構文はない | `c = C { p: c.p, r: A(0) }` | partly |
| 11 | `Syntax: expected a name, got ","`（`action pay() { some c, n' = n + 1 }`） | `action` の本体はカンマで区切れない（`guard`・`update` は区切れる） | 改行か空白で区切る | no |
| 12 | `Syntax: expected =, got "'"`（`behavior` の `update { n' = n + 1 }`） | `behavior` の代入は prime を付けない | `n = n + 1` | partly |
| 13 | `Type: … This value may be empty …`（`n <= c.r.value`） | #3 と同じ | `some c implies …` | yes |
| 14 | `Type: C.p needs one value of A`（`c = C { p: 2, r: 1 }`） | 整数リテラルは `A` に自動で包まれない | `C { p: A(2), r: A(1) }` | partly（`A(2)` と書けとは言わない） |
| 15 | `Type: an integer comparison needs integers`（`n <= c.r`） | #2 と同じ | `c.r.value` | partly |
| 16 | `Type: comparison of different sorts: Set[Nat] and Set[A]`（`n = A(2)`） | `Nat` と `A` は別の型 | `n = 2` か `x.value = 2` | partly |
| 17 | `Syntax: unexpected "expect"`（`reachable R { … } expect reachable`） | 期待は名前の直後に書く | `reachable R expect reachable { … }` | partly |


## 2. 文法のつまずき

### 2.1 `expect` の位置が性質ごとに違う
- 構文: `transition X expect violated on h { … }`
- 期待した形: `transition X on h expect violated { … }`。「どの操作の1歩か」は性質の主語の一部なので、`on h` を名前の直後に置き、判定の期待を本体の直前に置くのが自然だと思った。TLC の `.cfg` でも Alloy の `check X expect 1` でも、期待は最後に付く
- 実際の規則: `"transition" hash_name [ expectation ] [ "on" name ]`。`leads_to` は `名前(引数) expect … with { … }` で、引数の後・`with` の前。ほかは名前の直後。本体の後（`{ … } expect reachable`）は全部誤り
- 重大度: medium（誤り #6・#17。`explain` が位置を教えない）
- 提案: 名前と本体の間の修飾子（`(引数)`・`on 操作`・`expect …`・`with { … }`）の順序を自由にするか、`expect` を本体の直前に固定する。誤りのときは「`expect` は `on` より前」と位置を示す

### 2.2 `data … where` が更新を除かず、`Declarations` 違反になる
- 構文: `data Claim = { paid: Amount, refund: Amount } where { refund.value <= paid.value }`
- 期待した形: Alloy の signature fact と同じく、`where` を満たさない値は存在しないものとして、`Claim { paid: p, refund: r }` を作る遷移は起きない（暗黙のガード）と思った
- 実際の規則: 引数の型としては `where` を満たす値だけを列挙するが、更新で作った値が `where` に反すると `Declarations` が `violated` になり、その先は探索しない。`submit` に `r.value <= p.value` のガードを書かないと、ほかの `holds` も `unknown`（`declaration_violation`）になった
- 重大度: high（試しにガードを外すと `WithinRefund` が `unknown` に変わった。黙って通るわけではないが、「型の制約として書く」と言われた制約をガードにも重ねて書く必要があるのは予想外で、書き忘れると問いの答えが出なくなる）
- 提案: 構築子の位置に `where` を検査するガードを自動で足す書き方（例: `update { claim = Claim! { … } }` か `behavior submit(…) requires-valid`）を用意するか、ガードで裏付けられていない構築子に lint の警告を出す

### 2.3 包んだ値（`data A = Nat`）と整数が混ざらない
- 構文: `A(2)`・`x.value`・`C { p: A(2), r: A(1) }`
- 期待した形: `C { p: 2, r: 1 }`、`x <= 2`。Alloy の `Int` も TLA+ の値も包みがないので、リテラルは期待する型に包まれると思った
- 実際の規則: 包んだ型は別の sort で、リテラルは包まれない（#14・#16）。比較は `.value` で読み出す（#2・#15）
- 重大度: medium（誤り 4 件）
- 提案: 期待する型が包んだ型と決まる位置（構築子のフィールド、`=` の片側が包んだ型の比較）では整数リテラルを自動で包む。`A` と `Int` の順序比較は `.value` を補う

### 2.4 1歩の後の値の書き方が3つあり、`let` は `after(…)` の中で使えない
- 構文: `x'`、`after(x)`、`prev.after(load)`（`transition` の中）
- 期待した形: TLA+ と同じく `x'` 1つ。`let prev = before(t.owner)` の後は `after(prev.load)` と書けると思った
- 実際の規則: 3つとも通る（`t in a.load'` も `holds` を返した）。ただし `let` の名前は `after(…)` の外に置く（#5）
- 重大度: medium
- 提案: `transition` では `x'` に統一し、`after(e)` は `e'` の別名として残す。`let` の名前は前の状態で決まった値として `after(…)` の中でも使えるようにする

### 2.5 操作の書き方が `behavior` と `action` の2つで、区切りの規則が違う
- 構文: `behavior f() { guard { a, b } update { x = 1, y = 2 } }` と `action f() { a  x' = 1 }`
- 期待した形: どちらもカンマで区切れる。`behavior` の `update` でも TLA+ のように `x' = …` と書ける
- 実際の規則: `action` の本体はカンマで区切れない（#11）。`behavior` の代入に prime は付けない（#12）
- 重大度: low
- 提案: `action` の本体でもカンマを許す。`update` の左辺の `x'` は `x` と同じ意味として受け付ける（右辺の `x'` は #312 の意味のまま）

### 2.6 関係の1行を join の形で代入できない
- 構文: `owner[t] = a`
- 期待した形: `t.owner = a`（Alloy の `t.owner' = a`）
- 実際の規則: `name "[" value "]" "=" value` だけ（#4）。レコードのフィールドも同じく `c.r = …` は書けない（#10）
- 重大度: low（CHEATSHEET に書いてある）
- 提案: 左辺 `k.r`（`k` が1つの値）を `r[k]` の糖衣にする。少なくとも誤りのメッセージで `r[k] = …` を案内する

### 2.7 `scope` の長さに名前が要る
- 構文: `scope steps = 4`
- 期待した形: `scope 4`（Alloy の `run {} for 4` に引きずられた）
- 実際の規則: `scope_entry` は `name = integer`・`Int = lo..hi`・`steps = integer`（#7）
- 重大度: low
- 提案: 変えなくてよい。メッセージで `steps = 4` を示す

### 資料の説明不足
- grammar.md の `data` の規則 `[ "where" refinement { "," refinement } ]` に波括弧がなく、`refinement` も定義されていない。実際は `where { … }` が必須で、中は数値比較だけ（#1・#9）
- grammar.md では `import` はファイルの先頭、`instance`・`connect` は `composition` の最上位に書く形になっているが、`fixtures/composition/stores/system.ideal` は `model Stores { import … instance … connect … }` と `model` の中に書いている。試すと、`import` は `model` の外でも中でも通った。どちらが正本か文書から分からない
- `transition` の本体で `x'` が使えることは grammar.md の `atom = hash_name [ "'" ]` からしか読めない。CHEATSHEET は `before(e)`・`after(e)` だけを説明し、`x'` は `update` の取り込み（#312）の文脈でだけ出てくる
- 部品の操作の `export` は、`generate … --public` の対象になるだけで、構成の中で実行できるかには関係しなかった（`export` を外しても `BothBusy` は reachable）。課題文の「構成の外から呼べるように公開する」と CHEATSHEET の「公開する操作」から、`export` がないと実行されないと読んだ
- 接続後の名前は、課題文と CHEATSHEET の表が `left_done` と書き、CHEATSHEET の例と fixture は構成の中で `east.head` と書く。試すと `left.done` も `left_done` も、`on front.accept` も `on front_accept` も通った。どちらを推奨するかが書かれていない
- ideal-tutorial.md の終わりに `record Amount { units: Nat }` とあるが、grammar.md では `record` は誤りにする綴り
- `idealis-check fmt <file>` は標準出力に何も出さず終了コード 0 で終わった。書き換えたのか、差分がなかったのかが分からない
- `explain` は、宣言の途中の構文誤りにも「At the top level, write declarations: …」という最上位の一覧を why として出す（#1・#6）

## 3. 同じことの別の書き方・覚えにくい特例

- 1歩の後の値: `x'`・`after(x)`・`e.after(x)`。前の値: `x`・`before(x)`・`e.before(x)`。`unchanged(x)` も `before(x) = after(x)` の別名
- 部品の名前: `left.done` と `left_done`、`transition … on front.accept` と `on front_accept` が両方通る
- `import` の位置: ファイルの先頭と `model { … }` の中の両方が通る
- 範囲を持つ整数の型: `Int where { 0 <= value <= 2 }`・`Int where { value >= 0, value <= 2 }`・`Nat where { value <= 2 }` が同じ意味（CHEATSHEET が明言）
- 関係の1行の置き換え: `owner[t] = a`、`owner = owner ++ t -> a`（右辺が空でありえないときだけ。空でありうると型エラー）、`owner = owner - t -> Agent + t -> a`
- 操作の2つの形: `behavior`（`guard`・`update`、代入は `x = …`、カンマ可）と `action`（条件と `x' = …` を並べる、カンマ不可）
- `expect` の位置: 多くは名前の直後、`transition` は `on` の前、`leads_to` は引数の後で `with` の前
- 区切り: `guard`・`init`・性質・`update` は空白・改行・カンマのどれでもよいが、`action` の本体はカンマ不可、`update` では `and` 不可
- 包んだ値の読み出しは `value`（`data A = Nat` の `x.value`、`where { value <= 2 }`）で、レコードはフィールド名（`where { refund.value <= paid.value }`）。`value` は予約された名前のように振る舞う
- 名前の付いた選択肢: `enum` のメンバーは `T1` と書くが、引数のない `variant` のタグは `Ready()` と括弧が要る
- `export` が3つの意味を持つ: 型の `export enum`（ほかのファイルから読める）、`export model`（部品）、`export behavior`（`generate --public` の対象。構成の中での実行可否には関係しない）
- `transition … on 操作` の本体では、印のない状態名が操作前の値を表す。`invariant`・`reachable` では現在の値。同じ字面の意味が性質の種類で変わる
- `lone` の値の数値比較は `some x implies …` が要るが、等値比較（`claim = Claim { … }`）には要らない
- 条件の中の Bool の `=` は、`and`・`or`・`implies` の隣では括弧が要るが、`iff` の隣では要らない（CHEATSHEET の特例）
