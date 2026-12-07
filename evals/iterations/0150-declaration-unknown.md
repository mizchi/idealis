# 0150 宣言に反する更新を範囲外と同じく `unknown` にし、例の条件の区切りをそろえる

[事前の計画](../plans/0150-declaration-unknown.md)どおり、ユーザーの判断（宣言違反は範囲外と同じに扱う、例の書き方をそろえる）を取り入れた。基準は `eval/ideal-clarity` の 0b94c0e04。

## 変更1: 宣言違反のときの答え

`Declarations` と `Scope` 以外の問いで、宣言に反する更新があれば、`holds` と `unreachable` を `unknown`（診断 `declaration_violation`）にした。`violated` と `reachable` は変えない。

- reference と rprob: 報告の `declarations` が `Violated` のとき。
- explicit: `holds` / `unreachable` のときだけ `Declarations` を追加で探索する。多重度の制約も refinement もないモデル（`Model::has_declarations`）では探索しない。
- SAT: `holds` / `unreachable` のときだけ、同じ手数と残りの予算で `Declarations` を調べる。`unreachable` を `empty` と区別するための既存の問い合わせを使い回す。SAT の診断には `depth` がないので、`declaration_violation` の `depth` を省略可能にした。

テストは先に書き換えて失敗を確かめた（`crates/idealis-check/tests/declarations.rs`）。

- 宣言を壊すモデル: 4つの検査器すべてで、`transition`・`invariant`・`reachable` の答えが `unknown` になり、`--expect` は通らない。`Declarations` は `violated`。
- 違反より前に証拠があるモデル: `violated` / `reachable` のまま。
- 宣言を壊さないモデル: 判定は変わらず、診断も付かない。

既存の期待値のうち2つが、黙って通る挙動を固定していた。

- `fixtures/rmodel/declared.model` の規則 MUTEX-ONE-HOLDER と WAIT-EXACTLY-ONE: `grab` に guard がなく、`lone` の宣言が2人目の保持者を探索から除くことで `OneHolder` を `holds` にしていた。`idealis-check` の答えは `OneHolder`・`OneWaiting` とも `unknown` になった。この固定入力は 0091 で、多重度を無視する lowering を検出するために置かれ、`fixtures/rmodel/oracle.json` に lowering した文書の SHA-256 と Alloy 6.2.0・TLC の判定を記録している。`grab` に guard を足すと記録を取り直す必要があり、この環境には Java がないので、モデルは変えなかった。`tests/registry.rs` は、`Declarations` が `violated` のモデルでは、主張の `holds`・`unreachable` に対して `unknown` を期待するようにした。lowering の段の判定（`idealis-model` の `engines.rs`）は変わらない。
- `tests/registry.rs` と `tests/transition.rs` の SAT の `empty` との区別: 宣言を壊すモデルの期待値を `unreachable`・`holds` から `unknown` にした。`empty` と区別する意図は残る。

`idealis-semantics` の `Report.verdicts` と rprob の報告は変えていない。conform、契約、traceability などの利用者は、それぞれの既存の扱いのまま。

## 変更2: 例の条件の区切り

`examples/model-patterns/` の `.ideal` 138件（1128か所）とチートシートのモデル4か所で、1行に空白で並べた条件の境目にカンマを足した。`update` の代入は変えていない。チートシートの区切りの規則の例 `guard { not offline request in pending }` は、空白でも区切れることを示す例として残した。

- 書き換えの前と後で、ファイル単体143件、`project.json` 12件、`spec-check` 2件の `idealis-check` の出力（JSON、stderr、終了コード）がバイト単位で一致した。
- テストが元の文字列を `source.replace` で書き換える5ファイルは、書き換えなかった（`lease/resync-source.ideal`、`stream-terminal/multi-stream.ideal`、`worker-transfer/graph-reachability.ideal`、`worker-barrier/reuse.ideal`、`crash-recovery/refill-queue.ideal`）。
- 生成した `idealis-generated.d.ts` はチェックイン済みのものと一致した。

## 変更3: `update` の1行代入

[計画への追記](../plans/0150-declaration-unknown.md)どおり、`update { saved = current seenAt = writes }` のように1行に並べた代入を1行1代入にした。`examples/model-patterns/` の `.ideal` 62件（113行）とチートシートの `Service` の `serve` 1か所。文としての `if` の分岐の中も分けた。代入が1つの `update` は変えていない。

- 書き換えの前と後で、80ファイル、`project.json` 12件、`spec-check` 2件の `idealis-check` の出力369件がバイト単位で一致した。生成した `.d.ts` も一致した。
- 書き換えなかったのは18件。テストが元の文字列を `.replace` で参照する13件と、`crates/idealis-model/review.md` が行番号でリンクする5件。
- 変更2の走査は行頭のブロックだけを拾っていて、`subscriptions/delayed-notice.ideal` の `guard` 2か所とチートシートの断片 `guard { open waiting }` を取りこぼしていた。カンマを足し、`delayed-notice.ideal` の rprob の出力が一致することを確かめた。

## 0149 の誤り

0149 でチートシートに足した `update` の断片と公平性の例の断片が ` ```ideal ` のフェンスにあり、`idealis-model` の `cheatsheet` テストが「モデルではない」と落ちていた。0149 では `just check` と `just wasm-test` だけを実行し、このテストを実行していなかった。断片のフェンスを ` ```text ` にした。

## 確認

- `cargo test --no-fail-fast`（idealis-check、idealis-model、rprob、idealis-syntax）、idealis-check の `clippy -D warnings` と `cargo fmt --check`
- `just check`、`just wasm-test`、`just model-patterns-test`、`just idealis-check-boundaries`、`just shipment-test`、law-examples の `cargo test`

## 判定

計画の基準で、変更1と変更2を取り入れる（`adopt`）。代理読み手の評価はしていない。0149 の規則クイズ R8（explicit の診断と終了コード）は、採点時に検査器を実行して正解を求めるので、この変更の後に採点すると正解が変わる。0149 の記録は変更前の検査器で採点したもの。

## 残りの解消（`declared.model`）

ユーザーの判断（2026-12-07）で、`fixtures/rmodel/declared.model` の `grab` に `no l.holder` を足し、規則 MUTEX-ONE-HOLDER と WAIT-EXACTLY-ONE の答えを `holds` に戻した。

`fixtures/rmodel/oracle.json` は `evals/experiments/rmodel/oracle.sh` で取り直した。

- 記録にあった TLC `0068-tlc-1.8.0.jar`（SHA-256 `7e53aa63…`）は手元になかった。GitHub の v1.8.0 は更新され続ける pre-release で、今の `tla2tools.jar` の SHA-256 は `28db9aef…` と一致しなかったので使わなかった。
- 代わりに、0138 で記録した TLC 1.7.4（SHA-256 `936a2620…`、一致を確認）と、0034 で記録した Alloy 6.2.0（SHA-256 `6b8c1cb5…`）、`.artifacts/jdk` の JRE 21.0.13.1 で取り直した。
- 20行のうち `declared` 以外の17行は、文書のハッシュも Alloy・TLC の結果も前の記録と一致した。`declared` の3行は文書のハッシュだけが変わり、結果（`BothHeld` は found、`OneHolder`・`OneWaiting` は none）は同じ。
- `justfile` のレシピの既定の jar（`.artifacts/0068-tlc-1.8.0.jar`）は変えていない。

`tests/registry.rs` の「`Declarations` が `violated` のモデルでは `unknown` を期待する」扱いは残した。今の主張のモデルには当てはまるものがない。
