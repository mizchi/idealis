# `.ideal` 初回利用のレビュー（V7・V8・V9）

書いたファイルは `out/C/refund.ideal`、`out/C/handover.ideal`、`out/C/intake/{types,front,worker,system}.ideal`。最終版の判定は次のとおりで、どれも検査器の終了コードは 0。

| モデル | 性質 | 判定 |
| --- | --- | --- |
| Refund | `WithinRefund` / `FullRefund` / `AmendedAfterPay` / `Declarations` | holds / reachable / reachable / holds（すべて complete） |
| Handover | `HandoverMoves` / `SloppyMoves` / `HandoverKeepsOthers` / `Consistent` | holds / violated / holds / violated |
| Intake | `InboxWasAccepted` / `BothBusy` / `ProcessedTwice` / `left_OnlyFromInbox` / `right_OnlyFromInbox` | holds / reachable / reachable / violated / violated |

自分で判定を決めた性質の理由: `SloppyMoves` と `Consistent` は、`sloppyHandover` が前の担当者の `load` にチケットを残すので violated。`OnlyFromInbox` は、処理した後に `front.withdraw` が受付箱から仕事を出せるので violated。`ProcessedTwice` は、2 つの処理の部品が互いの処理を知らないので、同じ仕事を両方が処理でき reachable。

## 1. 誤りの記録

### 1-a. 課題のモデルを書く過程で出た誤り

**0 件。** 3 課題とも、最初に書いた版が構文・型の誤りなしで読み込まれ、指定の判定になった。書く前に `docs/grammar.md`、CHEATSHEET の「宣言と式」「読み方の規則」「値を扱う」「同じ部品を二度つなぐ」、`payment-refined.ideal`、`fixtures/composition/stores/` を読み、ほぼそのまま写したため。初学者が自然に書きそうな別の書き方で誤りが出るかは、下の 1-b で別に試した。

### 1-b. 書いている途中に迷った別の書き方を試したときの誤り（意図して起こした）

最終版のファイルを 1 か所だけ書き換えたコピーを `scratchpad/probe/` に置いて検査した。課題の作成中の誤りとは区別するため、件数も分けて数える。

| # | 書いたもの（短縮） | メッセージ（短縮） | 実際の原因 | 直し方 | 役立ったか |
| --- | --- | --- | --- | --- | --- |
| p1 | `refunded <= claim.refund` | `Type: an integer comparison needs integers: Amount wraps Int, so read its number as x.value` | `data` で包んだ値は整数として比較できない | `claim.refund.value` | yes |
| p2 | `update { claim.refund = Amount(…) }` | `Syntax: expected =, got "."`。explain は「代入は `and` で区切らない」 | フィールドだけを書き換える構文がない | `claim = Claim { paid: claim.paid, refund: … }` と全体を作り直す | partly（位置は正しいが、全体を作り直すという直し方が出ない。explain の why は `and` の話で的外れ） |
| p3 | `Amount(…)` の代わりに `claim.refund - 1` | `Type: set operation of different sorts: Set[Amount] and Set[Nat]: … read its number as x.value, or make one with Amount(n)` | 包んだ型に算術を使えない | `Amount(claim.refund.value - 1)` | yes（ただし「set operation」という語は、値オブジェクトの引き算をしたつもりの読み手には意外） |
| p4 | `guard { refunded < claim.refund.value }`（`some claim` なし） | `Type: an integer comparison needs exactly one integer on each side. This value may be empty. Check presence with some` | `lone` の値を `some` で確かめずに比較した | `some claim` を先に書く | yes |
| p5 | `data Amount = Int where { value in 0..2 }` | `Syntax: expected a numeric comparison in where`。explain は ``unexpected `` `` | `where` には数の比較しか書けない | `0 <= value <= 2` | partly（本文は正しいが、explain の why が「`in` で集合を検査できる」と書き、`where` の規則と食い違う。字句が空で表示される） |
| p6 | `reachable { claim.paid = 2, … }` | `Type: comparison of different sorts: Set[Amount] and Set[Nat]: …` | p1 と同じ | `claim = Claim { paid: Amount(2), … }` か `.value` | yes |
| p7 | `data Amount = 0..2` | `Syntax: expected a name, got "0"` | `data` は範囲を土台にできない（`entity X = lo..hi` はできる） | `Int where { … }` | no（なぜ範囲を書けないか、何を書くかが出ない） |
| p8 | `guard { refunded < claim.refund.value, some claim }` | p4 と同じ | `some` による絞り込みはガード内の**順序**に依存する | `some claim` を前に移す | partly（`some` は書いてあるので、メッセージだけでは順序が原因と分からない） |
| h1 | `transition HandoverMoves on handover expect holds { … }` | `Syntax: HandoverMoves: expect comes right after the name: transition HandoverMoves expect … on handover { … }` | `expect` は名前の直後 | 並べ替え | yes |
| h7 | `let prev = t.owner` の後に `after(prev.load)` | `Type: transition binding prev must be used outside before/after` | `let` の束縛を `after(...)` の中で使えない | `prev.after(load)` | partly（禁止は分かるが、代わりの書き方が出ない） |
| v2 | `port inbox: write set Job` | `expected port read\|write NAME: SHAPE` | 向きは `port` の直後 | `port write inbox: set Job` | yes |
| v3 | `connect inbox -> right.inbox` | `expected connect INSTANCE.PORT <- STATE` | 向きが `<-` 固定 | `connect right.inbox <- inbox` | yes |
| v4 | `connect right.inbox` を書き忘れ | `right is missing port inbox` | ポートをつないでいない | `connect` を足す | yes（本文は十分。explain の why「式の型が使う場所に合わない」は的外れ） |
| v5 | 処理の部品の `update` に `inbox = inbox` | `worker.ideal:9:10: left_process cannot write inbox` | `read` ポートに代入した | 削除 | yes（部品のファイルの行を指すのに、名前は接続後の `left_process` で出る点は少し混乱する） |
| v9 | `port read inbox: Job`（多重度なし） | `left.inbox requires one Job, but inbox has set Job` | 多重度を省くと `one` 扱い | `set Job` | partly（行番号が出ない） |

