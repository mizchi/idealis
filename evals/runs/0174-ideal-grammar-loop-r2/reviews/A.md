# `.ideal` 初回利用のレビュー（V7・V8・V9）

書いた人の背景: 業務で TLA+ と Alloy を使っている。`.ideal` は初めて。`docs/grammar.md` と CHEATSHEET の該当節（宣言と式、読み方の規則、性質の選び方、値を扱う、同じ部品を二度つなぐ）と `fixtures/composition/stores/`、`examples/model-patterns/payment-data/` を読んでから書いた。

最終結果（`bin/idealis-check` の実行で確認）:

| ファイル | 性質 | 判定 | 終了コード |
| --- | --- | --- | --- |
| `refund.ideal` | `WithinRefund` holds、`FullRefund` reachable（depth 3）、`AmendedAfterPay` reachable（depth 2）、`Declarations` holds | すべて complete | 0 |
| `handover.ideal` | `HandoverMoves` holds、`SloppyMoves` violated（depth 2）、`HandoverKeepsOthers` holds、`Consistent` violated（depth 2）、`Declarations` holds | すべて complete | 0 |
| `intake/system.ideal` | `InboxWasAccepted` holds、`BothBusy` reachable（depth 3）、`ProcessedTwice` reachable（depth 3）、`left_OnlyFromInbox`・`right_OnlyFromInbox` violated（depth 3）、`Declarations` holds | すべて complete | 0 |

`fmt --check` も全ファイルで差分なし。

## 1. 誤りの記録

課題のモデルを書く過程で、検査器が構文・型の誤りを報告したことは一度もなかった。3つのモデルとも最初の実行で読み込め、指定の判定になった。

**合計: 0 件**

| メッセージ | 実際の原因 | 直し方 | 役に立ったか |
| --- | --- | --- | --- |
| （なし） | | | |

この数字は「文法がつまずかせなかった」ことを意味しない。先に CHEATSHEET の例（`payment-refined.ideal`、`stores/`、`transition … on` と `let` の例）をほぼそのまま写して書いたので、誤りが出なかった。そのため、モデルが通った後に、TLA+ / Alloy の利用者として最初に書きそうな形を意図的に試した（下の表。課題の誤りとしては数えない）。2節の根拠はこの試行の結果。試行に使ったファイルは `out/A/probes/` に残っている（削除しようとしたが実行環境の権限で拒否された）。

| 試した形 | メッセージ（短縮） | 役に立つか |
| --- | --- | --- |
| `update { refunded' = refunded + 1 }` | `Syntax: expected =, got "'"` | no（`action` 形式や `'` の意味に触れない） |
| `update { claim.refund = Amount(…) }` | `Syntax: expected =, got "."` | no（全体を作り直せと言わない。explain も一般論のみ） |
| `data Claim = {…} where { refund <= paid }` | `Type: Claim: where field refund must be Int or Nat` | partly（`.value` を書けと言わない） |
| `refunded <= claim.refund` | `Type: … Amount wraps Nat, so read its number as x.value` | yes |
| `update { claim = none and refunded = 0 }` | `Syntax: a condition written as a value compares with = only inside parentheses` | partly（本文は誤誘導。explain の why に「`and` で区切らない」とある） |
| `transition SloppyMoves on sloppyHandover expect violated` | `Syntax: … expect comes right after the name: transition SloppyMoves expect … on sloppyHandover { … }` | yes |
| `transition HandoverKeepsOthers { … }`（`on` を忘れて `t` を読む） | `Type: unknown name t` | partly（`on 操作` を書けば引数が読めることを言わない） |
| `let prev = before(t.owner)` の後で `after(prev.load)` | `Type: transition binding prev must be used outside before/after` | yes |
| `var owner: Ticket lone -> lone Agent`（Alloy の左側の多重度） | `Syntax: expected ->, got "lone"` | partly |
| ルートに `expect left.OnlyFromInbox violated` | `Syntax: expect comes right after a property's name …` | partly（`config … expect {}` を案内しない） |
| `connect inbox -> left.inbox` | `expected connect INSTANCE.PORT <- STATE` | yes |
| 部品の `read` ポートに書く | `left_process cannot write inbox` | yes |
| 部品の中に `scope` | `scope is not allowed inside export model` | yes |

## 2. 文法のつまずき

### 2-1. 部品の性質の期待（`expect`）を、接続した側で書く場所がない（high）

