# 読み手 A のレビュー（TLA+ / Alloy 利用者）

## わかりにくい点

### A-1 宣言違反の扱いが検査器ごとにどう違うかが書かれていない（high）

- 場所: CHEATSHEET.md「宣言に反する更新」2段落目、「判定の語」
- どう読み違えたか・迷ったか: 「参照評価器と rprob の判定には `declaration_violation` が付く」とあるだけで、explicit と SAT がどうなるかがわからない。R8 では「explicit には診断が付かない」と読んだが、これは文の限定から逆に推した結果で、資料にはない挙動の推測。explicit は違反後の状態を探索するのか、判定も変わるのかも書かれていない。SAT の bounded 探索が宣言違反の状態を経路に含めるかも不明。
- 影響: 同じモデル・同じ問いで検査器を替えると、診断の有無や判定が変わるかもしれない。CI で `--checker explicit --expect holds` を通しても壊れた遷移を見ていないことに気づけない。

### A-2 `idealis-check` の終了コードが、読める資料の中にない（high）

- 場所: CHEATSHEET.md「目的からコマンドを選ぶ」（`--expect` の説明は README へのリンクだけ）、using-models.md の末尾近く
- どう読み違えたか・迷ったか: using-models.md には `idealis check` / `idealis model` の終了コード（0 / 1 / 2）があるが、これは別の CLI（TS 側の `idealis`）。R8 の選択肢に「3（未確定）」があるので `idealis-check` は体系が違うらしいと推測したが、根拠はない。二つの CLI の名前が似ているため、0/1/2 の表を `idealis-check` にも当てはめる読み手は多いと思う。
- 推測であること: `idealis-check --expect` が一致で 0 を返すことも推測。

### A-3 `--checker` を省いたときの既定の検査器がわからない（medium）

- 場所: CHEATSHEET.md「目的からコマンドを選ぶ」の `idealis-check model.model --question 名前`、チュートリアルの「検査して、反例を読む」
- どう読み違えたか・迷ったか: `witness` の既定が参照評価器なのは書いてあるが、通常の `--question` の既定はない。quiz のモデルには `scope steps = 9` や `12` があり、既定が SAT なら reachable の答えが変わり得る。Q 系はすべて参照評価器と仮定して答えた。

### A-4 違反した状態そのものに invariant を評価するかが表だけでは読めない（medium）

- 場所: CHEATSHEET.md「宣言に反する更新」の表「その後は探索しない」
- どう読んだか: 「その後」は「違反した状態の後続」とも「違反した状態以降（違反した状態を含む）」とも読める。TLC の感覚では、到達した状態にはまず invariant を評価してから後続を展開するので、R7 の `OneLabel` は `violated` と読みかけた。本文の「違反しなかった状態と遷移だけで決まる」で `holds` と判断した。表の文言と本文の粒度が揃っていない。

### A-5 「何もしない遷移は、有効の判定に数えない」の範囲が曖昧（medium）

- 場所: CHEATSHEET.md「公平性」の表の下
- どう迷ったか: 「何もしない遷移」が stuttering（TLA+ の `UNCHANGED vars`）だけを指すのか、guard が真で update の結果が前状態と同じ操作（chain の S5 での `next`、tag で Red のときの `mark`、retry-union の再送）も含むのかがわからない。後者なら、その操作は「有効」に数えられず、weak / strong の前提が変わる。TLA+ の `ENABLED <<A>>_vars` に相当するなら、そう書いてほしい。

### A-6 関係への `+` で同じ組を足すと変化しないことが書かれていない（medium）

- 場所: チュートリアル「関係への `+` は和集合で…」、CHEATSHEET.md「演算子の結合の強さ」の直後の段落
- どう読んだか: 例が「別の借り手を足すと `lone` に反する」だけなので、「既にキーがあれば `+` は違反」と短絡しやすい。Q3（`effects + request -> Posted` を毎回）と R6 の Red に対する `mark` は、同じ組の和が冪等であることを集合の意味から推論して `holds` と答えた。Alloy 利用者には自明だが、文の書き方が誤読を誘う。

