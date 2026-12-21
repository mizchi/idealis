# `.ideal` 初回利用のレビュー（V7・V8・V9）

書いたファイルは `refund.ideal`、`handover.ideal`、`intake/types.ideal`・`front.ideal`・`worker.ideal`・`system.ideal`。どれも検査器で読み込め、指定された判定になった（`fmt --check` も差分なし）。自分で決めた判定は次のとおり。

- `SloppyMoves`: `violated`（深さ 2。`take` の後の `sloppyHandover` で、前の担当者の受け持ちにチケットが残る）
- `Consistent`: `violated`（深さ 2。同じ手順で、担当者でない人の受け持ちにチケットが残る）
- `left_OnlyFromInbox`・`right_OnlyFromInbox`: `violated`（深さ 3。受付、処理、取り下げの順）
- `ProcessedTwice`: `reachable`（深さ 3。2つの処理の部品は互いの処理を知らないので、同じ仕事を両方が処理できる）

## 1. 誤りの記録

本番のファイルを書いている間に検査器が出した構文・型の誤りは **0 件**だった。3課題とも、CHEATSHEET の例（`data … where`、`r[k] = e`、`transition … on` の `let prev = …` と `prev.after(load)`、`fixtures/composition/stores`）をほぼそのまま写して書いたため。

0 件では文法の評価にならないので、書く途中で「最初はこう書きかけた」形を実際に検査器にかけた。下の 20 件はその記録で、本番のファイルには入っていない（試した形は `out/B/.probe/` に残っている。消そうとしたが削除の操作が許可されなかった）。

| # | 試した形 | メッセージ（短縮） | 実際の原因 | 直し方 | 役立ったか |
|---|---|---|---|---|---|
| 1 | `data Amount = 0..2` | `Syntax: expected a name, got "0"`（`explain` は `data Name = Type [where {…}]` を示す） | `data` の右辺は型名か `{…}` だけ。範囲は `where` に書く | `data Amount = Int where { 0 <= value <= 2 }` | partly（`explain` を使えば形は分かるが、範囲の書き方は出ない） |
| 2 | `update { claim.refund = Amount(…) }` | `update assigns whole variables: rebuild claim with Type { …, refund: value }, copying the other fields` | フィールドだけの代入はない | `claim = Claim { paid: claim.paid, refund: … }` | yes |
| 3 | `guard { refunded < claim.refund.value }`（`some claim` なし） | `This value may be empty. Check presence with some` | `lone` の変数の中身を数として読むには存在の確認が先に要る | `guard { some claim, … }` | yes |
| 4 | `update { claim = none; refunded = 0 }` | `unexpected character ';'` | 区切りはカンマ・空白・改行だけ | `,` にする | partly（何を使えばよいかは言わない） |
| 5 | `refunded += 1` | `expected =, got "+"` | 複合代入はない | `refunded = refunded + 1` | partly |
| 6 | `refunded = claim.refund` | `comparison of different sorts: Set[Nat] and Set[Amount]: Amount wraps Int, so read its number as x.value, or make one with Amount(n)` | 包んだ型は中の整数と比較できない | `claim.refund.value` | yes |
| 7 | `Claim { paid: Amount(2), refund: 1 }` | `Claim.refund needs one value of Amount`（位置は `reachable` の行頭） | リテラルは `Amount` に自動で包まれない | `refund: Amount(1)` | partly（位置がフィールドでなく性質の先頭を指し、`Amount(1)` の案内がない） |
| 8 | `var claim: Claim?` | `unexpected character '?'` | 「高々1つ」は多重度 `lone` で書く | `var claim: lone Claim` | no |
| 9 | `claim = null` | `unknown name null` | 空は `none` | `claim = none` | no |
| 10 | `load[t.owner] = t.owner.load - t, load[a] = a.load + t` | `handover: load assigned twice` | 行の置き換えは1つの変数に1回だけ | `load = load - t.owner -> t + a -> t` | partly（理由は分かるが代わりの書き方が出ない） |
| 11 | `transition SloppyMoves on sloppyHandover expect violated {` | `expect comes right after the name: transition SloppyMoves expect … on sloppyHandover { … }` | `expect` は名前の直後 | 順序を入れ替える | yes |
| 12 | `t not in after(prev.load)` | `transition binding prev must be used outside before/after: … write prev.after(r)` | `let` の名前は `after(…)` の中に書けない | `prev.after(load)` | yes |
| 13 | `(a in t.owner) == (t in a.load)` | `expected a name, got "="` | `==` はない。Bool の等値は `=` か `iff` | `a in t.owner iff t in a.load` | no |
| 14 | `T1.owner = Agent.A1` | `join needs a binary relation` | `.` は常に join。列挙のメンバーを型名で修飾できない | `A1` と書く | no（join の話になり、修飾が原因だと分からない） |
| 15 | `transition HandoverMoves on handover(t, a) {` | `expected {, got "("` | `on` には操作名だけ。引数は暗黙に同じ名前で読める | `on handover {` | partly |
| 16 | 処理の部品で `inbox = inbox - j` | `left_process cannot write inbox` | `port read` は書けない | 書かない | partly（`read` ポートだからという理由が出ず、名前が `left_process` の接続後の形） |
| 17 | `connect inbox -> front.inbox` | `expected connect INSTANCE.PORT <- STATE` | 向きは `<-` だけ | `connect front.inbox <- inbox` | yes |
| 18 | `instance left, right = Worker` | `expected instance NAME = MODEL` | 1行に1インスタンス | 2行に分ける | yes |
| 19 | 根に `expect { left.OnlyFromInbox violated }` だけを書く | `expect comes right after a property's name, before its body` | 部品の性質の期待は `config 名前 { } expect { … }` に書く | `config wired { } expect { … }` | partly（性質の `expect` の話をされ、`config` に書くことは出ない） |
| 20 | `connect right.inbox <- inbox` を書き忘れる | `right is missing port inbox` | すべてのポートをつなぐ必要がある | 足す | yes |

