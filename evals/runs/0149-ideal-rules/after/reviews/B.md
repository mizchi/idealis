# 読み手 B のレビュー（0149 after）

人物像: 形式手法の経験がない TypeScript / Go のバックエンド開発者。集合論の記法には慣れていない。
読んだ資料: docs/ideal-tutorial.md、crates/idealis-model/CHEATSHEET.md、docs/specification.md、docs/using-models.md、examples/model-patterns/README.md、quiz と rules の .ideal と questions.md。

## わかりにくい点

### B-1 `--question` だけを指定したときの既定の検査器が書かれていない（high）

- 場所: チートシート「目的からコマンドを選ぶ」の1行目と「宣言に反する更新」。quiz の questions.md（Q4）。
- どう読んだか: `declaration_violation` が付くかどうかは検査器で変わる（参照評価器・rprob は付く、explicit・SAT は付かない）。ところが `idealis-check model.ideal --question 名前` が既定でどの検査器を使うかは書かれていない。`witness` の既定が参照評価器であることだけは書かれている。Q4 は「既定も参照評価器だろう」と推測して (c) にしたが、explicit なら (b) が正解になる。
- 資料にない挙動の推測: 既定の検査器は参照評価器（推測）。

### B-2 `Client.held` や `held.p` のような「左に集合を置く join」の説明がない（high）

- 場所: チートシート「宣言と式」の `l.holder` join。quiz の semaphore.ideal の `Permit - Client.held` と `lone held.p`。
- どう読んだか: 例は `l.holder`（1個体から右側を読む）だけ。`Client.held` が「全クライアントが持つ許可の和」、`held.p` が「p を持つクライアントの集合」（右から左へ逆に読む）になることは、Alloy の知識がないと推測するしかない。TS の感覚では `held.p` は「held というオブジェクトの p プロパティ」に見える。Q9・Q11・Q12 はこの読みに依存している。
- 資料にない挙動の推測: 型を `A` から集合へ広げても同じく join として働く（推測）。

### B-3 宣言違反で `--expect holds` が通ることが危ない（high）

- 場所: チートシート「宣言に反する更新」。rules の tag.ideal（R6〜R8）。
- そうか、となった点: 規則ははっきり書かれていて答えられた。ただ、業務開発者の感覚では「`lone` に反する更新が起きたのに CI が緑」は事故に近い。CI では `Declarations` も検査せよと書かれているが、忘れたら気づけない。explicit・SAT では診断も付かないので、ログを見ても分からない。

### B-4 空白だけで区切った条件が読みにくい（medium）

- 場所: quiz の outbox.ideal の `guard { not offline request not in committed }`、`init { no committed no pending ... offline = false }`、rules の gate.ideal。チートシート「条件と代入の区切り」。
- どう読んだか: 規則（式の次の字句が演算子でなければ条件が終わる）を読めば `not offline` と `request not in committed` に分けられる。ただ最初は `not (offline request not in committed)` のように読みかけた。`not in` の `not` と前置の `not` が同じ行に並ぶと特に迷う。チートシートは「カンマか改行で区切るとよい」と書くが、例のモデル自体が空白区切りで書かれている。

### B-5 公平性の「仮定がない操作」が、起きない自由と起き続ける自由の両方を持つことが分かりにくい（medium）

- 場所: チートシート「公平性」。quiz の outbox-weak-send.ideal（Q6）。
- どう読んだか: `with` に `crash` がないので、最初は「crash は起きない前提」と読みかけた。実際には「仮定がない」は「起きなくてもよいし、何度起きてもよい」の意味で、crash→restart の繰り返しが反例になる。表の後ろに「ほかの操作だけが繰り返し起きる実行も反例になり得る」とあるが、表の1行目「なし」とは別の場所なので結びつけにくかった。

### B-6 `scope steps` がファイルに書かれているのに SAT にしか効かない（medium）

- 場所: チートシート「scope steps が効く検査器」。rules の chain.ideal（R4/R5）、quiz の各モデル（steps = 6, 9, 12）。
- どう読んだか: 規則は明記されているので R4/R5 は答えられた。ただ `scope Client = 1, steps = 4` と同じ文に並ぶので、普通は全検査器の範囲だと思う。同じファイル・同じ性質で検査器によって `reachable` と `unreachable` が分かれるのは驚く。

### B-7 終了コードの一覧が読める資料にない（medium）

- 場所: チートシート「目的からコマンドを選ぶ」の「CI で期待した判定を検査する」。rules の R8。
- どう読んだか: 終了コードは idealis-check の README へのリンク先にしかない。R8 の選択肢にある 1（期待と違う判定）と 3（未確定）は選択肢から推測した。using-models.md には `idealis check` の終了コード（0/1/2）があり、`idealis-check` と別のコマンドなのに番号の体系が違うようで混乱した。

### B-8 「有効」「実行」「stutter」など時相の用語の定義がない（medium）