### A-7 `holds` に `declaration_violation` が付くことが、`--expect holds` で見逃されやすい（medium）

- 場所: CHEATSHEET.md「宣言に反する更新」「判定の語」
- どう読んだか: 「この診断が付いた `holds` は、壊れた遷移を調べていない」とあるのに、CI 向けの `--expect holds` がこの診断で失敗するかは書かれていない。Q4・R6 のように、性質がちょうど壊れた遷移だけで破れる設計でも `holds` が返る。TLC なら型不変条件の違反として止まる場面なので、「通ったが調べていない」が既定で通るのは危うい。

### A-8 空白で並べた条件が、`not` と組み合わさると読みにくい（medium）

- 場所: CHEATSHEET.md「条件と代入の区切り」、rules/gate.ideal の `guard { not used k not in keys }`、quiz の outbox の `guard { not offline request in pending request not in sent }`
- どう読んだか: 規則（条件の終わりは次の字句が `+ ++ - & * -> .` 以外）を当てれば `not used` と `k not in keys` の2条件だが、目では `not (used k not in keys)` のように見える。表の「`not` は直後の条件1つ（比較を含む）にかかる」も、`not a in b` が `not (a in b)` だと読めると同時に、境界がどこかは別の規則に依存している。Alloy でも改行区切りは連言だが、同じ行に空白で並べる書き方は見慣れない。

### A-9 `scope steps` を、SAT 以外の検査器が無視することがモデルからは見えない（low）

- 場所: CHEATSHEET.md「`scope steps` が効く検査器」、quiz の各モデルの `scope steps = N`
- どう読んだか: 説明は明確だが、モデルに `steps = 12` と書いてあると、Alloy の `for 12 steps` のように全検査器の上限に見える。R4 と R5 で同じモデルの答えが変わるのは、規則を知らないと罠になる。また steps は「状態の数」で、TLA+ の深さ（遷移の数）とは1ずれる。

### A-10 引数のない `leads_to` と、値の `if` で集合と単一値を混ぜたときの型の規則（low）

- 場所: quiz/semaphore.ideal の `leads_to HeadGetsCapacity with {…}`（引数なし）、`let permits = if { … } then free else if { … } then Left else Right`
- どう読んだか: チートシートの例はどれも `leads_to 名前(c: Client)` なので、括弧なしで書けることは例から推した。値の `if` で、腕が集合（`free`）と原子（`Left`）のとき型がどう合わさるかは書かれていない。原子を単元集合として扱うと推測した。

## 提案

### P-1 検査器ごとの宣言違反の扱いを表にする（対象: CHEATSHEET.md「宣言に反する更新」／種類: 資料）

- 変更前: 「参照評価器と rprob の判定には `diagnostics` に `declaration_violation` が付く。」
- 変更後: 列を「検査器 / 違反後の探索 / その1歩の transition 評価 / 判定への影響 / 診断」とする表を置き、reference・explicit・rprob・SAT・TLC 変換の各行を埋める。診断が付かない検査器は「付かない（見逃しに注意）」と明記する。
- 互換性: 文書のみ。

### P-2 `idealis-check` の終了コードをチートシートに転記し、`idealis` CLI と区別する（対象: CHEATSHEET.md「目的からコマンドを選ぶ」、using-models.md／種類: 資料）

- 変更前: `--expect holds` の行は README へのリンクだけ。using-models.md は「終了コードは matched / complete が0…」。
- 変更後: チートシートに「`idealis-check --expect`: 0 = 一致、1 = 期待と違う判定、3 = 未確定 …（README と同じ値）」を1行で置く。using-models.md の該当文を「`idealis`（TS CLI）の終了コードは…。`idealis-check` とは別」とする。
- 互換性: 文書のみ。

### P-3 `--expect holds` で `declaration_violation` を失敗にする、または選べるようにする（対象: idealis-check の `--expect`／種類: 診断）

