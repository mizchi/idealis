# V7・V8・V9 のレビュー（C）

書いたファイルは `out/C/refund.ideal`、`out/C/handover.ideal`、`out/C/intake/{types,front,worker,system}.ideal`。3つとも1回目の実行で読み込みが通り、指定された判定になった（`refund.ideal` と `handover.ideal` は終了コード 0、`intake/system.ideal` も終了コード 0）。

| 性質 | 判定 |
| --- | --- |
| `WithinRefund` | holds |
| `FullRefund` / `AmendedAfterPay` | reachable |
| `HandoverMoves` / `HandoverKeepsOthers` | holds |
| `SloppyMoves`（自分で判断） | violated。`expect violated` を付けた |
| `Consistent`（自分で判断） | violated。`sloppyHandover` の後、前の担当者の `load` にチケットが残る。`expect violated` を付けた |
| `InboxWasAccepted` | holds |
| `BothBusy` | reachable |
| `ProcessedTwice`（自分で判断） | reachable（受付→`left` 処理→`right` 処理の3手） |
| `left_OnlyFromInbox` / `right_OnlyFromInbox`（自分で判断） | violated（処理した後に取り下げると、処理済みの仕事が受付箱にない）。根の `config wired { } expect { … }` に書いた |

## 1. 誤りの記録

課題を書く過程で検査器が出した構文・型の誤りは **0 件**。CHEATSHEET の「値を扱う」「同じ部品を二度つなぐ」と grammar.md の性質の節を先に読み、例の形をそのまま使ったため。

| メッセージ（短縮） | 実際の原因 | 直し方 | 役に立ったか |
| --- | --- | --- | --- |
| （なし） | | | |

合計: 0 件。

参考として、書き終えた後に「最初に書きたくなった形」を一時ファイルで試した結果を下に挙げる。課題の作業中に出た誤りではないので上の件数には数えない。

| 試した形 | メッセージ（短縮） | 役に立つか |
| --- | --- | --- |
| `update { claim.refund = Amount(claim.refund.value - 1) }` | `update assigns whole variables: rebuild claim with Type { …, refund: value }, copying the other fields from claim` | yes |
| `data Amount = Int where value <= 2` | `expected {, got "value"` | partly（`where { … }` の形を示さない） |
| `data Amount = Int where { value in 0..2 }` | `expected a numeric comparison in where` | partly（`0 <= value <= 2` を案内しない） |
| `invariant WithinRefund { refunded <= claim.refund.value }` | `an integer comparison needs exactly one integer on each side. This value may be empty. Check presence with some` | yes |
| `claim = Claim(p, r)` | `expected ), got ","` | no（レコードは `Claim { paid: p, refund: r }` と書く、と言わない） |
| `refunded += 1` | `expected =, got "+"` | partly |
| `t not in after(prev.load)` | `transition binding prev must be used outside before/after: … write prev.after(r)` | yes |
| `transition SloppyMoves on sloppyHandover expect violated { … }` | `expect comes right after the name: transition SloppyMoves expect … on sloppyHandover { … }` | yes |
| `enum Ticket { T1, T2 }` | `expected =, got "{"` | partly |
| `load[t.owner] = t.owner.load - t` と `load[a] = a.load + t` を同じ `update` に | `handover: load assigned twice` | partly（1つの式にまとめる書き方を示さない） |
| `port read inbox`（Front 側） | `front_accept cannot write inbox` | yes |
| `port write inbox`（Worker 側） | `inbox has two write ports, front and left` | yes |
| `connect inbox <- front.inbox`（向きを逆に） | `expected connect INSTANCE.PORT <- STATE` | yes |

## 2. 文法のつまずき

### 2.1 遷移の性質で、`let` した名前から手の後の値を読む書き方（中）

- 構文: `transition HandoverMoves on handover { let prev = t.owner … }`
- 期待した形: `t not in after(prev.load)`。「引き継ぐ前の担当者」を `prev` と固定し、その人の受け持ちを手の後で読む、という順に考えたため。関数型言語なら `after` は式全体にかかる関数として読む。
- 実際の規則: `let` の名前は `after(…)` の中に書けない。`prev.after(load)` と書く。結合が `prev.(after(load))` になる。一方 `prev.load'` も通るので、`after(x)` と `x'` は同じものを2通りで書ける。
- 重さ: 中。grammar.md に注記があったので詰まらなかったが、注記がなければ最初に `after(prev.load)` を書いていた。
- 提案: `let` の名前を手の前の値に固定された定数として扱い、`after(prev.load)` を `prev.after(load)` と同じ意味で受け付ける。束縛の値は `after` の中でも変わらないので意味の曖昧さはない。