合計: 本番 0 件、試した形 20 件（yes 8、partly 8、no 4）。

## 2. 文法のつまずき

### 2.1 整数の範囲の型を `data` で書けない（中）

- 構文: `data Amount = Int where { 0 <= value <= 2 }`
- 期待した形: `data Amount = 0..2`。TypeScript の `type Amount = 0 | 1 | 2` や SQL の `CHECK (amount BETWEEN 0 AND 2)` に近いものとして、範囲を型の右辺に書けると思った。しかも同じ言語で `entity Month = 1..maxMonth` と `behavior step(d: 0..2)` は範囲を書ける。
- 実際: `data` の右辺は型名か `{…}`。範囲は `where` の比較で書く。`expected a name, got "0"` は範囲が書けないことを言わない。
- 提案: `data Amount = 0..2` を `data Amount = Int where { 0 <= value <= 2 }` の略記として受け付ける。受け付けないなら、`data X = lo..hi` を見たときに `where` の形を案内する。

### 2.2 包んだ型にリテラルを直接書けない（中）

- 構文: `Claim { paid: Amount(2), refund: Amount(1) }`、`claim.refund.value <= paid.value`
- 期待した形: `Claim { paid: 2, refund: 1 }`、`claim.refund <= claim.paid`。TypeScript の branded type でもリテラルは `as Amount` 1回で済み、Go の `type Amount int` なら型なし定数 `2` はそのまま `Amount` に入る。
- 実際: `Amount(n)` で包み、比較は `.value` で取り出す。V7 のモデルは `.value` が 9 回、`Amount(…)` が 5 回出てきて読みにくい。`refund: 1` の誤り（`Claim.refund needs one value of Amount`）は位置が性質の先頭で、どこを直すか探した。
- 提案: Go の型なし定数と同じく、整数リテラルは期待する型が `Int` か `Nat` を包む `data` のとき、その型に包んで読む。同じ `data` どうしの順序比較（`claim.refund <= claim.paid`）も、中の整数の比較として許す。

### 2.3 レコードの1フィールドだけを変える書き方がない（中）

- 構文: `claim = Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }`
- 期待した形: `claim.refund = …`（SQL の `UPDATE … SET refund = refund - 1`）か、TypeScript の `{ ...claim, refund: … }`。
- 実際: 変数全体を作り直す。メッセージ（#2）は丁寧だが、フィールドが増えると全フィールドの写しを書くことになり、写し間違えると「支払額は変わらない」という決まりを壊すモデルになる。
- 提案: `claim = claim with { refund: … }` か `Claim { ..claim, refund: … }` を足す。

