# 読み手 C のレビュー（DDD でドメインモデルを書く設計者）

## わかりにくい点

### C-1 宣言違反を除いた `holds` が CI で素通りし、検査器によって診断の有無まで変わる（high）

- 場所: CHEATSHEET「宣言に反する更新」、R6〜R8、Q4
- どう読んだか: 規則は読めば分かった（R6/R7 は holds、R8 は診断なしで終了コード 0）。ただ、業務ルールを書く側としては「`lone` に反する更新を書いたのに `--expect holds` が緑になる」のは直感に反する。しかも参照評価器・rprob では診断が付き、explicit・SAT では付かないので、どの検査器を CI に使うかで警告の有無が変わる。チュートリアルを読んだ段階では、`Declarations` を別に検査しないと気づけないことに気づけなかった。
- 資料にない推測: R8 で `--expect` 一致なら終了コード 0、という点は idealis-check の README を読めない前提では推測。

### C-2 `--expect` の終了コードが許可資料の中で閉じていない（medium）

- 場所: CHEATSHEET「目的からコマンドを選ぶ」（README へのリンクだけ）、using-models.md の終了コード表
- どう読み違えそうになったか: using-models.md には `idealis check` の「matched/complete=0、mismatch/violation=1、invalid/bounded/empty=2」があり、R8 の選択肢では未確定が 3。別コマンドの表なのに、同じ製品の終了コードとして混ざって読めてしまう。`idealis-check --expect` の 0/1/3 の対応表がチートシートにない。

### C-3 `scope steps` はモデルに書くのに SAT にしか効かない（medium）

- 場所: CHEATSHEET「scope steps が効く検査器」、R4/R5、各クイズの `scope steps = N`
- そうか、と思った点: 規則として明記されたので R4 reachable / R5 unreachable は答えられた。ただ `scope Client = 1, steps = 4` と同じ文に並ぶので、個体数と同様に全検査器の範囲だと読むのが自然。モデルを書く人と検査を回す人が別なら、モデル側の `steps` を信じて「6手まで調べた」と誤解しやすい。

### C-4 空白だけで条件が区切られ、`not` のかかり方を目で追いにくい（medium）

- 場所: CHEATSHEET「条件と代入の区切り」、R1 `guard { not used k not in keys }`
- どう読んだか: 規則（次の字句が演算子でなければ条件が終わる）を当てはめて `not used` と `k not in keys` の2条件と読めた。ただ初見では `not (used k not in keys)` か構文エラーかで迷う。`not ... not in` が1行に並ぶと特に読みにくい。

### C-5 関係の join で原子を右に置く読み方（`held.p`）が資料にない（medium）

- 場所: CHEATSHEET「集合と関係の演算」は `l.holder`（左に原子）だけ。Q11 の `all p: Permit | lone held.p`
- どう読んだか: Alloy の慣習から「p を持つ client の集合」と推測した。資料にない挙動の推測。

### C-6 `lone` の関係に `+` で書くと黙って宣言違反になる（medium）

- 場所: Q4 / R6 の `tag + i -> Red`、CHEATSHEET の `+` と `++` の説明
- どう読んだか: 説明はあるが、`+` と `++` の1文字差で「置換」と「追加」が変わり、追加側を選ぶと検査から除外されるだけで静的には何も言われない。DDD で「状態を上書きする」意図で書いたとき、誤りに気づく経路が `Declarations` しかない。

### C-7 主コマンドの既定の検査器が書かれていない（medium）

- 場所: CHEATSHEET「目的からコマンドを選ぶ」の `idealis-check model.ideal --question 名前`、quiz Q4（検査器の指定なし）
- どう読んだか: `witness` は既定で参照評価器と書いてあるが、`--question` の既定は書かれていない。Q4 では参照評価器が使われる前提で「診断が付く (c)」と答えたが推測。explicit が既定なら (b) になる。

### C-8 有効と無効を繰り返す原因が「公平性のない別の操作」の場合の読み方（low）

- 場所: CHEATSHEET「公平性」、Q6（crash/restart）
- どう読んだか: toggle/serve の例から類推して、公平性のない `crash` も無限回起きうるので `weak send(*)` では足りないと読んだ。「公平性のない操作も無限に起きうる」は `with に挙げていない操作には仮定がない` から読み取れるが、「止まり続けてもよい」側の説明が主で、「起き続けてもよい」側は一言だけ。

