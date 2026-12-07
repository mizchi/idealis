# 読み手 B のレビュー（writing4）

## 1. 課題ごとの迷いと決め方

### V7 refund
- 型: `data Amount = Nat where { value <= 2 }`、`data Claim = { paid, refund } where { refund.value <= paid.value }`。チートシート「値を扱う」と `payment-refined.ideal` をそのまま写した。`Int where { value >= 0, ... }` と迷ったが「0以上なら短い `Nat` で書けば足ります」に従った。
- `submit`: 規則「超える申請は受け付けない」は guard `r.value <= p.value`。「`where` に反する `Slot` を構築する更新は除かれず `Declarations` が violated … 受け付けない入力は guard に同じ比較を書いて拒否する」に従い、型の制約と guard の両方に書いた。
- `pay`: guard `some claim, refunded < claim.refund.value`、update `refunded = refunded + 1`。「高々一つの値を読むときは `some` を先に書く」に従った。
- `amend`: 「返金済みより少なくできない」を `refund - 1 >= refunded`、つまり `refunded < claim.refund.value` に変形した（pay と同じ guard になる）。update は全体の作り直し `Claim { paid: claim.paid, refund: Amount(claim.refund.value - 1) }`（「フィールドだけを書き換える構文はない」「構築子には式も渡せる」）。
- `close`: guard `refunded = claim.refund.value`、update `claim = none` と `refunded = 0`。
- `refunded` は申請中以外は常に 0 なので submit では触らない。性質は等値比較で書き、`lone` の等値に `some` は不要という記述に頼った。

### V8 handover
- `load - (t.owner -> t) + (a -> t)` で前の担当者から外し `a` に加えた。結合の強さ表で左結合を確認したが、読みやすさのため括弧を付けた。
- `owner` の置き換えは `++`（「キーの値を置き換えるには `++`」）。
- 遷移の性質は `MoveClearsSource` の例（`let source = before(item.place)` と `source.after(contents)`）をそのまま使った。
- 判定: `SloppyMoves` は violated（take→sloppyHandover で前の担当者に残る）。`Consistent` も violated（同じ2手）。`HandoverKeepsOthers` は不整合な状態からでも前の担当者の行は「元 − t」になるので holds と考えた。
- 迷い: sloppyHandover の後に handover が来る状態でも `HandoverMoves` は holds のままか。`prev ≠ a` が guard で保証されるので holds と判断した。

### V9 intake
- ファイル構成はチートシートの部品の表と `two-stores` を写した。interface に `scope` を書くか迷い、例に合わせて書いた（「書いても使われない」）。
- 前の部品の取り下げの guard は `j in @inbox` のみ。`@seen` の確認は不変条件から冗長なので省いた。
- 処理の部品は `read` ポート。guard `j in @inbox, j not in @done`。
- 判定: `@OnlyFromInbox` は violated（処理後に取り下げ）。根拠は「読み取りのポートの値をほかの部品が書き換えれば、その部品の `invariant` も `violated` になりうる」。`ProcessedTwice` は reachable（3手で `steps = 4` に収まる）。
- 迷い: `system.ideal` から部品の変数を `front_seen` と読めるか。「部品の状態は `east_head` のように接続後の名前で読む」に頼った。

## 2. 不明瞭・不足だった点

| 課題 | 場所 | 迷ったこと | 重要度 |
| --- | --- | --- | --- |
| V7 | チートシート「値を扱う」 | 型の `where` と guard の両方に書く必要があるか。説明が `Slot`/`Hour` 例の段落に埋もれている | 中 |
| V7 | 同上 | `Amount(x - 1)` の `x - 1` が負になる場合の扱い（Nat で scope_exit か Declarations か）が1文で分かりにくい | 低 |
| V8 | 「読み方の規則」 | `transition` の `let` の束縛値が空（lone が空）のときの意味。`some candidate` の注意はあるが、guard で保証されるなら不要かが書かれていない | 中 |
| V8 | 宣言と式 | `iff` を量化子の本体に入れたとき、`all ... | a in X iff t in Y` の結合（`iff` が最弱）が量化子の本体全体を取るか | 中 |
| V9 | 部品の表 | 部品本体で `init` を書かない共有ポートの初期値はどちらで決まるか（プロジェクト側と明記はあるが、両方に書いたらどうなるか不明） | 低 |
| V9 | 部品の表 | interface の `model` 名に制約があるか、`scope` を省いてよいか | 低 |
| V9 | 全体 | プロジェクト性質の `reachable` で `steps` が SAT 以外に効かない旨が部品節から辿れない | 低 |

## 3. 変更提案

- **資料**（チートシート「値を扱う」）
  - before: 「受け付けない入力は guard に同じ比較を書いて拒否する（`guard { no slot, s.value <= e.value }`）。」
  - after: 「型の `where` は拒否ではなく『その値は作れない』という宣言。引数から組み立てる操作では、同じ比較を guard にも必ず書く（`guard { no slot, s.value <= e.value }`）。」
- **資料**（量化と論理の行）
  - before: 「本体には `implies`・`iff` も置ける」
  - after: 「本体には `implies`・`iff` も置け、`iff` は本体の最後のカンマまでをまとめて取る（`all t | all a | a in t.owner iff t in a.load`）」
- **資料**（transition の `let`）
  - before: 「`some candidate` は候補が空の場合に含意の前提が成立するのを防ぐ。」
  - after: 同文に続けて「guard で値の存在が保証される操作（`guard { some t.owner }`）では省ける。」
- **診断**: 構築子 `Amount(e)` で `e` が `where` 外になりうるとき、型検査で「guard に `e >= 0` 相当がない」警告を出す。
- **構文**: レコードの一部更新 `claim = claim with { refund: Amount(...) }` を試作する。before: `Claim { paid: claim.paid, refund: ... }`、after: `claim with { refund: ... }`。
