# 代理読み手 A のレビュー（TLA+ / Alloy の実務経験者）

読んだ資料: docs/ideal-tutorial.md、crates/idealis-model/CHEATSHEET.md、docs/specification.md、docs/using-models.md、examples/model-patterns/README.md、semaphore/README.md、retry/delivery.ideal、outbox/delivery.ideal、クイズの .ideal と questions.md。

全体の印象: 「読み方の規則」節が入ったので、round 1 で迷いそうな論点（区切り、`with` の置き換え、宣言違反）は表で引けるようになった。残っている問題は、表どうしの矛盾と、宣言違反と公平性・検査器ごとの扱いが交わるところに書かれていない挙動があること。

## わかりにくい点

### A-1 `#` の結合の強さの表が例と矛盾する（high・文法）

- 場所: CHEATSHEET「演算子の結合の強さ」
- 表は「上ほど強く結合する」と言い、`+`（強さ4）を `#`（強さ5）より上に置いている。この順序どおりに読むと、`#a + 1` は `#(a + 1)` になる。一方で同じ行の例は `#a + 1` を `(#a) + 1` と読ませ、注記は「`.` までを取る」と言う。
- Alloy では `#` は join より弱く、`+` より強い。表の順序と例のどちらを信じるかで `#(Permit - Client.held) >= client.weight` のような式の読みが変わり、括弧を省いた式を書けなくなる。クイズでは括弧があったので答えは変わらなかった。

### A-2 宣言違反の1歩と公平性・デッドロック・有効性の関係が書かれていない（high・意味）

- 場所: CHEATSHEET「宣言に反する更新」「公平性」、チュートリアル「貸出モデルを書く」の最後の段落
- 「遷移として数えるが、その後の状態は探索しない」とあるが、何に「数える」のかが書かれていない。数える先として、`depth`、`coverage` / `dead-code` の到達、`weak a` / `strong a` の「有効」の判定、`deadlock` の「実行できる操作」が考えられる。
- 例として、操作 `a` の後状態がすべて `lone` に反する状態で、`weak a(*)` は `a` を「有効であり続ける」と見るのか。見るなら `leads_to` は反例を作れない枝で公平性を課すことになり、見ないなら `a` はガードが真でも無効扱いになる。どちらの挙動も資料に書かれていない。
- Q4 は (c) と答えたが、その根拠になったのは「その1歩には `transition` の性質も評価しない」の1文だけ。TLA+ の利用者は、型不変条件の違反を「その状態の不変条件違反」として読む。そのため「その遷移を除いて `holds`」は直観に反する。この1文を見落とすと (a) を選ぶ。

### A-3 `declaration_violation` が付く検査器が参照評価器と rprob だけ（high・意味）

- 場所: CHEATSHEET「宣言に反する更新」
- 「参照評価器と rprob の判定には `diagnostics` に `declaration_violation` が付く」とあるが、SAT と explicit で同じ違反がどう扱われるかが資料に書かれていない。候補は、診断なしの `holds`、`violated`、遷移として生成されない、の三つ。
- クイズの問いは検査器を指定していない。Q4 の選択肢 (b) は「診断は付かない `holds`」で、検査器によってはこれが正解になり得る。検査器ごとに判定が変わり得る箇所なのに、比較表がない。

### A-4 `scope steps` が全検査器の範囲のように見える（medium・意味）

- 場所: CHEATSHEET「`scope steps` が効く検査器」「値を扱う」の段落、クイズの全モデル
- 例とクイズのモデルは `scope Int = 0..2, steps = 12` のように、有限領域の指定と SAT の経路長を同じ `scope` 文に並べている。説明では `steps` は SAT だけが読み、「従来の」書き方で `--sat-steps` が推奨のように読める。それでも例はすべて `scope steps` を使っている。
- `unreachable` の問いでは、steps が効く検査器（bounded）と効かない検査器（complete）とで判定の重みが違う。モデルを読むだけでは、どちらの意味で書かれたかを判別できない。Q7 は検査器を決めずに答えた。

### A-5 条件の区切りに空白を使うと、`not` の範囲が目で追えない（medium・文法）