### C-9 値の `if` の腕で多重度が違う式を返してよいか（low）

- 場所: Q11 の `if { client.weight = 2 } then free else if { … } then Left else Right`
- どう読んだか: 集合 `free` と単一の `Left` が並ぶ。型検査が通る前提で読んだが、腕の型・多重度の規則は資料にない（推測）。

### C-10 引数なしの `leads_to` と `(*)` 付き公平性の組み合わせ（low）

- 場所: Q9 `leads_to HeadGetsCapacity with { weak grant(*) weak release(*) }`
- どう読んだか: `weak release` と `weak release(*)` の差（どれかの引数か各引数か）は表で分かるが、Q9 では Owner と Light の両方の解放が必要なので `(*)` が効いていると読んだ。`(*)` を外した場合の結果を示す例があると確信が持てる。

## 提案

### P-1 宣言違反を `--expect` の失敗にできるようにする（対象: idealis-check / CHEATSHEET、種類: 診断）

- 変更前: `idealis-check m.ideal --question X --expect holds` は宣言違反があっても終了コード 0。explicit・SAT では診断もない。
- 変更後: 全検査器で `declaration_violation` を付ける。加えて `--expect holds --strict-declarations`（または既定で）宣言違反があれば終了コード 1 にする。
- 互換性: 既定を変えると既存 CI が落ちうるので、まずフラグで導入し、後で既定化を検討。

### P-2 `idealis-check` の終了コード表をチートシートに載せる（対象: CHEATSHEET、種類: 資料）

- 変更前: README へのリンクのみ。
- 変更後: 「判定の語」の下に `--expect` 一致=0 / 不一致=1 / 未確定=3 / エラー=? を表で置き、using-models.md の `idealis check` とは別コマンドだと明記。
- 互換性: 影響なし。

### P-3 SAT 以外で `scope steps` を無視したことを出力する（対象: 各検査器の出力、種類: 診断）

- 変更前: `scope steps = 3` があっても参照評価器は黙って全探索。
- 変更後: 応答に `steps_ignored` のような注記を付ける。将来的には `scope sat steps = 3` のような書き方を検討。
- 互換性: 注記の追加は互換。構文変更は旧構文を残す必要がある。

### P-4 `lone`・`one` の関係に `+` で代入しているとき警告する（対象: 型検査、種類: 診断）

- 変更前: `tag = tag + i -> Red` は静的には何も出ない。
- 変更後: 「左辺が `lone` で、キーに既存の値がありうる。置換なら `++`」と警告。ガードで `no i.tag` を確かめている場合は出さない。
- 互換性: 警告のみなので互換。

### P-5 1行に複数の条件を書くときカンマを促す（対象: フォーマッタ / lint、種類: 診断）

- 変更前: `guard { not used k not in keys }`
- 変更後: `guard { not used, k not in keys }` に整形するか、lint で提案。
- 互換性: 構文は変えない。

### P-6 原子を右に置く join を表に足す（対象: CHEATSHEET「集合と関係の演算」、種類: 資料）

- 変更前: `l.holder` join のみ。
- 変更後: `held.p` は「p を値に持つ左側の集合」を例付きで追加。
- 互換性: 影響なし。

### P-7 主コマンドの既定の検査器を明記する（対象: CHEATSHEET、種類: 資料）

- 変更前: `idealis-check model.ideal --question 名前`（既定不明）。
- 変更後: 「`--checker` を省くと参照評価器（など）」と1文足す。
- 互換性: 影響なし。

### P-8 公平性のない操作が「起き続ける」反例の例を足す（対象: CHEATSHEET「公平性」、種類: 資料）

- 変更後: crash/restart のように公平性のない操作が無限回起きて `weak` が効かない例を、toggle の例の隣に1行で。
- 互換性: 影響なし。

### P-9 値の `if` の腕の型・多重度の規則を書く（対象: CHEATSHEET「条件と代入の区切り」、種類: 資料）

- 変更後: 「腕は同じ要素型で、多重度は代入先で検査する」等、実際の規則を明記。
- 互換性: 影響なし。

### P-10 `weak a` と `weak a(*)` で結果が分かれる例を足す（対象: CHEATSHEET「公平性」、種類: 資料）

- 変更後: 複数の保持者が解放する必要があるモデルで、`(*)` を外すと violated になる例。
- 互換性: 影響なし。
