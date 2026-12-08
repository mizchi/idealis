# 0164: idealis 言語を仕上げ、既存のモデルを書き直し、その意味を測る

ユーザーの指示（2026-12-08）で、`.ideal` の未決の構文を決めて実装し、既存のモデルを新しい構文で書き直す。書き直しに意味があるかを、判定の同値性、記述量と読みやすさ、バグの検出力、書き手の成功率で確かめる。

## 決めた構文（ユーザーの判断、2026-12-08）

1. 末尾の区切り: `,` で区切るすべてのリスト（レコードの値、列、`scope`、引数）で末尾の `,` を許す。`enum`・`variant` は先頭と末尾の `|` を許す。
2. 複数の束縛: `all x: A, y: B | p` と `all x, y: T | p` を許す（`some`・`select` も同じ）。構文解析で入れ子の量化に展開し、IR と検査器は変えない。
3. モデル内の期待判定: `invariant X expect violated { … }`、`reachable Y expect unreachable { … }` のように書く。既定は `invariant`・`transition`・時相の性質が `holds`、`reachable` が `reachable`。仕様の `claim` と食い違えば、宣言の位置でエラーにする。検査の結果が期待と違えば終了コード1。
4. 部品の構成: [worker-microblog の構文案](../../examples/model-patterns/worker-microblog/composition.md)を採る。`export`、`import { X } from "./f.ideal"`、`export model X { port read a: T … }`、`instance q = X`、`connect a.x <- b.y`、名前空間つきの参照 `queue.acked`。`.project.json` と `.component.json` は旧形式として読み込みを残す。
5. `rule` の構文: [言語の設計](../../docs/language-architecture.md)の「業務ルールと検査式を並べる案」を確定する。`rule` の中に `invariant` などを直接書き、`claim` と同じ検査式・期待判定・反例になることと、`spec-index` が定義と参照を両方向に解決することを実例で示してから確定とする。

## 段階

各段階を TDD で実装し、段階ごとにコミットする。既存のテストと既存のモデルの判定は、どの段階でも変わってはならない（旧構文はすべて引き続き受理する）。

- S0: 書き直しの前に、現在の検査器で対象モデルすべての判定を記録する（基準）。
- S1: 末尾の区切りと複数の束縛。`explain` の該当コード（`trailing-separator`、`quantifier-binders`）は、新しい構文では出なくなることをテストで確かめる。
- S2: モデル内の `expect`。
- S3: 構成の構文。既存の12個の `.project.json` を新しい構文で書き、同じ結合モデル（`generate ir` の一致）と判定を得る。
- S4: `rule` の構文。
- S5: 既存のモデルの書き直し。
- S6: 測定。

## 対象

- `examples/model-patterns/`（`.ideal` 188、構成 12）
- `spec/models/*.model`（7）と `spec/toolchain.ideal`
- `fixtures/**/*.model` のうち、テストが旧拡張子そのものを検査していないもの（旧形式の読み込みの回帰テストは原本のまま残す）
- `evals/experiments/ideal-clarity` の課題の参照解と quiz（過去の run の原本は変えない。新しい構文の版を別に置く）
- TLA+・Alloy の既存モデル: `fixtures/die-hard`、`fixtures/tcommit`、`fixtures/channel` と、`crates/ralloy/tests/alloy/upstream.ratchet.json` に載る Alloy upstream のモデルのうち `.ideal` で書けるもの。原本は編集せず、`.ideal` 版を `evals/experiments/ideal-rewrite/` に置く。
- 対象外: `evals/experiments/ideal-diagnostics` の誤りの見本（構文の誤りそのものが目的）、過去の `evals/runs`、vendor の原本。

## 測定（結果を見る前に固定）

1. 判定の同値性（必須）: 書き直しの前後で、各モデルの各問いの判定（`--checker all` の各検査器の verdict、`unsupported` を含む）が一致する。性質の名前は変えない。不一致は1件でもあれば、書き直しの誤りとして直すか、意味の違いとして理由を記録する。TLA+・Alloy の書き直しは、保存済みの TLC・Alloy の結果と比べ、書けなかった性質は `unsupported` として数え、合格に数えない。
2. 記述量: 空行とコメントを除いた行数、字句数、回避策の数（入れ子の量化、JSON の構成ファイル、期待判定をコメントで書いた箇所）を前後で数える。
3. 読みやすさ: 書き直し前後の同じモデルの組から 12 問の読解問題を作り、新しい代理読み手（A・B・C）を前後に分けて解かせる（0112 の方式）。真の答えは検査器で決める。
4. バグの検出力: `.ideal` のソースに対する変異の生成器を作る（guard の条件の削除、比較の向きの反転、`+` と `-` の入れ替え、`update` の代入の削除、多重度の変更）。前後のモデルに同じ種類・同じ位置の変異を入れ、検出（いずれかの問いの判定が元と変わる、または `expect` との不一致で終了コード1）の数を比べる。等価な変異は判定がどの問いでも変わらないものとして別に数える。加えて、新しいモデルでは `idealis-check M` の終了コードだけで検出できた数を記録する。
5. 書き手の成功率: 新しい構文を使う課題 `writing5`（複数の束縛、期待判定、構成の構文を含む3課題）を作り、新しい資料の読み手3人と、旧構文の資料の読み手3人に書かせ、`grade_writing.py` で採点する。あわせて `writing4` を新しい資料の読み手に書かせ、0162 から下がらないことを確かめる。

## 判定

- `adopt`（新しい構文を正とし、資料と例を新しい構文にする）: 1 がすべて一致し、2 の行数が増えず、4 の検出数が下がらず、かつ 3 または 5 で新しい方が旧より高い（3 は正答数の合計が 2 以上、5 は合計点が 5% 以上）。
- `hold`: 1・2・4 は満たすが、3 と 5 で差がない。構文は残し、資料の切り替えは保留する。
- `reject`: 1 で説明のつかない不一致がある、または 4 の検出数が下がる。
- 代理読み手の結果で、人の読みやすさは測らない。

## 記録

- 基準の判定: `evals/runs/0164-ideal-rewrite-baseline/`
- 測定: `evals/runs/0164-ideal-rewrite-<測定>/`
- 結果: `evals/iterations/0164-ideal-language-completion.md`
- 構文の判断: `crates/idealis-model/grammar-decisions.md`
