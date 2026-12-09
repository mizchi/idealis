# Reader A レビュー（0162 writing4 r4）

## 1. 課題ごとの迷いと決め方

### V7 返金
- `Amount` は `Nat where { value <= 2 }`。CHEATSHEET「値を扱う」の「0以上の値なら短い `Nat` で書けば足ります」に従った。`Claim` の制約は payment-refined.ideal の `where { fee.value <= amount.value }` をそのまま写した。
- submit: guard `no claim, r.value <= p.value`。「`where` に反する `Slot` を構築する更新は除かれず `Declarations` が `violated`…受け付けない入力は guard に同じ比較を書いて拒否する」に従い、型の制約と同じ比較を guard にも書いた。
- pay: guard `some claim, refunded < claim.refund.value`、update `refunded = refunded + 1`。`some` を先に書くのは「高々一つの値を読むときは、`some` を先に書く」から。
- amend: 「返金済みの額より少なくはできない」を `refund - 1 >= refunded`、つまり `refunded < refund` と読んだ。構築子に式を渡す `Hour(slot.end.value - 1)` と「全体を作り直す」の段落を根拠に `Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }` とした。0 未満にならないことは guard から導けるので追加の guard は置いていない。
- close: guard `refunded = claim.refund.value`、update `claim = none` と `refunded = 0`（「`lone` の変数を空にするには `slot = none`」）。
- reachable は「`lone` のレコードとの等値比較には `some` は要らない」に従いレコード全体と比較した。

### V8 引き継ぎ
- handover の update は `load - t.owner -> t + a -> t`。結合表（`->` が `+`/`-` より強く、`+`/`-` は左結合）から `(load - (t.owner -> t)) + (a -> t)` と読めると判断。owner は `++` で置換（「キーの値を置き換えるには `++`」）。
- transition は CHEATSHEET の `MoveClearsSource`（`let source = before(item.place)` と `source.after(contents)`）をほぼ写した。KeepsOthers は `prev.after(load) = prev.before(load) - t`。
- 判定: `SloppyMoves` は violated（take(T1,A1)→sloppyHandover(T1,A2) で A1 に T1 が残る）。`Consistent` も同じ2手で violated。`HandoverMoves`/`KeepsOthers` は不整合な前状態でも guard から `prev != a` なので holds と判断。
- `scope steps = 4` は「`enum` だけのモデルでは単独の行に書ける」から。

### V9 受付
- two-stores 例の構成を写した。interface は `model InboxComponent` と `var inbox: set Job`、front は `write`、worker は `read`。「書き込みの割り当ては共有変数ごとに一つ」「読み取りのポートは複数の部品から同じ共有変数につなげる」を確認。
- `@OnlyFromInbox` は `@done in @inbox`。判定は violated（accept→process→withdraw）。「読み取りのポートの値をほかの部品が書き換えれば、その部品の `invariant` も `violated` になりうる」と一致。
- `InboxWasAccepted` は `inbox in front_seen`（「部品の状態は接続後の名前で読む」）。`ProcessedTwice` は reachable（同じ J1 を両方が処理、3手で steps 4 に収まる）。
- 判定は `.ideal` に書く場所がないので、コメントに残した。

## 2. 不明瞭・不足だった点

| 課題 | 箇所 | 迷った点 | 重大度 |
| --- | --- | --- | --- |
| V9 | CHEATSHEET 部品表 | component.json の `interface`/`body`/`types` のパスの基準（json の位置か、プロジェクトか）が書かれていない。例が同じディレクトリなので推測 | medium |
| V9 | CHEATSHEET 部品表 | 部品本体の `invariant @X` の判定を指定する方法（`--expect` 以外に、ソースに期待判定を書けるか）がない | low |
| V9 | 読み方の規則 | `some (a & b)` のように `some` の直後に `(` を置いてよいか不明。「次の条件が `(` で始まると前の式の続き」の規則との関係が分からない | medium |
| V7 | 値を扱う | 引数 `p: Amount` を `where` で探索範囲が絞られるのは record 型の例だけ。単一値の `data Amount = Nat where` の引数も 0..2 だけを列挙するか明記がない | low |
| V7 | 値を扱う | `Nat` の変数と `data` フィールドの `.value` を guard で比較できるか（「試作では…比較でき」は `where` の文脈）が曖昧 | medium |
| V9 | 部品表 | interface 側の `scope` は「書いても使われない」が、`scope` なしでよいかは明記がない | low |

## 3. 変更提案

- **資料**（CHEATSHEET 部品表 `部品.component.json` 行）
  - before: 「`interface`（ポートを宣言するモデル）、`types`、`body`、`ports`…」
  - after: 「`interface`、`types`、`body` のパスは component.json のあるディレクトリからの相対パス。…」
- **資料**（読み方の規則・条件の区切り）
  - before: 「次の条件が `(` か `-` で始まると、前の式の続きとして読まれ」
  - after: 「… 前の式の続きとして読まれる。`some (a & b)` のように `no`/`some` などの直後の `(` は続きにならない」
- **資料**（値を扱う、`where` の段落）
  - before: 「試作では `Int`・`Nat` のフィールドを整数リテラルか別の数値フィールドと比較でき」
  - after: 「`where` でも guard でも、`x.value` を `Nat` の変数や整数リテラルと比較できる（`guard { some claim, refunded < claim.refund.value }`）」
- **構文**: 性質に期待判定を付ける `invariant @OnlyFromInbox expect violated { … }` を検討（現在はコメントか CLI の `--expect` のみ）。
- **診断**: component.json のパス解決に失敗したとき、解決に使った基準ディレクトリをエラーに含める。
