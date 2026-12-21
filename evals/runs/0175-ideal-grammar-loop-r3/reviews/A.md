# `.ideal` 初回利用のレビュー（V7・V8・V9）

書いたファイルは `out/A/refund.ideal`、`out/A/handover.ideal`、`out/A/intake/{types,front,worker,system}.ideal`。どれも `bin/idealis-check` で終了コード 0（期待どおりの判定）、`fmt --check` でも差分なし。

| 性質 | 判定 |
| --- | --- |
| V7 `WithinRefund` / `FullRefund` / `AmendedAfterPay` | holds / reachable（深さ 3）/ reachable（深さ 2） |
| V8 `HandoverMoves` / `SloppyMoves` / `HandoverKeepsOthers` / `Consistent` | holds / violated / holds / violated |
| V9 `InboxWasAccepted` / `BothBusy` / `ProcessedTwice` / `left_OnlyFromInbox`・`right_OnlyFromInbox` | holds / reachable / reachable / violated |

`SloppyMoves` は前の担当者の受け持ちにチケットが残るので violated。`Consistent` は `sloppyHandover` の1歩で owner と load がずれるので violated。`OnlyFromInbox` は処理後に `front.withdraw` で受付箱から抜けるので violated（深さ 3）。`ProcessedTwice` は2つの処理の部品が互いを知らないので reachable。

## 1. 誤りの記録

本番のモデルを書く過程で検査器が出した構文・型の誤りは **0 件**。CHEATSHEET を先に読んで `where` の書き方、`r[k] = e`、`transition … on`、`connect … <-` を確かめてから書いたため。

その後、TLA+ / Alloy の癖で最初に書きそうだった形を、出力の外（scratchpad の probe ファイル）で 1 つずつ試した。以下はその probe で出た誤り。本番の件数には含めない。

| # | メッセージ（短縮） | 実際の原因 | 直し方 | 役立ったか |
| --- | --- | --- | --- | --- |
| p1 | `expected a numeric comparison in where` | `where { value in 0..2 }`。`where` は比較の連鎖だけ | `where { 0 <= value <= 2 }` | partly（`in` が使えないことと代替の形は出ない） |
| p2 | `an integer comparison needs integers: Amount wraps Int, so read its number as x.value` | `guard { r <= p }` と data 同士を比較 | `r.value <= p.value` | yes |
| p3 | `update assigns whole variables: rebuild claim with Type { …, refund: value }, copying the other fields from claim` | `claim.refund = …` とフィールドだけ代入 | `claim = Claim { paid: claim.paid, refund: … }` | yes |
| p4 | `update assigns: write claim = none to empty claim (no claim is a condition, …)` | `update { no claim }` | `claim = none` | yes |
| p5 | `expected =, got "'"` | `behavior` の `update` で `refunded' = refunded + 1` と書いた | `refunded = refunded + 1`（プライム付きは `action` の中だけ） | no |
| p6 | `set operation of different sorts: Set[Amount] and Set[Nat]: … make one with Amount(n)` | `refund: claim.refund - 1`。data から整数を引いた | `Amount(claim.refund.value - 1)` | partly（内容は正しいが位置が `behavior` の行頭 22:3 で、式を指さない） |
| p7 | `Claim: where field refund must be Int or Nat: … write refund.value` | `where { refund <= paid }` | `refund.value <= paid.value` | yes |
| p9 | `comparison of different sorts: Set[Amount] and Set[Nat]` | 性質で `claim.paid = 2` | `claim.paid = Amount(2)` | yes |
| h1 | `expect comes right after the name: transition HandoverMoves expect … on handover { … }` | `transition X on handover expect holds` | `transition X expect holds on handover` | yes |
| h3 | `handover: load assigned twice` | `load[t.owner] = …` と `load[a] = …` を同じ `update` に書いた（キーは別） | `load = load - t.owner -> t + a -> t` | no（位置が `behavior` 行、代替の書き方も出ない。`explain` も「型が合わない」としか言わない） |
| h4 | `transition binding prev must be used outside before/after: … write prev.after(r)` | `after(prev.load)` | `prev.after(load)` | yes |
| h7 | `expected a name, got ">"` | `<=>`（Alloy の同値） | `iff` | no |
| w2 | `left_process cannot write inbox` | `port read` を `process` で書き換えた（意図的な確認） | 書かない | yes |
| w3 | `expected connect INSTANCE.PORT <- STATE` | `connect inbox -> left.inbox` | `connect left.inbox <- inbox` | yes |
| w4 | `right is missing port inbox` | `right` の `connect` を書き忘れ | `connect right.inbox <- inbox` | yes |