### 2.2 値オブジェクトの一部のフィールドだけを変える構文がない（中）

- 構文: `amend` で返金額だけを1減らす。
- 期待した形: `claim.refund = Amount(claim.refund.value - 1)`、あるいは C# の `claim with { refund = … }`。DDD では値オブジェクトは不変だが、「一部を変えた新しい値」を作る構文を持つ言語が多い。
- 実際の規則: `claim = Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }` とフィールドをすべて書き直す。
- 重さ: 中。フィールドが2つなら問題ないが、5〜6個の集約で写し忘れると別の値になる。型は合うので検査器は気づかない。
- 提案: `claim = claim with { refund: Amount(claim.refund.value - 1) }` を足す。`where` の検査は組み立てた値にかける。

### 2.3 同じ関係の別々の行を1つの `update` で置き換えられない（中）

- 構文: `handover` で、前の担当者の行と新しい担当者の行を両方変える。
- 期待した形: `load[t.owner] = t.owner.load - t` と `load[a] = a.load + t`。行単位の更新は CHEATSHEET が `r[k] = e` として推している。
- 実際の規則: 同じ変数への2回の代入として `load assigned twice`。関係全体の式 `load = load - t.owner -> t + a -> t` に戻して書く。この式は `->` が `-`・`+` より強いことを知らないと読めない。
- 重さ: 中。書き直しの形をメッセージが示さず、結合の強さの表を引く必要がある。
- 提案: キーが異なると分かる（guard の `a not in t.owner` で別人と分かる）複数の `r[k] = …` を同時代入として許す。許さないなら、誤りのメッセージに `load = load - k1 -> X + k2 -> Y` の形を出す。

### 2.4 部品の性質の期待を書く場所（中）

- 構文: `Worker` の `invariant OnlyFromInbox` は、つないだ後に violated になる。
- 期待した形: 部品の中で `invariant OnlyFromInbox expect violated { done in inbox }`、または根のモデルに `expect left.OnlyFromInbox violated` を1行。
- 実際の規則: CHEATSHEET と grammar.md は「根のモデルに中身のない構成 `config wired { } expect { left.OnlyFromInbox violated, right.OnlyFromInbox violated }` を書く」と案内する。ただし部品の中に `expect violated` を書いても誤りにならず、終了コード 0 で通った。`config` を1つ置くと、結果のすべての問いに `"config": "wired"` が付く。
- 重さ: 中。案内どおりに書くと、検査の構成ではないものを `config` として作ることになり、意図が読み取りにくい。2通りで通るので、どちらが正しいのか迷う。
- 提案: 根のモデルに `expect { left.OnlyFromInbox violated }` を構成なしで書けるようにする。部品の中の `expect` は、つなぎ方で判定が変わることを示すため警告にするか、誤りにして根に書く形を案内する。

### 2.5 共有変数の `init` を忘れると初期値が自由になる（高）

- 構文: `system.ideal` の `var inbox: set Job` と `init { no inbox }`。
- 期待した形: 集約のコンストラクタのように、宣言した変数は空か既定値から始まる。少なくとも `init` のない `var` は警告になる。
- 実際の規則: `init` を消すと、初期状態の `inbox` がすべての集合をとり、`InboxWasAccepted` が黙って violated になる。構文・型の誤りにはならない。
- 重さ: 高。ポートとつないだ共有変数の初期値は根に書く、という分担を知らないと、部品側に `init` を書いたつもりで忘れ、誤ったモデルになる。
- 提案: `init` で一度も触れない `var` を警告にする。意図的に自由にするなら `init { inbox in Job }` のように明示させる。

### 2.6 `expect` の位置が名前の直後に固定されている（低）

- 構文: `transition SloppyMoves expect violated on sloppyHandover { … }`
- 期待した形: `transition SloppyMoves on sloppyHandover expect violated { … }`。「何についての性質か」の後に「期待」を書く順に読むため。
- 実際の規則: `expect` は名前の直後。`leads_to` でも引数の後・`with` の前。
- 重さ: 低。メッセージが正しい形を示す。
- 提案: `on`・`with` の前後どちらでも受け付け、`fmt` で一方にそろえる。

