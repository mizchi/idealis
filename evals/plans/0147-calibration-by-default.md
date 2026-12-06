# 0147: 拒否する例のない law を、既定で合格にしない

[0146](../iterations/0146-law-example-cost.md) で `law` を採用したが、`rejects` が1件もない law（`uncalibrated`）は既定で `matched` として扱い、`--require-calibration` を付けたときだけ未確定（`unknown`）にしている。この既定では、law の例を消しても検査は通る。bend の #1904（law の意味を決める部分を AI が書き換えて、law が意図より弱くなった）と同じ形で、確かめていない law が合格に見える。AGENTS.md の「探索や生成が成立していない場合に合格させない」にも合わない。

この計画は、`uncalibrated` を既定で `unknown` にし、`--require-calibration` を外す。

基準は `feat/spec-law` の f37bb2b6c。

## 変更

- `idealis-check` の `law-check`、`spec-check`、`traceability` は、`uncalibrated` の law を既定で `unknown`（終了コード 3）にする。今の `--require-calibration` と同じ扱い。
- `--require-calibration` は削除する。この flag は未 merge の `feat/spec-law` にしかなく、公開した版はない。受け付けたまま何もしない互換用の扱いはしない。
- 確かめない書き方を許す flag（`--allow-uncalibrated` など）は足さない。例を書く前の law は、`rule` のまま書く。
- claim の種類に例の評価器がない law（`reachable`、`leads_to`、`eventually`）は、例が0件でも `unsupported`（`unknown`）にする。今は例が0件だと `uncalibrated` になり、評価器がないことが表に出ない。こうした規則は、評価器ができるまで `rule` で書く。
- 集約の順は `invalid > mismatch > unsupported > uncalibrated > matched` のまま。`uncalibrated` は `unknown` として出すが、状態の名前は残して、理由がわかるようにする。
- `rule`（law でない規則）の扱いは変えない。
- `docs/specification.md` の「既定では警告で」の文、SUPPORT.md の項目、CLI の使い方の表示を直す。

## 正しさ（結果を見る前に固定）

- Red: 次のテストを先に書き、変更前に失敗することを確かめる。
  - `admits` だけの law で、`law-check` が flag なしで終了コード 3、rule の状態が `unknown`、例の状態が `uncalibrated`（`crates/idealis-check/tests/law_check.rs` の `calibration_is_required_only_on_request` を書き換える）。
  - 例のない law で、`spec-check` と `traceability SPEC --rule ID` も `unknown`（`--law` は `law-check` だけの引数）。
  - `reachable` の claim を持つ例0件の law が `unsupported`（`crates/idealis-spec/tests/law_examples.rs`）。
  - `--require-calibration` を渡すと、未知の引数として使い方のエラー（終了コード 2）。
- Green: 上記が通る。`just check`、`just wasm-test`、`just idealis-check-test`、`just idealis-spec-test`、`just support-check`、cargo fmt / clippy（`-D warnings`）が通る。
- 人工故障（どれもテストが検出する）:
  - `uncalibrated` を `matched` に戻す。
  - 例0件の `reachable` の law を `uncalibrated` のままにする。
  - `spec-check` だけ、または `traceability` だけ、古い対応のままにする。

## 計測（結果を見る前に固定）

### 例を消した版の検出

- 対象は 0146 と同じ2つの spec と7件の law。
- 0146 の `cost.py` の `strip`（`rejects` / `admits` を機械的に除く）で作った版を、変更前と変更後の `idealis-check` の `law-check` に掛ける。
- `rejects` だけを除いた版も作る（`admits` は残す）。law ごとに、その law の `rejects` だけを除いた版も作る（7版）。
- 検出 = 終了コードが 0 以外で、該当の law の状態が `unknown`。
- 変更前は全版が終了コード 0 になること（今の既定で見逃していること）も記録する。

### 対照

- 元の2つの spec は、変更前と変更後で、終了コード、全体と各 law の状態、例ごとの結果がすべて同じ。
- `worker-microblog` の `delivery.ideal` と `public.ideal` の規則（law でない）は、`traceability` の出力が変更前と同じ。
- `just spec-check`（リポジトリ自身の仕様）は変更前と同じく通る。この検査は law を評価しないので、変わらないことを確かめるだけ。

### 費用

- 実行時間は測らない。状態の対応を変えるだけで、評価の処理は変えないため。
- 変更が影響するリポジトリ内の law の数を数える（例のない law と、評価器のない種類の law）。

## 判定（結果を見る前に固定）

- `adopt`: 正しさのテストが Red から Green になり、人工故障をすべて検出し、例を消した版をすべて検出し、対照がすべて変わらない。
- `hold`: リポジトリ内に、`rejects` を書けない law（評価器のない種類を含む）が1件以上あり、`rule` に戻すと traceability や import の参照が壊れる。この場合は件数と理由を記録し、既定は変えない。
- `reject`: 対照のどれかが変わり、この計画の範囲で直せない。
- 例を消した版の検出は、人工的な操作の検出で、実際の誤りの発見には数えない。

## 範囲外

- `rejects` の最低件数（たとえば2件以上）の強制。例を1件だけ残して消した場合は検出しない。この限界は記録に書く。
- manifest の `laws.required` のような、プロジェクト単位の設定。
- CI（`.github/workflows`）に `law-check` を足すこと。今の CI の `just spec-check` は law を評価しない。CI に足すかは別に判断する。
- `witness`（非空虚性）、law 単位の `reviewed` と `stale`、`owns` と gap 分析、lasso の例。
