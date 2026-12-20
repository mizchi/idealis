# Idealis 言語の設計

`.ideal` は、ドメインで考える望ましい振る舞いを記述するソースファイル。名前にはプラトンのイデアのニュアンスがある。用語、状態、操作、守るべき性質をつなぎ、形式検査と実装照合で同じドメインの名前を使えるようにする。

## モデルと検査の境界

| 責務       | 所有するもの                                               | 現在の置き場                                                   |
| ---------- | ---------------------------------------------------------- | -------------------------------------------------------------- |
| 構文       | `.ideal` の表記、構文木、ソース位置                        | `idealis-syntax`                                               |
| モデル     | 名前解決、型検査、検査済みの宣言・式・性質                 | `idealis-syntax` の `Model` と `CheckedModel`                  |
| 意味論     | 初期状態、操作の有効性、同時更新、スコープ逸脱             | `idealis_semantics::reference`                                 |
| 仕様の対応 | ユビキタス言語、自然言語の規則、モデルの性質と実装への参照 | `idealis-spec`。文書入力は .ideal または Pkl の JSON 出力      |
| 検査と照合 | 検査器の選択、予算、判定、反例、実装観測と ITF             | `idealis-check`、各検査器、`idealis-core` のポータブル実行 API |

今回の分離では `idealis-syntax` を `idealis-semantics` が参照する。型生成と Alloy・TLA+ への変換は `idealis-model` に置き、構文と参照評価器の型を同 crate からも利用できるようにする。`idealis-core` はポータブルな実行 API を持つ。今の `FiniteModel` は、状態と遷移を列挙した実行・再生用の形式。型検査済みの宣言モデルから生成できる形として位置づける。規則と用語は安定した ID で参照し、形式的な性質、検査結果、実装上の観測をたどれるようにする。自然言語の規則と形式モデルの対応は `.ideal` の `specification` に書く。

意味論は操作をしたとき何が起こるかを決める。探索予算、検査器の対応範囲、反例を発見したかは検査結果に記録する。各バックエンドは検査済みモデルを受け取り、結果と証拠は元のモデルで照合できるようにする。[核の意味論](kernel-semantics.md) · [検査器の契約](backend-contract.md)

## 一つのモデルから検査を組み合わせる

`.ideal` には、業務用語と状態・操作・性質を一度ずつ書く。図書館なら `LoanIsRecorded` がすべての到達状態についての性質、`RenCanBorrow` が到達経路の存在を問う性質になる。これらの名前を、自然言語の規則とのリンクや検査結果で共通に使う。[図書館モデル](ideal-tutorial.md)

有限スコープは、たとえば「蔵書1冊、名前付き会員2人」という一回のモデル化の前提になる。SAT に何回の遷移まで探させるか、探索にどれだけ予算を使うかは実行時に指定する。現行の `scope Copy = 1` はモデルに残し、SAT のトレース長には `--sat-steps` を使う。蔵書数を変えれば問いの対象が変わり、トレース長を変えれば同じ問いに対して得られる証拠が変わる。

`claim` にはモデルの性質名と期待する判定を書く。複数の規則は `idealis-check spec-check` でまとめて検査できる。次の表は図書館の性質に必要な証拠を示す。

| 性質             | 期待       | 合格に必要な証拠                                                 |
| ---------------- | ---------- | ---------------------------------------------------------------- |
| `LoanIsRecorded` | 成立する   | 指定スコープ内で全到達状態を検査し、違反がない                   |
| `RenCanBorrow`   | 到達できる | 指定スコープ内の初期状態から、条件を満たす状態への経路が得られる |

成立や到達不能の合格には完全な検査が要る。到達や違反は有界探索で得た経路でも示せる。経路を証拠として保存するときは元のモデルで再生し、経路が出力されない実行の判定とは区別する。初期状態なし、対応外、予算切れはそれぞれの理由を残す。検査器の判定を直接突き合わせるときは、モデルの版、性質、有限スコープ、初期条件や公平性などの仮定をそろえる。その上で、有界で未発見という結果と、より長い経路での発見は両立する。

蔵書1冊の実測では、SAT を初期状態だけの1状態に制限すると `RenCanBorrow` は有界の `unreachable`、2状態にすると `reachable` になった。参照評価器・明示検査・rprob は1操作での到達を報告し、参照の経路は Ren が `Copy0` を借りる1操作だった。`LoanIsRecorded` は SAT の2状態で有界の `holds`、参照評価器では完全な `holds` だった。同じ `--expect holds` の終了コードはそれぞれ3と0だった。