合計: 本番 0 件、probe 15 件（yes 10、partly 2、no 3。yes には意図的に確かめた w2 を含む）。

## 2. 文法のつまずき

### 2.1 `behavior` の `update` でプライムが書けない（p5）
- 期待した形: `update { refunded' = refunded + 1 }`。TLA+ の `x' = x + 1` の習慣。`transition` の中では `x'` が「手の後」として読めるので、`update` でも通ると思った。
- 実際の規則: `behavior` の `update` は `name "=" value` だけ。`hash_name "'" "=" value` は `action` の中だけ（`primed_assignment`）。さらに `update` の右辺で `x'` を読むと「取り込んだ操作の代入後」の意味になる（#312）。
- 重大度: medium（メッセージ `expected =, got "'"` が `action` も `behavior` も案内しない）。
- 提案: `behavior` の `update` の左辺の `x'` は専用の誤りにし、「`update` の左辺は印なしの `x = …`。プライムで書くなら `action`」と出す。

### 2.2 同じ関係への行の置き換えを2つのキーで書けない（h3）
- 期待した形: `load[t.owner] = t.owner.load - t` と `load[a] = a.load + t`。TLA+ の `[load EXCEPT ![old] = … , ![a] = …]` と同じ感覚。
- 実際の規則: 1つの `update` で同じ変数への代入は1回。`r[k] = …` を2回書くとキーが違っても `load assigned twice`。
- 重大度: medium（引き継ぎや移動は2行を同時に書き換えるのが典型なので、最初に書く形がこれになる）。
- 提案: キーが引数・個体で互いに異なると分かる場合は `r[k1] = e1, r[k2] = e2` を許す。許さないなら誤りの位置を2回目の代入に置き、`load = load - k1 -> X + k2 -> Y` の形を案内する。

### 2.3 `transition` の `expect` と `on` の順序（h1）
- 期待した形: `transition HandoverMoves on handover expect holds { … }`。「どの操作で」を名前の直後に置き、判定の期待は最後、と読んだ。
- 実際の規則: `"transition" hash_name [ expectation ] [ "on" name ]`。`expect` が先。
- 重大度: low（メッセージが正しい順序をそのまま示す）。
- 提案: 両方の順序を受け付ける。`config … { } expect { … }` は本体の後ろ、性質の `expect` は名前の直後と、`expect` の位置が構文ごとに違うので、順序を固定する利点が小さい。

### 2.4 `data` で包んだ数を整数リテラルと比べられない（p2・p7・p9）
- 期待した形: `claim.paid = 2`、`where { refund <= paid }`、`guard { r <= p }`。Alloy でも TLA+ でも、範囲を絞った整数は整数のまま比べられる。
- 実際の規則: `data Amount = Int where …` は別の型で、`Amount(2)` で作り `x.value` で読む。`where` の中でもフィールドは `refund.value`。
- 重大度: medium（メッセージは良いが、1モデルで3箇所ずつ `.value` か `Amount(…)` を足すことになり、採点で足される性質の書き手も同じところで間違えそう）。
- 提案: 比較の片側が整数リテラルで、もう片側が数を1つ包む `data` のときは `Amount(2)` に読み替える。`where` の中ではフィールド名だけで `.value` を表す（`where { refund <= paid }`）。

### 2.5 `transition` の `let` 束縛を `after(…)` の中で使えない（h4）
- 期待した形: `let prev = t.owner` のあと `t not in after(prev.load)`。`after` は「式全体を手の後で評価」と読んだ。
- 実際の規則: 束縛名は `after(…)` の外に置き、`prev.after(load)` と書く。同じことを `prev.load'` でも書ける。
- 重大度: medium（メッセージは正しい形を示すが、`after(e)` が式を取る関数なのか、名前に付く修飾なのかが場所で変わる）。
- 提案: `after(e)` の中の `let` 束縛は「手の前の値で固定した定数」として読み、`after(prev.load)` を `prev.after(load)` と同じ意味で受け付ける。

### 2.6 `<=>` が無い（h7）
- 期待した形: `a in t.owner <=> t in a.load`（Alloy）。
- 実際の規則: `iff` だけ。
- 重大度: low。
- 提案: `<=>` / `=>` を `iff` / `implies` の別綴りとして受けるか、受けないなら `expected a name, got ">"` ではなく「`<=>` は `iff` と書く」と出す。