- 構成: 処理の部品 `Worker` の `invariant OnlyFromInbox`。違反するのは、受付の部品 `Front` の `withdraw` が受付箱から処理済みの仕事を消すからで、違反するかどうかは接続（構成）で決まる。
- 期待した形: 根のモデルに `expect left.OnlyFromInbox violated` のような宣言を書く。TLA+ なら cfg の側で `INVARIANT` を選び、Alloy なら `check` を構成側に書くので、部品の性質を構成の文脈で判定する発想になる。
- 実際の規則: 性質の `expect` は性質の名前の直後にしか書けない。根のモデルから部品の性質の期待を変えるには、`config base { scope steps = 4 } expect { left.OnlyFromInbox violated, right.OnlyFromInbox violated }` と、構成をわざわざ1つ作る必要がある。僕は結局 `worker.ideal` に `invariant OnlyFromInbox expect violated { done in inbox }` と書いた。これは「この部品の性質はどんな接続でも破れる」と部品の中で宣言することになり、意味として誤っている（読み取り専用の受付箱を誰も消さない構成なら成り立つ）。誤ったモデルを書く原因になりうる。
- 提案: 根のモデルに `expect { left.OnlyFromInbox violated, … }` を `config` なしで書けるようにする（`config` の `expect` と同じ形）。部品の中の `expect` は、構成ごとに上書きされる既定値だと文法の文書に書く。

### 2-2. `update` の代入で `x' = …` が書けない一方、`action` と `transition` では `'` が通る（medium）

- 構成: 操作の更新。
- 期待した形: TLA+ の `refunded' = refunded + 1`。
- 実際の規則: `behavior` の `update` の左辺は `name = value` で、`'` を付けると `expected =, got "'"`。ところが旧表記の `action pay() { some claim, refunded < …, refunded' = refunded + 1 }` はそのまま通り、正しい判定になる。さらに `update` の右辺の `x'` は「取り込んだ操作がこの手で代入する値」という別の意味になる。`transition` の本体では `a.load'` が `after` と同じ意味で通った（`HandoverMoves` の判定が変わらなかった）。
- 提案: `update` の左辺に `x'` を書いたら「`update` の左辺は `x = …`。手の後の値を書く `'` は不要」と案内する。`transition` の `x'` は文法に載せて意味を決めるか、`after(x)` だけに絞って誤りにする。

### 2-3. レコードのフィールドだけを書き換えられない（medium）

- 構成: V7 の `amend`（返金額だけを1減らす）。
- 期待した形: `claim.refund = Amount(claim.refund.value - 1)`、または TLA+ の `[claim EXCEPT !.refund = …]`。
- 実際の規則: フィールド代入は構文エラー。全体を作り直す必要がある: `claim = Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }`。フィールドが増えるほど写す量が増え、写すフィールドを取り違える誤りは型では捕まらない（`paid: claim.refund` も型が同じ `Amount` なので通るはず。未確認）。エラーメッセージも `expected =, got "."` だけ。
- 提案: `claim = claim with { refund: … }` のような部分更新の式を足す。足さないなら、`name.field =` を検出して「全体を `Claim { … }` で作り直す」と案内する。

### 2-4. `data` の `where` の中で、包んだ数値型のフィールドに `.value` が要る（medium）

- 構成: `data Claim = { paid: Amount, refund: Amount } where { refund.value <= paid.value }`。
- 期待した形: `where { refund <= paid }`。Alloy でも TLA+ でも、整数を包む型という区別がないので、比較はそのまま書く。
- 実際の規則: `where` の比較は `number = integer | "value" | name "." "value"` で、フィールドは `.value` を付ける。付けないと `where field refund must be Int or Nat` と言われるが、`refund` は `Nat` を包む `Amount` なので、メッセージだけでは何を直せばよいか分からない。同じ誤りを条件の中で書くと `Amount wraps Nat, so read its number as x.value` と正しく案内されるので、場所でメッセージの質が違う。
- 提案: `where` の中では `Nat`/`Int` を包む `data` のフィールドを自動で数として読む。そうしないなら、条件の中と同じ案内文を `where` にも出す。

### 2-5. `transition` の `let` で束縛した名前は `after(…)` の中に書けない（medium）

- 構成: V8 の `HandoverMoves`。前の担当者 `prev` の、引き継ぎ後の受け持ち。
- 期待した形: `let prev = before(t.owner)` の後に `t not in after(prev.load)`。操作の引数 `a` では `after(a.load)` が通るので、同じように書けると思った。
- 実際の規則: 束縛名は `before`/`after` の外に置き、`prev.after(load)` と書く。`after(prev.load)` は `transition binding prev must be used outside before/after`。引数は `after(a.load)` でも `a.after(load)` でも書けるのに、`let` の名前だけ片方しか書けない。
- 提案: `after(e)` の中の束縛名は手の前の値に固定して読む（引数と同じ扱い）。

### 2-6. `transition` の `expect` と `on` の順序（low）