### 2.4 同じ関係の2行を置き換えられない（中、誤ったモデルになりうる）

- 構文: `load = load - t.owner -> t + a -> t`
- 期待した形: 前の担当者の行と新しい担当者の行を別々に `load[t.owner] = …, load[a] = …`。SQL なら2行の UPDATE、Go なら map への2回の代入。
- 実際: `r[k] = e` は1つの変数に1回だけで、2回書くと `load assigned twice`。集合の演算で書くしかなく、そのときは `->` が `-`・`+` より強いという結合の表（強さ 3 と 5）に頼る。`(load - t.owner) -> t` と括弧を誤って置くと別の意味になる。
- 提案: キーが異なると型検査で分かる（ガードで `a not in t.owner`）場合に限って、同じ変数への `r[k1] = …, r[k2] = …` を許す。許さないなら、`assigned twice` のメッセージに `r - k1 -> X + k2 -> Y` の形を添える。

### 2.5 `transition` の `let` は `after(…)` の中で読めない（中）

- 構文: `let prev = t.owner` の後に `t not in prev.after(load)`
- 期待した形: `t not in after(prev.load)`。`prev` は手の前に決まった定数なので、`after` の中で読んでも意味は一意だと思った。
- 実際: 束縛は `before/after` の外に置き、`prev.after(load)` と「値.after(関係)」の形で書く。メッセージ（#12）が正しい形を出すので詰まりはしないが、`after` が関数にも join の右辺にもなる形は初見で読めなかった。
- 提案: `after(…)` の中の `let` の名前を、手の前に固定した値として読む。

### 2.6 `expect` の位置が `on` の前に固定されている（低）

- 構文: `transition SloppyMoves expect violated on sloppyHandover { … }`
- 期待した形: `transition SloppyMoves on sloppyHandover expect violated { … }`（「何の手について」→「期待」の順のほうが英語として自然）。
- 実際: `expect` は名前の直後。メッセージ（#11）が正しい順を示すので費用は小さい。
- 提案: `on 名前` の後の `expect` も受け付ける。

### 2.7 部品の性質の期待を書く場所（中）

- 構文: 根に `config wired { } expect { left.OnlyFromInbox violated, right.OnlyFromInbox violated }`
- 期待した形: 根のモデルに `expect { left.OnlyFromInbox violated }` だけを書く。中身のない `config` を、期待を書くためだけに作る理由が分からなかった。
- 実際: 文法上、期待を上書きできる場所は性質の名前の後か `config … expect { … }` だけ。さらに、部品の中に `invariant OnlyFromInbox expect violated { … }` と書いても受け付けられ、同じ判定・終了コード 0 になった。grammar.md は「根のモデルの config に書く」とするので、どちらが正しいのか迷った。
- 提案: 根に `expect { inst.Prop verdict, … }` という宣言を足すか、部品の中の `expect` を禁止して1つの書き方にそろえる。

### 2.8 列挙のメンバーを型名で修飾できず、誤りが join の話になる（低）

- 構文: `A1`
- 期待した形: `Agent.A1`（TypeScript の `enum`、Go の定数の慣習）。
- 実際: `.` は join なので `join needs a binary relation` という、原因と関係のない誤りになる。
- 提案: 左辺が `enum` の型名で右辺がそのメンバーなら、`write A1` と案内する。

### 2.9 空と「高々1つ」の綴り（低）

- 構文: `var claim: lone Claim`、`claim = none`
- 期待した形: `Claim?`・`null`（TypeScript）、`nil`（Go）、`NULL`（SQL）。
- 実際: `unexpected character '?'`、`unknown name null` で、どちらも `lone`・`none` を案内しない。
- 提案: `?` の型、`null`・`nil` の名前を見たら `lone` と `none` を案内する。

### 2.10 Bool の等値に `==` がない（低）

- 構文: `a in t.owner iff t in a.load`、または `(a in t.owner) = (t in a.load)`
- 期待した形: `==`。
- 実際: `expected a name, got "="` で、`==` が原因だと読み取りにくい。
- 提案: `==` を見たら `=`（条件どうしなら `iff`）を案内する。

