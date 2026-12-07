# 読み手 B のレビュー（0149 before）

人物像: 形式手法の経験がない TypeScript / Go のバックエンド開発者。読んだ資料はチュートリアル、チートシート、using-models.md、specification.md（終了コードの検索のみ）、クイズのモデル。

## わかりにくい点

### B-1 宣言違反の診断が付く検査器の範囲（high）

- 場所: CHEATSHEET.md「宣言に反する更新」2段落目
- 読み違え: 「参照評価器と rprob の判定には `diagnostics` に `declaration_violation` が付く」とだけあり、explicit と SAT がどうなるかを読めない。R8 では「書かれていない＝付かない」と推測して (b) を選んだが、確信はない。explicit が違反後も探索して `violated` を返す、あるいは対応外で未確定になる可能性も否定できない。
- 資料にない挙動の推測: explicit も同じ規則で `holds` を返し、診断だけ付かない、と推測した。

### B-2 違反した「その状態」が不変条件の評価対象かどうか（high）

- 場所: CHEATSHEET.md「宣言に反する更新」、チュートリアル48行目
- 読み違え: 「その後の状態は探索しない」は「違反した状態から先へ進まない」とも「違反した状態そのものを判定に使わない」とも読める。R7（`OneLabel` は `lone` と同じ内容）は、後者と読んで `holds` にしたが、前者なら違反した状態で不変条件を評価して `violated` になる。次の段落の「違反しなかった状態と遷移だけで決まる」でようやく後者と推論した。
- 資料にない挙動の推測: 違反した状態は invariant にも reachable にも使われない、と推測した。

### B-3 transition が壊れた1歩を黙って飛ばす（high）

- 場所: CHEATSHEET.md「宣言に反する更新」、R6 `MarkKeepsTag`
- そうか、と思った点: `mark` は明らかに `tag` を書き換えるのに `unchanged(tag)` が `holds` になる。業務コードの感覚では「テストが通ったのに実装は壊れている」状態。診断が付くとはいえ、`holds` という語が先に目に入るので見落とす。どの遷移を何件飛ばしたかが分からない。

### B-4 `idealis-check --expect` の終了コード（medium）

- 場所: CHEATSHEET.md「CI で期待した判定を検査する」（リンク先 README は読める資料の範囲外）、using-models.md 末尾
- 読み違え: using-models.md の `idealis check` の終了コード（0/1/2）を先に読んだため、`idealis-check` も 2 が未確定だと思い込みかけた。R8 の選択肢に 3 が出て初めて別物だと気づいた。CLI 名が似ていて、表が別の場所にある。

### B-5 関係に同じ組をもう一度足したとき（medium）

- 場所: チュートリアル48行目、CHEATSHEET.md 演算子の表の下
- 読み違え: 「置き換えずに加える」「もう1人を加え、lone に反する」という説明から、同じ組を足しても重複して2件になる（配列の push のように）と一瞬思った。Q3・R6 では「集合なので変わらない」と推論したが、明記がない。

### B-6 空白区切りの条件と `not` の範囲（medium）

- 場所: CHEATSHEET.md「条件と代入の区切り」、クイズの `guard { not offline request not in committed }`、`guard { not used k not in keys }`
- 読み違え: 規則を読めば `not offline` と `request not in committed` の2条件だと分かるが、初見では `not (offline request not in committed)` のように見える。`not` が「直後の条件1つ（比較を含む）」にかかる規則と「次の字句が演算子でなければ条件の終わり」の規則を2つ組み合わせないと読めない。サンプルのモデル自体がカンマを使っていない。

### B-7 weak / strong の「有効であり続ける」が具体例なしでは判断しにくい（medium）

- 場所: CHEATSHEET.md「公平性」の表
- そうか、と思った点: Q6 と R2 では、crash/restart や toggle で一時的に無効になるのは「有効であり続ける」に入らない、と読んで `violated` にした。表の定義は正しそうだが、「一瞬でも無効になれば weak は効かない」という具体例（window のような2行のモデル）があれば迷わない。

### B-8 `scope steps` とファイル内指定の優先順位（medium）

- 場所: チュートリアル85行目、CHEATSHEET.md「scope steps が効く検査器」と525行目
- 読み違え: チュートリアルは「SAT のトレース長はコマンドで指定します」と言い、チートシートは「既定は4で、`--sat-steps N` が上書き」「従来の `scope steps = N` も SAT の設定として読める」と言う。ファイルの `scope steps = 3` が既定4を置き換えるのかが一文で書かれていない。R5 は結論が変わらなかったので救われた。

### B-9 型名からの join（`Client.held`、`held.p`）（low）

