# 読者 C のレビュー（writing4 r3）

## 1. 課題ごとの迷いと決め方

### V7 Refund

- `Amount` は「0 から 2 の整数」を素直に `Int where { value >= 0, value <= 2 }` とした。根拠はチートシート「値を扱う」の「`Int` で `value >= 0` を省くと…負の値も含みます」。`Claim` の制約は `payment-refined.ideal` の `where { fee.value <= amount.value }` をそのまま写した。
- 規則から guard / update への変換:
  - submit: 「申請がないときだけ」を `no claim`、「超える申請は受け付けない」を `r.value <= p.value` にした。チートシートには、`where` に反する構築は除かれず `Declarations` が `violated` になると書いてあるので、guard にも同じ比較を置いた。
  - pay: 「返金済みの額は返金額を超えない」を `refunded < claim.refund.value` にして、`+1` の後も上限以下に収まるようにした。
  - amend: 「返金済みの額より少なくはできない」を `refund - 1 >= refunded`、つまり `claim.refund.value > refunded` にした。`refunded >= 0` なので `Amount(-1)` は作られない。`paid` は `claim.paid` で引き継いだ（「`guard { some slot }` の後なら…構築に使える」）。
  - close: 「払い終えた」を `refunded = claim.refund.value` にし、`claim = none` と `refunded = 0` を同時に代入した。
- `some claim` を数値比較の前に置く順序は、チートシート「高々一つの値を読むときは `some` を先に書く」と「二つのガードに分けてもよい」に従った。
- reachable の等値比較には `some` を付けなかった（「`lone` のレコードとの等値比較には `some` は要らない」）。

### V8 Handover

- handover の load は `load - t.owner -> t + a -> t` にした。結合規則表（`->` は `+`/`-` より強い、左結合）から `(load - (t.owner -> t)) + (a -> t)` と読める。owner は `++` で置き換えた。
- transition は「`MoveClearsSource`」の例（`let source = before(item.place)`、`source.after(contents)`）に合わせた。HandoverKeepsOthers は `prev.after(load) = prev.before(load) - t` とした。`candidate.before(claimed)` の記述があるので書けると判断した。
- 判定: SloppyMoves は violated。take → sloppyHandover の2手で、前の担当者に t が残る。Consistent も同じ2手で violated。sloppyHandover は到達状態でいつでも実行できる操作なので、不整合の状態に到達できる。多重度違反はない（load は `set`）ので、unknown にはならないと考えた。

### V9 Intake

- ポートの書き方は two-stores に倣った。interface は `model` と `var` だけ、型は `types`、本体は `@inbox` で読み書きし、プロジェクトの ports は `{ "inbox": "inbox" }`（チートシートが同名を許している）にした。
- front の withdraw の guard は「受付箱にある仕事」なので `j in @inbox` にした。accept の guard は `j not in @seen` だけにした。受付箱にあるものは必ず seen に入っているので、これで十分。
- worker は「受付箱を読むだけ」なので `read` にし、guard は `j in @inbox, j not in @done` にした。
- 判定: `@OnlyFromInbox` は violated。accept J1 → left_process J1 → front_withdraw J1 の3手で破れる。チートシートの「読み取りのポートの値をほかの部品が書き換えれば…`violated` になりうる」で確信した。ProcessedTwice は reachable（3手で steps 4 に収まる）。
- system 側から `front_seen` / `left_done` を読めることは「プロジェクト側の性質からも `east_head` のように…読める」に頼った。

## 2. 不明瞭・不足だった点

| 課題 | 場所 | 迷った点 | 重大度 |
| --- | --- | --- | --- |
| V7 | チートシート「値を扱う」 | `lone` レコードの1フィールドだけを変える書き方（`{ ...claim, refund: … }` のような更新）がなく、全フィールドを再構築するしかないのか分からない | medium |
| V7 | 同上 | guard を通った後、`Amount(x - 1)` の右辺が負になる心配が本当にないのか（右辺は guard 成立時にしか評価されないのか）が明記されていない | medium |
| V7 | 同上 | `data Amount = Nat where {...}` と `Int where { value >= 0, ... }` のどちらが推奨か。結果は同じと書いてあるが、採点で差が出るのか不安 | low |
| V8 | 「宣言と式」の transition | `let` で束縛した集合の左から `x.before(r)` で join する例が `candidate.before(claimed)` の一文しかない | low |
| V9 | 「同じ部品を二度つなぐ」 | 型断片（`types.ideal`）に `model` 行が要らないことは例から推測するしかない。interface 側には `model` が必須と書いてある | medium |
| V9 | 同上 | 型を、プロジェクトの fragments と component の `types` の両方に書く必要があるのかが文章では曖昧（「同じ型断片を含める」とだけある） | medium |
| V9 | 同上 | 1段落に情報が詰め込まれていて、ポート名・共有変数名・`@` の対応を読み取るのに時間がかかる | low |

## 3. 変更提案

**資料1（型断片）**
- before: 「プロジェクトは各ポートの接続先を指定し、同じ型断片を含める。」
- after: 「型断片（例 `enum Job = J1 | J2` だけのファイル）には `model` 行を書かない。同じファイルを、プロジェクトの `fragments` と各 `.component.json` の `types` の両方に挙げる。」

**資料2（レコードの部分更新）**
- before: （記述なし）
- after: 「`lone` のレコードのフィールドを1つだけ変えるときは、`guard { some claim }` の後で `claim = Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }` と全フィールドを再構築する。」

**資料3（部品の性質の段落を表にする）**
- before: 「同じ部品を二度つなぐ」の長い1段落
- after: 「書く場所 | 書くもの」の表にする（interface: `model`+`var` / body: `@var`・`init`・`@behavior` / project 側: 共有変数・`init`・`scope`）。

**診断1**
- before: `where` に反する構築で、`Declarations` が `violated` と出るだけ
- after: 「`Amount(…)` の構築が `where` に反した（guard に `claim.refund.value > 0` を足すと除ける）」と、構築子の位置と不足している guard の候補を示す。

**構文1**
- before: `claim = Claim { paid: claim.paid, refund: … }`
- after: `claim = claim with { refund: Amount(claim.refund.value - 1) }`（試作の提案。未対応）