- 場所: CHEATSHEET「条件と代入の区切り」、クイズ outbox 系 `guard { not offline request in pending request not in sent }`
- 規則（`not` は直後の条件1つにかかる、次の字句が二項演算子でないところで条件が終わる）を当てはめれば読める。それでも `not offline request not in sent` は、`not (offline request ...)` とも `offline` の否定と二つの比較とも読める。字句の規則を頭の中で走らせないと読めない。
- `update { offline = true sent = none }` も同じ。右辺 `true` の後の `sent` が新しい代入だとわかるのは、`true sent` が式として続かないからでしかない。
- 資料は「1行に複数の条件を書くときもカンマか改行で区切るとよい」と推奨しているが、例とクイズのモデル自体がこの推奨に従っていない。

### A-6 値の `if` の腕の終わりがどこかが読みにくい（medium・文法）

- 場所: クイズ retry 系 `effects = if { request in receipts } then effects else effects + request -> Posted` の次の行 `receipts = ...`。CHEATSHEET「一つの操作内で更新値を選ぶ」
- `else` の腕が `effects + request -> Posted` 全体なのか、`effects` だけなのかは、`if` が値の式としてどの強さで結合するかによる。演算子の表に `if … then … else` の行がない。
- 括弧付きの例 `label = (if { … } then B else A)` もあるので、括弧が要るのかどうかが判断できない。semaphore の `else if { Left in free } then Left else Right` のように改行をまたぐ場合も、終わりの規則は資料に書かれていない。

### A-7 `no` / `some` / `one` / `lone` の直後の `(` が呼び出しと区別できるか（medium・文法）

- 場所: CHEATSHEET「条件と代入の区切り」の「次の条件が `(` で始まると前の式の続きとして読まれる」、クイズ semaphore `one (Permit - Client.held)`
- `(` は直前の名前に続く呼び出しとして読まれる、という警告がある。そのため `one (…)` も `one(…)` という関数呼び出しになるのではないか、と疑った。`one` が予約語で関数名にならない、という明記はない（資料に書かれていない）。

### A-8 `++` の右辺が空のときの挙動（low〜medium・意味）

- 場所: CHEATSHEET「関係への `+` は和集合…`++`」、クイズ semaphore の `held ++ client -> permits`
- `permits` が空集合（重い要求に空きがない場合）なら、右辺 `client -> none` に `client` は現れない。そのため左辺の `client` の行は消えずに残る、と推論した。「右辺に現れるキーの行を除く」の定義からはそう読めるが、「キーを空に置き換える」と誤読しやすい。具体例は資料に書かれていない。

### A-9 `weak a` / `strong a` の「有効であり続ける」と途切れる有効性の具体例がない（medium・意味）

- 場所: CHEATSHEET「公平性」の表
- 定義の文は TLA+ の WF/SF と同じだが、「別の操作（仮定なし）が繰り返し無効化する」典型例が資料にない。outbox の crash/restart と send はまさにその例。semaphore/README の追い越しの例は強公平性でも直らない側の説明なので、weak と strong の違いを示すには使えない。
- 「何もしない遷移は、有効の判定に数えない」の1文も、stuttering を有効と数えないという意味か、stuttering step を公平性の対象外にするという意味か、判断できない。

### A-10 `leads_to` の二つのブロックの書き方と、引数なしの形（low・文法）

- 場所: CHEATSHEET「進行性と公平性」、チュートリアル「『貸出中なら、いずれ返却される』を書く」
- `leads_to 名前(引数) with { … } { 前件 } { 後件 }` は、前件と後件を区切る語がなく、`with` の後のブロックと合わせて三つの `{}` が並ぶ。`with {}` の場合は `{} { p } { q }` になり、どれが公平性かは位置でしか判断できない。
- 引数なしの `leads_to HeadGetsCapacity with { … }` は例に出てくるが、文法の説明は引数ありの形しか示していない。

## 提案

### P-1（対象 A-1、資料）

- 変更前: 表の強さ5 `前置 #（. までを取る）` / 例 `#a + 1 は (#a) + 1`
- 変更後: `#` を表の順序から外して、注記を独立させる。「`#` は直後の join の連鎖（`a.b.c`）だけを取る。`#a + 1` は `(#a) + 1`、集合演算の結果の要素数は `#(a - b)` と括弧で書く」。または表の強さ1と2の間に「1.5 前置 `#`」として置き直す。
- 互換性: 資料だけの変更。挙動は変わらない。

### P-2（対象 A-2、A-3、資料と診断）