- 場所: クイズ semaphore の `Permit - Client.held`、`lone held.p`
- 読み違え: チートシートの join の例は `l.holder`（個体から読む）だけ。型名 `Client` を左に置くと「全クライアントの保持分の和」になること、`held.p` のように右から読むと「p を持つクライアント」になることは、SQL の JOIN 感覚から推測した。

### B-10 単一値と集合の区別（`then Left else Right` と `then free`）（low）

- 場所: クイズ semaphore の `let permits`
- 読み違え: 片方の腕が集合 `free`、片方が個体 `Left` で、型が合うのか不安になった。個体は1要素の集合として扱う、という一文がない。推測で読んだ。

## 提案

### P-1 宣言違反の検査器別の表を足す（対象: CHEATSHEET.md「宣言に反する更新」／種類: 資料）

- 変更前: 「参照評価器と rprob の判定には `diagnostics` に `declaration_violation` が付く。」
- 変更後: 検査器ごとの行（reference / explicit / rprob / sat）に「違反後の探索」「判定」「診断」の列を持つ表にする。付かない検査器があるなら「explicit は診断を付けない」のように否定形で書く。
- 互換性: 文書のみ。

### P-2 「違反した状態そのもの」も判定から除くと明記する（対象: CHEATSHEET.md、チュートリアル48行目／種類: 資料）

- 変更前: 「その後の状態は探索しない。」
- 変更後: 「多重度に反した状態は、invariant・reachable の評価にも使わず、そこから先も探索しない。その1歩は transition にも使わない。」
- 互換性: 文書のみ。

### P-3 飛ばした遷移の件数を診断に出す（対象: 検査器の出力／種類: 診断）

- 変更前: `diagnostics: [{ kind: "declaration_violation", ... }]`
- 変更後: `{ kind: "declaration_violation", skippedTransitions: 3, question: "MarkKeepsTag" }` のように、その問いで評価しなかった遷移の数を付ける。transition の問いでは人間向けの要約に「holds（宣言違反の1歩を3件除外）」と出す。
- 互換性: JSON にフィールドを足すだけ。既存の利用者は無視できる。

### P-4 `--expect` の終了コード表をチートシートに置く（対象: CHEATSHEET.md「目的からコマンドを選ぶ」／種類: 資料）

- 変更後: `idealis-check --expect` の 0/1/…/3 の意味を3〜4行の表で載せ、`idealis check`（Node CLI）の終了コードとは別物だと一文添える。
- 互換性: 文書のみ。

### P-5 関係の `+` は同じ組を重複させないと書く（対象: チュートリアル48行目、CHEATSHEET.md 演算子の表の下／種類: 資料）

- 変更前: 「関係への `+` は和集合で、同じキーの値を置き換えずに加える。」
- 変更後: 「…加える。同じ組が既にあれば関係は変わらない（`borrower + c -> m` は `c` の借り手が `m` なら何もしない）。」
- 互換性: 文書のみ。

### P-6 1行に複数の条件を書いたら警告する（対象: パーサー／種類: 診断）

- 変更前: `guard { not offline request not in committed }` が警告なしで通る。
- 変更後: 同じ行に区切りなしで2つ以上の条件があれば lint 警告を出し、`guard { not offline, request not in committed }` を提案する。サンプルとクイズもカンマ区切りに揃える。
- 互換性: 警告のみなので既存モデルは通る。

### P-7 weak/strong の最小例を表の直下に置く（対象: CHEATSHEET.md「公平性」／種類: 資料）

- 変更後: `toggle` と `serve` だけの window モデルを置き、`weak serve` は反例（toggle だけを繰り返す）、`strong serve` は成立、と並べて示す。
- 互換性: 文書のみ（例の検査を `just idealis-model-test` に足す）。

### P-8 steps の優先順位を一文で書く（対象: CHEATSHEET.md「scope steps が効く検査器」、チュートリアル85行目／種類: 資料）

- 変更後: 「SAT の状態数は `--sat-steps N`、なければファイルの `scope steps`、どちらもなければ4。」
- 互換性: 文書のみ。

### P-9 join の向きの例を足す（対象: CHEATSHEET.md 宣言と式の表／種類: 資料）

- 変更後: `Lock.holder` は全ロックの保持者の和、`holder.a` は `a` が保持するロック、の2例を join の行に添える。
- 互換性: 文書のみ。

### P-10 個体は1要素の集合と書く（対象: CHEATSHEET.md 多重度の行／種類: 資料）

- 変更後: 「個体 `Left` は要素1つの集合として扱う。`if` の腕で集合と個体を混ぜてよい。」
- 互換性: 文書のみ。