**合計: 課題作成中 0 件、意図した試行 15 件（構文 6 件、型・接続 9 件）。**

このほか、誤りにならずに意味だけが変わった試行が 1 件ある（2-2 で扱う）。

## 2. 文法のつまずき

### 2-1. ガードの中で `some` による絞り込みが順序に依存する（中）

- 構文: `guard { some claim, refunded < claim.refund.value }` は通り、`guard { refunded < claim.refund.value, some claim }` は型エラー（p8）。
- 期待した形: grammar.md と CHEATSHEET は「`guard` の中は … 条件はすべての `and`」と書く。`and` は可換なので、順序は関係ないと読んだ。DDD の仕様（Specification パターン）でも、前提条件の列挙順に意味はない。
- 実際の規則: 前の条件で `some` と分かった値だけを、後の条件で単一の値として扱う。
- 提案: ガード全体の連言から存在の前提を集めて、順序に関係なく絞り込む。順序に依存させるなら、文法の正本の `guard` の説明に「存在の確認は使う条件より前に書く」と明記し、エラーメッセージに「`some claim` はあるが、この条件より後にある」と出す。

### 2-2. `implies` と `and` を括弧なしで混ぜると、誤りにならずに意味が変わる（高）

- 構文: `all t: Ticket, a: Agent | a in t.owner implies t in a.load and t in a.load implies a in t.owner`（h5）。
- 期待した形: 「A ならば B、かつ B ならば A」のつもりで書いた。日本語や業務ルールの文章では「かつ」で文が区切れるように読める。
- 実際の規則: `and` が `implies` より強く、`implies` は右結合なので `A implies ((B and B) implies A)` になる。誤りにならず、`Consistent` が violated ではなく **holds** になった。期待を書いていたので終了コード 1 で気づけたが、期待を書かない性質なら誤ったモデルのまま残る。
- 提案: `iff` の連鎖を誤りにしているのと同じく、`implies` と `and`・`or` が括弧なしで隣り合う形を誤りにし、括弧を求める。少なくとも警告を出す。

### 2-3. 値オブジェクトの一部だけを変えた値を作る構文がない（中）