- 変更前: 「遷移として数えるが、その後の状態は探索しない」
- 変更後: 検査器ごとの表を足す。

  | 検査器 | 違反する1歩 | 判定 | 診断 | 公平性の「有効」 | deadlock |
  | --- | --- | --- | --- | --- | --- |
  | reference / rprob | 生成して打ち切り | ほかは違反を除いて決める | `declaration_violation` | （明記する） | （明記する） |
  | SAT / explicit | （明記する） | … | … | … | … |

- 診断として、`declaration_violation` に「評価を省いた transition 名」と「省いた遷移の数」を載せる。読み手が `holds` の重みを判断できるようにするため。
- 互換性: 診断のフィールド追加だけなら既存の判定は変わらない。SAT が現状で違う判定を返す場合は、揃えるかどうかを別に決める必要がある。

### P-3（対象 A-2、診断。任意フラグ）

- 変更前: `holds` + `declaration_violation`
- 変更後: `--declarations strict` で、宣言違反があれば他の問いの `holds` / `unreachable` を `unknown`（理由 `declaration_violation`）にする。`scope_exit` と同じ扱いにする選択肢を利用者に与える。
- 互換性: フラグを付けない限り、今の判定は変わらない。

### P-4（対象 A-4、構文の変更と診断）

- 変更前: `scope Int = 0..2, steps = 12`
- 変更後: 有限領域と経路長を分ける。`scope Int = 0..2` と `bound sat steps = 12`（または `--sat-steps` だけにする）。移行期間は、`scope steps` を読んだ参照評価器・rprob・explicit が「`steps` は使っていない」という情報診断を出す。
- 互換性: `scope steps` は当面受け付けて警告を出す。例と cheatsheet の検査用モデルの書き換えが要る。

### P-5（対象 A-5、診断と資料）

- 変更前: `guard { not offline request in pending request not in sent }`
- 変更後: formatter か lint で、`not` + 裸の Bool の後に同じ行で別の条件が続く場合に警告し、カンマか改行を促す。整形後は次のようになる。

  ```ideal
  guard {
    not offline
    request in pending
    request not in sent
  }
  update {
    offline = true
    sent = none
  }
  ```

  資料の例とクイズ以外の examples も、この整形に揃える。
- 互換性: 警告だけなら既存のモデルはそのまま通る。

### P-6（対象 A-6、資料と診断）

- 変更前: 演算子表に `if` の行がない
- 変更後: 表の最下段に「値の `if … then e1 else e2` の `else` の腕は、行末ではなく、次の代入の左辺（`名前 =`）か `}` まで続く」と追加する。曖昧になりやすい `else e + x` には、`else (effects + request -> Posted)` と括弧を推奨する。腕の後に二項演算子が続く場合に警告を出す選択肢もある。
- 互換性: 資料だけならなし。警告を加える場合も判定は変わらない。

### P-7（対象 A-7、資料）

- 変更前: 「次の条件が `(` で始まると前の式の続きとして読まれる」
- 変更後: 例外を追記する。「`no`・`some`・`one`・`lone`・`not` は予約語なので、直後の `(` は呼び出しにならない。`one (Permit - Client.held)` は要素数が1かを調べる」。
- 互換性: なし。

### P-8（対象 A-9、資料）

- 変更前: 公平性の表だけ
- 変更後: outbox の send を例に、weak と strong で判定が分かれる最小の例を表の直後に置く。
  「`crash` が繰り返し `offline` にすると `send(r)` は途切れ途切れに有効になる。`with { weak restart weak send(*) }` では crash と restart を繰り返す反例が出て、`strong send(*)` では成立する」。あわせて、「何もしない遷移は有効の判定に数えない」を「stuttering は、どの操作の有効性の判定にも使わない（stuttering できることを有効とは見なさない）」のように意味が一つに決まる文にする。
- 互換性: なし。

### P-9（対象 A-10、構文の追加）

- 変更前: `leads_to Name(c: C) with { weak a } { p } { q }`
- 変更後: 任意のキーワードを許す。`leads_to Name(c: C) with { weak a } when { p } then { q }`、または `{ p } ~> { q }`。引数なしの形を文法表に明記する。
- 互換性: キーワードを省いた今の形はそのまま受け付ける（追加だけ）。

### P-10（対象 A-8、資料）

- 変更前: 「`r ++ k -> v` は右辺に現れるキーの行を左辺から除いてから右辺を加える」
- 変更後: 「`v` が空なら右辺に `k` は現れず、`k` の行は残る。キーの行を空にするには `withoutKeys(r, k)` を使う」と例を加える。
- 互換性: なし。