- 場所: チートシート「公平性」「進行性と公平性」、チュートリアルの `leads_to` 節。
- どう読んだか: 「有効」はガードが成立していることだと推測した。どの操作も有効でない状態（例: outbox で全部配達し終えた後）で実行がどう扱われるか（そこで止まり続ける実行とみなすのか）は書かれていない。`leads_to` の後件が成立した後の終端状態は問題にならないが、前件だけが成立して全操作が無効な状態があれば違反になるのかが分からない。
- 資料にない挙動の推測: 有効な操作がない状態は、その状態に留まり続ける無限の実行として扱う（推測）。

### B-9 値の `if` で選ばれた枝が意図しない値を返しても何も言われない（low）

- 場所: quiz の semaphore-no-capacity.ideal の `else if { Left in free } then Left else Right`。
- どう読んだか: 空きが0のとき `Right` を選んで二重保持になる。これはモデルの書き方の問題で、読み取りは難しくなかった。ただ `else` を省けない規則のために「とりあえず Right」と書かれがちで、`expect unreachable` を使う例がこの近くにあると気づける。

### B-10 チートシート内でファイル拡張子が `.ideal` と `.model` で揺れる（low）

- 場所: チートシート「実行と構文の変更」の「`.model` に保存して検査できる」、`shipment.model`。チュートリアルは `.ideal`。
- どう読んだか: 拡張子で文法や挙動が変わるのかと一瞬迷った。

## 提案

### P-1 既定の検査器と、検査器ごとの診断の有無を1つの表にする（B-1, B-3）

- 対象: チートシート「宣言に反する更新」の直後、または「目的からコマンドを選ぶ」。
- 種類: 資料
- 変更前: 「参照評価器と rprob の判定には … 付く。explicit と SAT の判定には付かない。」と既定の記述なし。
- 変更後: 「`--checker` を省くと ○○ を使う」の1文と、検査器 × {steps を読むか / declaration_violation が付くか / 時相の問いに答えるか} の表。
- 互換性: 資料のみ。影響なし。

### P-2 宣言違反があるとき `--expect holds` を既定で失敗させるか、警告の終了コードを分ける（B-3）

- 対象: idealis-check の `--expect`。
- 種類: 診断
- 変更前: `Declarations` が violated でも `--question X --expect holds` は終了コード 0。
- 変更後: 宣言違反を検出した検査器では別の終了コード（例: 4）か stderr の警告を出し、`--allow-declaration-violation` で従来どおり 0。explicit/SAT にも診断を付ける。
- 互換性: 既存 CI が失敗し得る破壊的変更。フラグで移行期間を置く。

### P-3 join の読み方を「左が集合の場合」「逆向き（`r.x`）」まで例で示す（B-2）

- 対象: チートシート「宣言と式」の join の行か、「演算子の結合の強さ」の下。
- 種類: 資料
- 変更前: `l.holder` join
- 変更後: 「`l.holder` は l の保持者、`Lock.holder` は全ロックの保持者の和、`holder.a` は a が保持するロックの集合（右側の値から左側を引く）」の3例。
- 互換性: 資料のみ。

### P-4 空白だけで区切った複数条件に lint の警告を出し、例のモデルをカンマ区切りにする（B-4）

- 対象: パーサーの診断、quiz と examples のモデル。
- 種類: 診断
- 変更前: `guard { not offline request not in committed }`
- 変更後: `guard { not offline, request not in committed }`。同じ行で空白だけで区切った条件に情報レベルの診断を出す。
- 互換性: 警告のみなら既存モデルは通る。

### P-5 公平性の表の「なし」行に「起き続けることもある」を加える（B-5）

- 対象: チートシート「公平性」の表。
- 種類: 資料
- 変更前: 「どの操作もいつまでも起きずに止まり続ける実行を許す。」
- 変更後: 「仮定のない操作は、いつまでも起きなくても、何度でも起きてもよい。止まり続ける実行も、仮定のない操作（crash など）だけが繰り返される実行も反例になり得る。」
- 互換性: 資料のみ。

### P-6 `scope steps` を個体数の `scope` から分ける（B-6）

- 対象: 構文
- 種類: 構文の変更
- 変更前: `scope Client = 1, steps = 4`
- 変更後: `scope Client = 1` と `sat { steps = 4 }`（または `bound sat steps = 4`）。旧表記は非推奨の警告付きで受理。
- 互換性: 旧表記を受理し続ければ非破壊。

### P-7 終了コードの表をチートシートの「判定の語」に置く（B-7）

- 対象: チートシート「判定の語」
- 種類: 資料
- 変更前: リンク先の README のみ。
- 変更後: `--expect` 使用時の 0 / 1 / 3 などの意味の表と、`idealis check`（finite model 用）とは別体系である旨の1文。
- 互換性: 資料のみ。

### P-8 「有効」と終端状態の扱いを定義する（B-8）

- 対象: チートシート「公平性」の前置き。
- 種類: 資料
- 変更後: 「有効 = ガードが成立し、更新が宣言に反しないこと（違反する場合の扱いも明記）」「有効な操作がない状態は、そこに留まり続ける実行として時相の性質を評価する」。
- 互換性: 資料のみ。

### P-9 拡張子を `.ideal` にそろえる（B-10）

- 対象: チートシート「実行と構文の変更」
- 種類: 資料
- 変更前: `shipment.model`
- 変更後: `shipment.ideal`。`.model` も受理するなら1文で補足。
- 互換性: 資料のみ。
