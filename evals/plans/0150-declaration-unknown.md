# 0150: 宣言に反する更新を範囲外と同じく `unknown` にし、例の条件の区切りをそろえる

[0149](../iterations/0149-ideal-rules.md) の変更後の読み手3人が全員、重さ high で次を挙げた。`lone` などの宣言に反する更新があると、その状態は探索されない。それでも他の問いは `holds` / `unreachable` を返し、`--expect holds` は終了コード 0 で通る。explicit と SAT は診断も付けない。AGENTS.md の「探索が成立していない場合に合格させない」に反する。

また、0148 と 0149 の4回の評価すべてで、3人が「1行に空白だけで並べた条件の境目が見えない」と挙げた。例のモデル自体がカンマを使っていない。

ユーザーの判断（2026-12-07）:

1. 宣言違反は範囲外（scope exit）と同じに扱う。
2. 例の書き方をカンマか改行にそろえる。構文は変えない。

基準は `eval/ideal-clarity` の 0b94c0e04。

## 変更1: 宣言違反のときの答え

`idealis-check` の答えの層で、範囲外の扱いに合わせる。

- `Declarations` と `Scope` 以外の問いで、判定が `holds` か `unreachable` のとき、宣言違反の状態があれば `unknown` にする。診断は `declaration_violation`。
- `violated` / `reachable` / `empty` は変えない。反例や到達の証拠は、違反した状態より前の正しい状態の中で見つかったもの。
- 対象の検査器:
  - reference と rprob: 報告の `declarations` が `Violated` なら `unknown` にする。
  - explicit: 範囲外の追加の探索と同じく、`holds` / `unreachable` のときだけ `Declarations` を追加で探索する。モデルに多重度の制約（`lone` / `one` / `some`）か refinement がないときは探索しない。
  - SAT: `holds` / `unreachable` のときだけ、同じ手数で `Declarations` を追加で調べる。反例があれば `unknown`。
- 時相の問いは既に `unknown`（変えない）。
- `idealis-semantics` の `Report.verdicts` と rprob の報告は変えない。conform、契約、traceability などの別の利用者の扱いは、この計画の範囲外とする。
- 判定が変わるので、既存の CI や `--expect holds` で通っていた検査が落ちうる。互換のための旗は作らない。

TDD: `crates/idealis-check/tests/declarations.rs` を、4つの検査器すべてで `unknown` と `declaration_violation` を期待する形に先に書き換え、失敗を確かめてから直す。`Declarations` 自身は `violated` のまま。宣言違反のないモデルで、explicit と SAT の答えと診断が変わらないことも確かめる。

## 変更2: 例の条件の区切り

- 資料（`docs/ideal-tutorial.md`、`crates/idealis-model/CHEATSHEET.md`、`docs/specification.md`、`docs/using-models.md`）の例と `examples/model-patterns/` の `.ideal` で、1行に空白だけで並べた複数の条件を、カンマ区切りか1行1条件にする。
- `update` の中の代入は対象外（カンマは使えない）。区切りの規則の説明そのもの（空白でも区切れることの説明）は残す。
- 意味は変えない。書き換えた `.ideal` すべてで、書き換えの前と後の各問いの判定が一致することを検査器で確かめる。
- 位置（行・列）を期待値に持つテストや固定入力が例を参照する場合は、その期待値も確かめる。

## 変更3: `update` の1行代入（追加、2026-12-07 のユーザーの判断）

変更2の後、`update { saved = current seenAt = writes }` のように1行に並べた代入が `saved = current seenAt` と読める問題が残った。`update` ではカンマが使えないので、例を1行1代入にそろえる。

- 対象は変更2と同じ資料と `examples/model-patterns/` の `.ideal`。代入が2つ以上ある1行の `update` を、1行1代入の複数行にする。代入が1つの `update { x = y }` は変えない。
- 構文と意味は変えない。変更2と同じく、書き換えの前後で `idealis-check` の出力が一致することを確かめ、テストが元の文字列を参照するファイルは書き換えない。

## 判定

- 変更1は挙動の修正で、テストと `just check` / `just wasm-test` が通れば取り入れる。代理読み手の評価はしない。
- 変更2は表記の統一で、判定が変わらないことを確かめて取り入れる。0148 と 0149 のクイズは満点に張り付いて読み手を見分けなかったので、この変更の効果をクイズの点では測らない。

## 記録

- 結果は `evals/iterations/0150-declaration-unknown.md`。