同じソースから生成した TLA+ では、TLC 2.19 が `LoanIsRecorded` の正常版で4状態を検査し、貸出履歴の更新を外した対照では最初の貸出で違反を返した。参照・明示・SAT・rprob もその対照を検出した。`RenCanBorrow` の生成物は条件の否定を不変条件にするため、TLC の違反が到達の証拠になる。この判定の読み替えは TLA+ 変換側が負い、業務側では `reachable` のまま書ける。[生成器の実行例](../crates/idealis-model/examples/emit.rs) · [期待判定の CLI 契約](../crates/idealis-check/README.md#check-an-expected-verdict-in-ci)

## モデルを接続して検査する

構成モデルは `.ideal` の `import`・`instance`・`connect` で部品と共有状態へのポート接続を指定する。部品は名前空間ごとに内部状態を持つ。同じ部品を複数回使う場合も、インスタンスごとに状態と接続を分ける。部品の型、ポートのアクセス権、共有状態の所有権を検査し、外部に公開する操作は `export behavior` で示す。[モデルの接続例](../examples/model-patterns/worker-microblog/model.project.ideal)

仕様では `import { #id } from "./source.ideal"` で名前を取り込む。ルールの所属は境界コンテキストで表し、`claim` はその性質を確かめるモデルを参照する。境界間の性質は `integration` に書き、ルートの `facade` が指す構成モデルで検査する。モデル側の `belongs_to` と仕様側の所属が食い違えば、宣言位置を報告する。[仕様と検査の実例](../examples/model-patterns/worker-microblog/public.spec.ideal) · [仕様の書式](specification.md)

貸出部品を会員管理へ直接つなぐと `BorrowRequiresActive` が成立する。通知経由の接続では、会員を停止した直後に通知が届く前に貸し出す2手の反例が出る。同じ性質を接続ごとに調べることで、部品をまたぐ前提を確認できる。[貸出と会員管理の照合](../examples/model-patterns/library-membership/README.md#同じ業務ルールを二つの接続で検査する)

## 業務ルールと検査式を並べる

同じモデルに属する業務ルールと検査式は、モデルの `.ideal` に並べて書ける（0164）。`rule` の中に `invariant` などの性質を直接書き、業務文は `text`、用語は `terms`、境界コンテキストは `context` に置く。中の性質はモデルの検査としてそのまま動き、規則の側からはそのモデルへの `claim` として扱う。複数モデルで共有する規則は仕様の `claim`、境界をまたぐ規則は `integration` で検査対象を指定する。

```ideal
rule #microblog.ack-after-write {
  text = {
    en: "Every acknowledged post has been applied to the timeline.",
    ja: "ACK 済みの投稿はすべてタイムラインに反映済みである。",
  }
  terms = [#ack, #applied]

  invariant #AckAfterWrite {
    acked in applied
  }
}
```

確定の条件は、仕様に `claim` で書いた同じ規則と `spec-check`・`traceability` の出力（判定・期待判定・反例）と終了コードが一致すること、`spec-index` で規則から検査と用語へ、検査から規則へ引けることで、どちらも試験で固定した。 [試験](../crates/idealis-check/tests/model_rules.rs) · [仕様の書式](specification.md#自然言語の規則を検査に結ぶ)

## 再利用できる実装

Idealis が接続層を通して外部形式やエンジンを利用する。TLA+ のパーサー、コンパイラー、探索器や Alloy・SMT-LIB の実装は、Idealis 固有の用語や `.ideal` への依存を持たずに単独で使えるようにする。

| 名前                                               | 位置づけ                                 |
| -------------------------------------------------- | ---------------------------------------- |
| `rtla`・`rtla-compiler`・`rtlc`・`ralloy`・`rusmt` | 他の形式に対応する再利用可能な Rust 実装 |
| `idealis-spec`                                     | Idealis の用語、規則、性質、実装の対応   |
| `rprob`                                            | ProB に着想を得た Idealis 向け探索器     |
| `rquint`                                           | Quint IR から TLA+ への変換器            |
| `idealis-check`                                    | Idealis の検査・照合 CLI                 |

## 移行

- 変換と型生成の crate は `idealis-model`、検査・照合の crate とコマンドは `idealis-check`。Rust から参照する場合の名前は `idealis_model` と `idealis_check`。
- ソースは `.ideal` だけを使う。単独ファイルと、`.ideal` の構成が `import` するファイルを読む。旧拡張子の `.model` と、JSON の構成（`.project.json`・`.rmodel.json`・`.component.json`）は誤りにする。
- 仕様リンクのクレートは `idealis-spec`。Pkl の入力形式、規則 ID、既存の照合リビジョンのハッシュ方式は引き続き利用できる。
- TLA+ ソースの読み込みとバンドルのコンパイルは `rtla-compiler` が担当する。既存の `idealis_core::compile_tla` と Wasm リクエストは、その API を呼ぶ入口として使える。
- `idealis-check` はソースと JSON IR の両方を `idealis-syntax` が所有する `CheckedModel` に通す。`idealis_model::CheckedModel` は同じ型の再公開。`rprob` と `idealis-spec` のライブラリは新しい両 crate を直接使う。
- crate の分離を先に行い、既存の評価規則を精査する作業は次の段階とする。分離の検証では IR、生成物、判定と反例を照合する。