### 資料の説明不足

- **部品の `export behavior` の意味**: 課題は「操作は構成の外から呼べるように公開する」と言い、grammar.md は「単独の手になるかは `export` ではなく `instance … steps` で決まる」と言う。`export` を付けなくても接続後の手になるのか、付けると何が変わるのか（`generate --public` の対象になるだけ）を、部品を書く節の例の近くで説明してほしい。
- **`r[k] = e` が1回だけという制限**: CHEATSHEET の長い段落の中ほどにある。V8 のような「2人の間で移す」は典型的なので、`r - k1 -> X + k2 -> Y` の例を表に出してほしい。
- **`lone` のレコードを数として読む前の `some`**: CHEATSHEET の何か所かに分かれている。`data` の節にまとめて書いてほしい。
- **`transition` で引数を読む規則**: `on handover` だけで `t` と `a` が読めることは CHEATSHEET の本文にはあるが、grammar.md の `transition` の説明にはない。
- **`Int where { 0 <= value <= 2 }` と `Nat where { value <= 2 }` が同じこと**: 書いてはあるが、`scope Int` との関係（`where` の上限と `scope Int` の上限のどちらが効くか）が型の説明からは分からない。
- **期待を書く場所の一覧がない**: 性質の `expect`、`config … expect`、`--expect`、部品の中の `expect` が別々の節にある。
- **zsh で `2>&1 >/dev/null` とすると JSON が両方に出る**: 検査器の問題ではないが、標準出力と標準エラーに何が出るかを README の冒頭にまとめてほしい。

## 3. 同じことの別の書き方・覚えにくい特例

- **手の前と後の読み方が4通り**: `transition` の中で、印のない `x`、`before(x)`、`after(x)`、`x'` があり、`let` の名前だけは `prev.after(load)` と join の右辺に `after` を書く。さらに `update` の中の `x'` は「取り込んだ操作がこの手で代入する値」で、性質の中の `x'` とは別の意味。
- **範囲の型が `entity` と `data` で別の書き方**: `entity Month = 1..maxMonth` は範囲を右辺に書け、`data Amount = Int where { 0 <= value <= 2 }` は書けない。引数 `d: 0..2` も書ける。
- **`Nat` と `Int where { value >= 0 }`、`Nat where { value <= 2 }` と `Int where { 0 <= value <= 2 }`**: 同じ値をとる書き方が2つずつある。
- **行の置き換えが3通り**: `r[k] = e`、`r ++ k -> e`（`e` が空でありうると型エラー）、`r - k -> X + k -> e`。どれを使うかは `e` が空でありうるか、行が1つか2つかで変わる。
- **部品の名前が2通り**: 根のソースで `left.done` と `left_done` のどちらも読める（試して確認）。誤りのメッセージと結果の JSON は `left_process`・`left_OnlyFromInbox` の下線の形を使うので、ソースの `left.process` と対応づけるのに一手間かかる。
- **部品の性質の期待が2か所に書ける**: 部品の中の `invariant X expect violated` と根の `config 名前 { } expect { inst.X violated }`。後者は中身のない `config` を作るためだけに書く。
- **区切りの規則がブロックで違う**: `guard`・`init`・性質はカンマ・空白・改行のどれでもよく、`update` も同じだが `and` は誤り。`;` はどこでも誤り。`config` の項目と `connect`・`instance` は1つずつ。
- **Bool の等値**: `iff` と括弧付きの `=` が同じ意味で、括弧なしの `=` は `and`・`or` の隣では型エラー、値の位置では `flag = (stage = Run)` のように括弧が要る。
- **引数のないタグと `enum` のメンバー**: `variant` の引数のないタグは `Ready()` と括弧が要り、`enum` のメンバーは `A1` と括弧なし。
- **`export` の意味が宣言で違う**: `export enum` はほかのファイルから読めるようにする、`export model` は部品にする、`export behavior` は公開の対象にするだけで、手になるかどうかは決めない。
- **`expect` の位置**: 名前の直後（`transition X expect violated on op`、`leads_to Y(x: T) expect violated with { … }`）。`on` や引数との順序が性質の種類ごとに違って見える。