- 構成: `transition SloppyMoves expect violated on sloppyHandover { … }`。
- 期待した形: `transition SloppyMoves on sloppyHandover expect violated { … }`（何についての性質かを先に、期待を最後に）。
- 実際の規則: `expect` は名前の直後。メッセージが正しい形を示すので、すぐ直せる。
- 提案: どちらの順でも受け付ける。修飾子が名前の後にいくつも並ぶ（`leads_to Y(x: T) expect violated with { … } { … } { … }`）ので、順序を覚えなくて済むようにしてほしい。

### 2-7. 左側の多重度が書けない（low）

- 構成: `var owner: Ticket -> lone Agent`。
- 期待した形: Alloy の `Ticket lone -> lone Agent`。
- 実際の規則: `shape = multiplicity name | name "->" [ multiplicity ] name` で、右側だけ。左側の制約は `invariant` か `fact` で書く。
- 提案: 対応しないなら、`expected ->, got "lone"` ではなく「左側の多重度は書けない」と言う。

### 資料の説明不足

- `transition` の本体の `x'` の意味が文書にない。EBNF の `atom = hash_name [ "'" ]` で全体に許されているように読めるが、説明は `update` の右辺（取り込んだ操作の値）だけ。試すと `after(x)` と同じ判定になった。
- 旧表記の `action` は EBNF に正式な規則として載っているが、CHEATSHEET では「旧表記」と一言あるだけ。書かなかった変数が変わらない（フレーム条件）ことは試して分かった。正式に残すのか、移行対象なのかが分からない。
- ガードの中の `Nat` の引き算（`claim.refund.value - 1 >= refunded`）で途中の値が負になってよいかが書かれていない。`Nat` の範囲外は更新では `scope_exit` と書いてあるので、条件の中でも同じかと迷った。実際は問題なく評価された。
- 部品のポート名と構成の変数名が同じ（`connect left.inbox <- inbox`）でよいことは、例が別名（`east.receipt <- eastReceipt`）なので確信が持てなかった。
- 部品の中に `expect` を書いたとき、それがすべてのインスタンスの既定値になることが書かれていない（2-1 と関係）。

## 3. 同じことの別の書き方・覚えにくい特例

- **`'` の意味が場所で3通り**: `action` の中では次状態への代入（`refunded' = refunded + 1`）、`update` の右辺では「取り込んだ操作が代入した値」、`transition` の本体では `after` と同じ。`behavior` の `update` の左辺では誤り。
- **操作の書き方が2通り**: `behavior pay() { guard { … } update { refunded = refunded + 1 } }` と `action pay() { some claim, … refunded' = refunded + 1 }`。同じ判定になる。
- **行の置き換えが2通り以上**: `owner[t] = a`、`owner = owner ++ t -> a`（`a` が空でないと分かるときだけ）、`owner = owner - t -> Agent + t -> a`。`++` は右辺が空になりうると型エラーになり、そのとき `r[k] = e` を使えという規則は覚えにくい。
- **前状態の書き方が3通り**: `transition` の中で `t.owner`、`before(t.owner)`、`t.before(owner)` が同じ意味。`let` の名前は `prev.after(load)` の形しか書けない（2-5）。
- **部品の名前の2つの綴り**: ソースでは `front.seen`・`on east.commit`、結果では `front_seen`。ソースに `front_seen` と書いても通る（試して確認）。文書は「ドットで書く」と言うが、両方通るので混ざりやすい。
- **`=` が場所で意味を変える**: `update` では代入、条件では比較、値の位置の条件では括弧が必須（`flag = (stage = Run)`）。`update { a = none and b = 0 }` のメッセージが「括弧で比較を囲め」になるのはこの特例のせい。
- **`data` の数の読み方**: `where` の中は `value`（自分）と `f.value`（フィールド）、条件の中は `x.value`、構築は `Amount(2)`、比較は `claim = Claim { paid: Amount(2), refund: Amount(2) }`。`Amount` を数と直接比べられないのは型安全だが、`where` だけメッセージが違う（2-4）。
- **`export` の2つの意味**: `export model` は部品にする（必須。付けないと `does not export Worker`）、`export behavior` は公開対象にするだけで、単独の手になるかは `instance … steps` で決まる。課題の「操作を公開する」に `export behavior` を付けたが、文書の説明からは、付けなくても判定は同じと読める（未確認）。
- **`import` の位置**: 根のモデルの中にも外にも書け、同じ意味（試して確認）。
- **`scope` の禁止**: 部品の中には書けず（`scope is not allowed inside export model`）、根にだけ書く。
- **期待の既定**: `reachable` は `reachable`、ほかは `holds`。`expect` は名前の直後だけで、構成ごとの上書きは `config … expect { … }` という別の場所・別の形（`名前 判定` を並べる）。