- 構文: 返金額だけを 1 減らすのに、`claim = Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }` と全フィールドを書き直した。`claim.refund = …` は構文エラー（p2）。
- 期待した形: DDD の値オブジェクトは不変なので、全体を作り直すこと自体は自然。ただ、ふだん使う言語のコピー構文（TypeScript の `{ ...claim, refund: … }`、Kotlin の `claim.copy(refund = …)`、Rust の `Claim { refund: …, ..claim }`）がほしい。フィールドが増えると、書き写し漏れで別のフィールドを意図せず変えるおそれがある。
- 実際の規則: 構築子に全フィールドを書く。
- 提案: `Claim { refund: …, ..claim }` か `claim with { refund: … }` を足す。意味は全体の作り直しと同じにする。

### 2-4. 包んだ数値の読み書きに `.value` と `Amount(n)` が毎回要る（低）

- 構文: `refunded < claim.refund.value`、`Amount(claim.refund.value - 1)`、`claim = Claim { paid: Amount(2), refund: Amount(2) }`。`claim.refund - 1` や `claim.paid = 2` は型エラー（p1・p3・p6）。
- 期待した形: 値オブジェクトを別の型にするのは DDD の意図どおりで、`Amount` と `Fee` を混ぜられないのは良い。ただ、`Amount` と整数リテラルの比較（`claim.paid = 2`）までは拒まなくてもよいと感じた。
- 実際の規則: 包んだ値と整数は常に別の型。
- 提案: 現状のままでよい。整数リテラルとの比較だけは、`Amount(2)` に読み替えて受け付けることを検討してほしい。メッセージは十分に分かりやすい。

### 2-5. `where` に範囲（`in lo..hi`）が書けず、`data` の土台にも範囲を書けない（低）

- 構文: `data Amount = Int where { value in 0..2 }`（p5）と `data Amount = 0..2`（p7）はどちらも構文エラー。`data Amount = Int where { 0 <= value <= 2 }` は通る。
- 期待した形: 課題文の「0 から 2 の整数」をそのまま書きたかった。`entity Month = 1..maxMonth` や引数の `d: -k..k` では範囲を書けるので、`data` でも書けると思った。
- 実際の規則: `refinement = number { compare number }` で、`in` は含まれない。
- 提案: `where` の `refinement` に `number "in" integer ".." integer` を足す。

### 2-6. 性質の `expect` の位置が `on` より前に固定されている（低）

- 構文: `transition SloppyMoves expect violated on sloppyHandover { … }`。`… on sloppyHandover expect violated { … }` は構文エラー（h1）。
- 期待した形: 「どの操作についての性質か」は名前と一体で、「期待する判定」は最後に添えるものと考えた。
- 実際の規則: `expect` は名前の直後。メッセージが正しい順序を示すので、直すのは簡単だった。
- 提案: どちらの順序も受け付ける。あるいは `fmt` が正しい順序に並べ替える。

### 2-7. `transition` の `let` の束縛を `after(…)` の中で使えない（低）

- 構文: `let prev = t.owner` の後、`t not in after(prev.load)` は型エラー（h7）。`t not in prev.after(load)` は通る。
- 期待した形: `after(x.load)` は「操作後の x の受け持ち」と読めるので、束縛 `prev` を中に書けると思った。
- 実際の規則: 束縛は `before`・`after` の外で使い、`after` は状態の名前を包む。
- 提案: `after(prev.load)` を `prev.after(load)` と同じ意味に読む。読めない場合は、メッセージに `prev.after(load)` と書き方を出す。

### 2-8. `->` が `+`・`-` より強いので、更新の式が読みにくい（低）

- 構文: `load = load - t.owner -> t + a -> t`。意図どおり `(load - (t.owner -> t)) + (a -> t)` になった。
- 期待した形: 動作は正しいが、初見では `t.owner -> (t + a) -> t` のようにも読めて不安になり、括弧を付けた版（h6）でも試して同じ結果か確かめた。
- 提案: 文法の変更は要らない。`fmt` が `->` の項に括弧を付けて出力するか、CHEATSHEET の例を括弧付きにしてほしい。

### 資料の説明不足