### 2.7 部品の性質の期待を書くために空の `config` が要る（V9）
- 期待した形: 部品の性質の期待は、根のモデルで `expect { left.OnlyFromInbox violated }` か、性質の宣言の側で書く。
- 実際の規則: CHEATSHEET は「根のモデルの構成に `config wired { } expect { east.WithinHead violated }` と書く（中身のない構成でよい）」とする。構成も期待も書かないと、部品の `invariant` は既定の `holds` で比べられて終了コード 1。一方、部品の中に `invariant OnlyFromInbox expect violated { … }` と書いても通り、`left_`・`right_` の両方に効く。
- 重大度: medium（空の `config` は構成の意味を持たない。期待を書くためだけに `config` を足すと、採点で足される性質もその構成で走る）。
- 提案: 根のモデルに構成なしの `expect { left.OnlyFromInbox violated }` 宣言を足す。または部品の中の `expect` を正式な書き方として文法に書く。

### 2.8 `connect` の向きが `<-` だけ（w3）
- 期待した形: `connect inbox -> left.inbox`。
- 実際の規則: `connect INSTANCE.PORT <- STATE` だけ。
- 重大度: low（メッセージが形をそのまま示す）。
- 提案: 現状でよい。`->` は関係の直積と同じ記号なので、向きを1つに決めるのは妥当。

### 資料の説明不足

- `instance … steps` を書かないときに部品のすべての操作が単独の手になることが、`docs/grammar.md` には書かれていない（「`instance … steps` で決まる」だけ）。fixture の `steps none` から逆算した。
- V9 で `system.ideal` から `import { Job } from "./types.ideal"` を消しても読める（部品の import を通して `Job` が見える）。型が部品の import で根に漏れるのか、それとも意図した挙動なのかがどこにも書かれていない。
- 構成の固定と範囲の項目 `scope` を `config wired { scope steps = 4 }` と書けるが、モデルの `scope` との関係（丸ごと置き換え）は CHEATSHEET の表にしかない。
- `data` / record の値を含むモデルは SAT が `records: no Alloy lowering of value semantics` で答えず、参照評価器だけが答える。V7 は参照評価器1つの判定で終わるが、これは CHEATSHEET の表の中の括弧書き（「SAT は値を扱わず `unsupported`」）でしか分からない。
- 型エラーの位置が `behavior` の行頭を指すことがある（p6、h3）。どの式が原因かを探すのに `explain` を使っても情報が増えない。

## 3. 同じことの別の書き方・覚えにくい特例

- 0〜2 の数の型が4通り書ける: `Nat where { value <= 2 }`、`Int where { 0 <= value <= 2 }`、`Int where { value >= 0 and value <= 2 }`、`Int where { value >= 0, value <= 2 }`。CHEATSHEET は「短い `Nat` で書けば足ります」とするが、課題文は「0 から 2 の整数」なので `Int` 版も自然に出てくる。
- キーの行の置き換えが3通り: `owner[t] = a`、`owner = owner ++ t -> a`（右辺が空になりうると型エラー）、`withoutKeys(owner, t) + t -> a`。`++` だけが「右辺が空のとき古い行を残す」特例を持つ。
- 手の後の値が4通り: `after(load)`、`load'`、`prev.after(load)`、`a.load'`。手の前も `before(x)` と印なしの `x` の2通り。`let` 束縛だけは `after(…)` の中に入れられない（2.5）。
- 空にする操作が場所で変わる: 条件では `no claim`、`update` では `claim = none`。`init` は条件なので `no claim`。
- 区切り: `guard`・`init`・性質はカンマ・空白・改行・（条件の）`and` のどれでもよい。`update` は `and` だけ禁止。`where` はカンマと `and`。
- 性質の期待の位置: 性質では名前の直後（`transition X expect holds on op { … }`）、構成では本体の後ろ（`config c { … } expect { … }`）。部品の性質の期待は、ドキュメント上は根の構成だが、部品の中の `expect violated` も受け付けられる（2.7）。
- 名前空間の綴りが2通り: ソースでは `left.done`・`left.OnlyFromInbox`、結果と標準エラーでは `left_done`・`left_OnlyFromInbox`。ソースに `left_done` と書いても読める（w6 で確認）。誤りの出力（`left_OnlyFromInbox: expected holds …`）を見てそのまま `config` に書き写すと、ドットの形を求める規約から外れる。
- `export behavior` と `instance … steps`: 課題は「操作は構成の外から呼べるように公開する」なので `export behavior` を付けたが、単独の手になるかは `export` と関係がない。「公開」が2つの意味を持つ。
- `import` はモデルの前にもモデルの中にも書け、「どちらに書いても同じ意味」。部品ファイルは前、根のモデルの例は中に書いていて、例の側で揃っていない。
- `enum` のメンバーは `J1` と裸で書くが、引数のない `variant` のタグは `Ready()` と括弧が要る。同じ「名前だけの値」で書き方が違う。