- 変更前: `--expect holds` は診断があっても判定が `holds` なら一致。
- 変更後: 案1: 既定で、診断付きの `holds`・`unreachable` を「期待と違う」とし、`--allow-declaration-violation` で従来の挙動に戻す。案2: 既定は従来どおりで `--strict-declarations` を追加する。
- 互換性: 案1 は既存の CI を落とし得る（破壊的）。案2 は互換。読み手としては案1 を推す。

### P-4 既定の検査器を明記する（対象: CHEATSHEET.md「目的からコマンドを選ぶ」、チュートリアル／種類: 資料）

- 変更前: 「性質を一つ検査する | `idealis-check model.model --question 名前`」
- 変更後: 「… `--question 名前`。`--checker` を省くと参照評価器（`scope steps` は読まない）」のように既定と steps の扱いを同じ行に書く。
- 互換性: 文書のみ。

### P-5 宣言違反の表を「違反した状態にも性質を評価しない」と書き直す（対象: CHEATSHEET.md「宣言に反する更新」の表／種類: 資料）

- 変更前: 「その後は探索しない。ほかの判定はそのまま、`declaration_violation` が付く」
- 変更後: 「違反した状態は invariant・reachable の評価にも、後続の探索にも使わない。その1歩は transition の評価にも使わない。`declaration_violation` が付く」
- 互換性: 文書のみ。

### P-6 「何もしない遷移」を定義する（対象: CHEATSHEET.md「公平性」／種類: 資料）

- 変更前: 「何もしない遷移は、有効の判定に数えない。」
- 変更後: 「操作の guard が真でも、更新後の状態が更新前と同じになる引数の組は『有効』に数えない（TLA+ の `ENABLED <<A>>_vars`）。例: `else S5` で S5 から S5 へ進む `next`。」（実際の意味に合わせて書く。上は TLA+ に寄せた推測）
- 互換性: 文書のみ。

### P-7 関係への `+` の冪等性を例に加える（対象: チュートリアル・CHEATSHEET.md の `+` の段落／種類: 資料）

- 変更前: 「`borrower + c -> m` は、`c` に借り手がいればもう1人を加え、`lone` に反する」
- 変更後: 「`c` に別の借り手がいれば2人目を加えて `lone` に反する。同じ `m` が既に借りていれば組は既にあるので関係は変わらない」
- 互換性: 文書のみ。

### P-8 同じ行に空白だけで並べた条件に警告を出す（対象: パーサー・text-lint／種類: 診断）

- 変更前: `guard { not used k not in keys }` を黙って2条件として受理する。
- 変更後: 同じ行で、カンマなしに複数の条件が続く場合、とくに `not` の直後で条件が切れる場合に警告し、`guard { not used, k not in keys }` を提案する。改行区切りは警告しない。
- 互換性: 警告のみで受理は変わらない。ファイル全体を自動整形できる修正候補を付けるとよい。

### P-9 `scope steps` を `sat steps` などに改名する（対象: `scope` 宣言／種類: 構文の変更）

- 変更前: `scope Int = 0..2, steps = 12`
- 変更後: `scope Int = 0..2` と `sat { steps = 12 }`（または `scope sat_steps = 12`）。旧表記は受理し続け、「SAT だけが読む」旨の警告を出す。
- 互換性: 旧表記を残す限り互換。警告期間の後に削除するかは別途判断。

### P-10 値の `if` の腕の型合わせと、引数のない `leads_to` を明記する（対象: CHEATSHEET.md「進行性と公平性」「一つの操作内で更新値を選ぶ」／種類: 資料）

- 変更前: 例はいずれも引数付きの `leads_to`。`if` の腕の型の規則なし。
- 変更後: 「引数が無ければ `leads_to 名前 with {…} {前件} {後件}`」の例を加える。「腕が集合と原子の場合、原子は単元集合として和の型に合わせる」（実際の規則に合わせて書く。ここは推測）。
- 互換性: 文書のみ。