- **部品の性質の期待をどこに書くか。** `OnlyFromInbox` は接続した構成の中でだけ violated になる。部品の中に `invariant OnlyFromInbox expect violated` と書いたら通ったが、部品を単体で、または取り下げのない別の構成で使うと、この期待は外れる。構成の側から `left.OnlyFromInbox` の期待を書く方法は資料に見つからなかった。
- **`export behavior` と「構成の外から呼べる」の関係。** 課題文は「操作は構成の外から呼べるように公開する」と言い、`export behavior` と書いた。ただ、`export` を外しても検査結果は同じだった（v6）。grammar.md の「単独の手になるかは `export` ではなく `instance … steps` で決まる」を読めば分かるが、初学者は `export` が「外から呼べる＝手になる」の意味だと思う。`instance … steps none` にすると `left` が動かなくなる（v7）という対比を、例で 1 つ示してほしい。
- **`explain` の説明が本文と食い違う。** p5 では why が「`in` で集合を検査できる」と書くが、`where` では `in` を使えない。字句が ``unexpected `` `` と空で表示される。v4 の why「式の型が使う場所に合わない」は、ポートのつなぎ忘れの説明になっていない。p2 の why は `and` の区切りの話で、フィールド代入には関係しない。
- **`lone` の値オブジェクトを空にする書き方が場所で違う。** `init` では `no claim`、`update` では `claim = none`。CHEATSHEET の「値を扱う」に書いてあるが、grammar.md には書かれていない。
- **`transition` の本体で、修飾のない名前が操作前の値を指すこと。** これは CHEATSHEET の 1 段落にだけあり、grammar.md の `transition` の EBNF の近くにない。`let prev = t.owner` が操作前の担当者になるかは、試すまで確信が持てなかった。

## 3. 同じことの別の書き方・覚えにくい特例

- **キーの行の置き換えが 3 通りある。** `owner[t] = a`、`owner = owner ++ t -> a`、`owner = owner - t -> Agent + t -> a`（h2 でどれも同じ判定）。しかも `++` は右辺が空になりうると型エラーになり、`r[k] = e` へ案内される。「行を置き換えるなら `r[k] = e`」の 1 つに寄せてよいと思う。
- **集合値の関係への追加も 2 通りある。** `load = load + a -> t` と `load[a] = a.load + t`（h3 で同じ判定）。
- **名前空間の名前が 2 通りある。** 構成の中で `front.seen` と `front_seen` のどちらでも読める（v1）。結果の名前は下線の形なのに、ソースはドットの形で書くよう求めている。
- **`import` を書ける場所が 2 つある。** ファイルの先頭とモデルの中で、意味は同じ。部品のファイル（`front.ideal`）では先頭に、根（`system.ideal`）では例に合わせてモデルの中に書いたので、1 つの課題の中で書き方が揃わなかった。
- **範囲を書ける場所と書けない場所がある。** `entity X = lo..hi` と引数の `d: -k..k` は書けるが、`data X = lo..hi` と `where { value in lo..hi }` は書けない（p5・p7）。
- **同じ整数の型の書き方が 2 通りある。** `data Amount = Nat where { value <= 2 }` と `data Amount = Int where { 0 <= value <= 2 }`。CHEATSHEET 自身が「どちらで書いても検査の結果は同じ」と書いている。比較の連鎖 `0 <= value <= 2` は同じ向きのときだけ許され、向きの混ざった連鎖や `=` を含む連鎖は誤りになる。
- **`transition` の中で `s` と `before(s)` が同じ意味。** 修飾なしと `before(…)` の 2 通りがある一方、`after` は必ず書く必要がある。
- **区切りの規則がブロックごとに少しずつ違う。** `guard`・`init`・性質は空白・改行・カンマのどれでも `and` になる。`update` も同じ区切りだが、`and` は誤り。量化子の本体は次のカンマで終わるので、`all x: R | x in a, r in b` の `r in b` は量化子の外になる。改行で並べた条件と、カンマで並べた条件の量化子の範囲が違うことになり、覚えにくい。
- **Bool の `=` が場所で読み方を変える。** `update` の `flag = a or b` は `a or b` の代入だが、条件の中では同じ字面が型エラーになる。CHEATSHEET が理由を説明しているが、特例として覚える必要がある。
- **引数のない `variant` のタグだけ括弧が要る。** `Ready()` と書き、`enum` のメンバーは `Done` と括弧なしで書く。今回は使わなかったが、`data` の `Amount(2)` と並べると、どの型で括弧が要るかが揃っていない。
- **`expect` は名前の直後に固定。** `on`・`with`・引数のある性質（`leads_to Y(x: T) expect violated with { … }`）では、`expect` が名前と引数のあいだ、`on` や `with` の前に入る。性質の種類ごとに、名前の後ろに続く部品の順序を覚える必要がある。