### 2.7 レコードと単一値の構築子の形が違う（低）

- 構文: `Amount(2)` と `Claim { paid: p, refund: r }`。
- 期待した形: `Claim(p, r)` も書ける（Kotlin の data class、Rust のタプル構造体）。
- 実際の規則: `data X = T` は括弧、`data X = { … }` は波括弧とフィールド名。`Claim(p, r)` は `expected ), got ","`。
- 重さ: 低。
- 提案: メッセージで `Claim { paid: …, refund: … }` を案内する。

### 2.8 `enum` と名前付き `entity` の並べ方が違う（低）

- 構文: `enum Ticket = T1 | T2` と `entity Handler { H1, H2 }`。
- 期待した形: どちらも同じ並べ方。
- 実際の規則: `enum` は `=` と `|`、`entity` は波括弧とカンマ。`enum Ticket { T1, T2 }` は `expected =, got "{"`。
- 重さ: 低。
- 提案: `enum X { A, B }` も受け付けるか、メッセージで `enum Ticket = T1 | T2` を示す。

### 資料の説明不足

- 課題の「操作は構成の外から呼べるように公開する」に合わせて `export behavior` にしたが、grammar.md は「単独の手になるかは `export` ではなく `instance … steps` で決まる」と書く。試すと `export` を外しても判定は同じだった。`export` が何に効くのか（`generate … --public` だけ）を部品の節の先頭で言ってほしい。
- ポートにつないだ共有変数の初期値をどこに書くか（根の `init`）が、部品の節に明示されていない。fixture の `system.ideal` を読んで分かった。
- `data Amount` を `Int where { 0 <= value <= 2 }` と `Nat where { value <= 2 }` のどちらで書くべきか。CHEATSHEET は「同じ値をとる」と書くが、課題の「0 から 2 の整数」に対してどちらが期待されているかは判断できなかった。
- `bin/idealis-check fmt <file>` はファイルをその場で書き換え、何も出力しない。`fmt --help` はファイル名として扱われ `No such file or directory` になる。資料に「その場で書き換える」と書いてほしい。
- 値の型を使うモデルでは、すべての問いの出力に `sat` の `records: no Alloy lowering of value semantics` が付く。合格に影響しないことは資料から読み取れるが、初見では失敗に見える。

## 3. 同じことの別の書き方・覚えにくい特例

- 手の後の値: `after(load)`、`load'`、`prev.after(load)`、`prev.load'`。`let` の名前だけは `after(prev.load)` と書けない。
- 行の置き換え: `owner[t] = a` と `owner = owner ++ t -> a`。後者は右辺が空でありうると型エラーになるので、同じ意味を2通りに書けるのは「空でないと分かる」ときだけ。
- 範囲つきの整数: `Nat where { value <= 2 }`、`Int where { value >= 0, value <= 2 }`、`Int where { 0 <= value <= 2 }`、`Int where { value >= 0 and value <= 2 }`。`where` の中は `,` と `and` のどちらでも区切れるが、`update` では `and` が誤り。
- 部品の名前: `left.done` と `left_done` のどちらも読める。`config … expect { … }` の中も `left.OnlyFromInbox` と `left_OnlyFromInbox` の両方が通る。結果に出るのは下線の形だけ。
- 部品の性質の期待: 部品の中の `expect violated` と、根の `config wired { } expect { … }` の両方が通る。
- 構築子: `Amount(2)`（包む値）、`Claim { … }`（レコード）、`Ready()`（引数のない variant でも括弧が要る）。
- 並べ方: `enum A = X | Y`、`entity A { X, Y }`、`variant A = X | Y(T)`。
- `import`: `model` の前にも中にも書け、意味は同じ。
- `export`: `export enum` は他ファイルから読める型、`export model` は部品、`export behavior` は公開の印で、手になるかどうかには影響しない。同じ語が3つの役割を持つ。
- `transition` の本体で印のない名前は手の前の値。`update` の右辺も手の前の値で、取り込んだ操作の代入後は `x'`。`'` は `transition` では「手の後」、`includes` では「取り込んだ操作の代入後」と、場所で読み方が少し変わる。
- `lone` のレコード: 等値比較（`claim = Claim { … }`）は `some` なしで書けるが、数値比較（`claim.refund.value`）には `some claim implies …` が要る。
