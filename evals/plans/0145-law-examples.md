# 0145: 仕様に `law` を置き、自然文と式の対応を例で検査する

`specification` の `rule` は自然文と claim の名前を結ぶが、文と式が同じ意味かは検査しない。0120 の節レビューは人が版を記録するだけで、式が文より弱くても強くても通る。claim の期待判定（`holds` など）は式が文より強すぎる場合を捕まえうるが、弱すぎる式（極端には `true`）は常に `holds` で通る。

TanStack Oracles の law（statement / authority / limits）と calibration、AUnit（Sullivan, Wang, Khurshid, ICST 2018）の「式が受理・拒否すべき valuation を手で与える」方式を合わせ、仕様に `law` を新設する。人が判定するのは式ではなく、具体的な状態が規則に反するかどうかである。調査の経緯は会話記録のみで、文献の一覧は採用時に `docs/` へ移す。

## 変更

### 文法

`specification` の中に `law` を置けるようにする。`rule` は変えずに残す。

```ideal
law #MICROBLOG-ACK-AFTER-WRITE {
  context = #delivery-confirmation
  text = { en: "...", ja: "タイムラインへの反映処理を済ませてから配信を ACK する。" }
  authority = { source: "docs/adr/0012-ack-after-write.md", decided = { by: "mizchi", on: 2026-11-02 } }
  assumes = { ja: "D1 への書き込みは成功するか例外になる。" }
  limits = { ja: "Queue の可視性タイムアウト切れによる二重配送は扱わない。" }
  terms = [#delivery, #timeline]
  claim #AckAfterWrite holds
  rejects "反映前の ACK" { state { acked = Post0, applied = none } }
  admits "反映後の ACK" { state { acked = Post0, applied = Post0 } }
}
```

- `text` と `authority` と `limits` は必須。`assumes` と `terms` は任意。
- `claim` か `unformalized` のどちらか一つが必須。`claim` は1件に限る（帰属を一意にするため）。
- `rejects` / `admits` は名前付きで0件以上。本体は claim の性質の種類で決まる。
  - `invariant`: `state { var = expr, ... }`
  - `transition ... on B`: `step B(arg = atom, ...) { before { ... } after { ... } }`
  - それ以外（`reachable`、`leads_to`、`eventually`）: この計画では `unsupported`。lasso の例は後の計画に回す。
- 原子は `witness` の出力と同じ `Post0` 形式。値式は `none`、原子、`->`、`+` に限る。
- `law` の ID は `rule` / `clause` と同じ名前空間で重複を拒否する。`spec-index` と `traceability` は `law` を `rule` と同じく引く。

### セマンティクス

- 例はモデルの遷移を通さず、claim の式だけを例の状態に当てて評価する。
- 状態は部分指定。claim の式が読む変数（transition では `before` / `after` と束縛引数を含む）だけを指定する。読む変数の欠落は `invalid`、読まない変数の指定は警告。
- 例ごとの結果:
  - `matched`: `rejects` で式が偽、`admits` で式が真。
  - `mismatch`: その逆。
  - `invalid`: 型・scope・多重度（`lone` / `one`）違反、未知の原子、読む変数の欠落、`step` の behavior 名が claim の `on` と異なる。
  - `unsupported`: 評価器のない性質の種類。
- 帰属の検査: `rejects` の例を同じモデルの invariant / transition 全部にも当てる。指名した claim が拒否しなければ、他の性質が拒否しても `mismatch (wrong-law)`。他の性質も拒否した場合は `coRejectedBy` に記録し、失敗にはしない。
- law の集約は `invalid > mismatch > unknown > unsupported > uncalibrated > established` の順で最初に当てはまるもの。`uncalibrated` は `rejects` が0件。合格は `established` だけで、manifest の `laws.required` に `rejects` があれば `uncalibrated` もエラーにする。
- 導出する limits: claim の検査結果に scope、steps、checker、fairness、`complete` / `bounded` を付けて出力する。statement だけを単独で表示しない。

### 置き場所

- 構文: `crates/idealis-syntax`（`Law` の構文木と parser）。
- 意味と評価: `crates/idealis-spec`（`Law`、例の評価、帰属、集約）。単一状態・状態対への式の評価は、既存の参照評価器に入口がなければ足す。最初の作業でこれを探索し、結果を iteration に記録する。
- CLI: `idealis-check law-check SPEC [--law ID] [--json]`。`spec-check` は `law` の集約結果を含める。
- 実験: `evals/experiments/law-examples/`（変異の生成と計測）。固定入力: `fixtures/law-examples/`。Rust のテストは各 crate の `tests/`。

## 対象（結果を見る前に固定）

- `examples/model-patterns/worker-microblog` の claim 5件を `law` に書き換える。`AckAfterWrite` と `IndexedPostsAreCommitted` は invariant、`AckMatchesDelivery`、`ReplayKeepsRows`、`ReadRespectsFollow` は transition。
- `docs/ideal-tutorial.md` の図書館モデルを固定入力に複製し、`LoanIsRecorded`（invariant）と `ReturnKeepsRecord`（transition）を `law` にする。
- 計7件。`reachable` と `leads_to` は対象外。

## 例の作成（結果を見る前に固定）

- 例は、claim の式を見ない書き手が作る。書き手は新規の subagent とし、渡すのは law の `text`、用語、モデルの `var` 宣言と behavior の引数、scope だけで、`invariant` / `transition` の本体は渡さない。
- law ごとに `rejects` 2件以上、`admits` 1件以上。書き手への指示文と出力は `evals/runs/0145-law-examples/authoring/` に保存する。
- 例を commit してから式の変異を生成する。変異を見た後に例を足したり直したりしない。足した場合は別の run として記録し、検出数に混ぜない。

## 正しさ（結果を見る前に固定）

- Red: 次のテストを先に書き、変更前に失敗することを確かめる。
  - `law` の parse と必須フィールドの欠落の拒否。
  - `AckAfterWrite` に `state { acked = Post0, applied = none }` の `rejects` が `matched`、`applied = Post0` の `admits` が `matched`。
  - 読む変数 `applied` を欠いた例が `invalid`。scope 外の `Post9` が `invalid`。
  - `IndexedPostsAreCommitted` だけが拒否する状態を `AckAfterWrite` の `rejects` に置くと `mismatch (wrong-law)`。
  - transition の `step` の behavior 名が `on` と異なると `invalid`。
- Green: 上記が通る。`just check`、`just wasm-test`、`just support-check`、`just idealis-check-test`、cargo fmt / clippy（`-D warnings`）が通る。
- 人工故障（どれもテストが検出する）:
  - 評価器が `rejects` と `admits` の期待を取り違える。
  - 帰属の検査を外し、どれかの性質が拒否すれば `matched` にする。
  - 部分指定の欠落を、空集合として補う。
  - `invalid` を `matched` に丸める。

## 計測（結果を見る前に固定）

### 式の変異

対象7件の claim の式に、次の演算子をすべての適用位置で決定的に適用する（MuAlloy の演算子を idealis の式に合わせて選んだ）。

| 演算子            | 内容                                                           |
| ----------------- | -------------------------------------------------------------- |
| `true`            | 式全体を `true` にする                                         |
| `drop-antecedent` | `A implies B` を `B` にする                                    |
| `in-eq`           | `in` を `=` に、`=` を `in` にする                             |
| `negate`          | 原子式 1つを `not` で包む                                      |
| `rel-swap`        | 関係名 1つを、同じ型の別の `var` に置き換える                  |
| `before-after`    | transition で `before(e)` を `after(e)` に、またはその逆にする |

- scope 内で同値の変異は分母から外す。判定は、式が読む変数の scope 内の全 valuation（transition は状態対と引数）で、元の式と真理値が一致するかの総当たり。総当たりが 1,000,000 valuation を超える law は `equivalence-unknown` として別に数える。

### 比べるもの

- A（現状）: claim の期待判定を参照評価器で取り直し、期待と違えば検出。
- B（提案）: A に、例の評価（`mismatch` か `invalid` を検出とする）を加える。
- 追加検出 = B が検出し A が検出しない、同値でない変異の数。law ごと、演算子ごとに記録する。

### 対照

- 元の式で、全例が `matched`、全 law が `established`。
- 全例の `rejects` と `admits` を入れ替えると、全例が `mismatch`。
- 例の原子を scope 外にした版は `invalid` で、合格にならない。

### 費用

- law あたりの例の行数と、書き手の所要時間（subagent の実行時間）。
- `law-check` の実行時間（7件の合計、5回の中央値）。

## 判定（結果を見る前に固定）

- `adopt`: 対照がすべて期待どおり、7件のうち3件以上で追加検出が1以上、`law-check` の合計が1秒以下。
- `hold`: 対照は通るが追加検出の条件を満たさない。文法と評価器は試作として残し、既定では使わない。
- `reject`: 対照のどれかが失敗し、この計画の範囲で直せない。
- 人工的な式の変異の検出を、実際の仕様の誤りの発見には数えない。書き手が式を見ていないことは指示文の保存で示すが、同じ系統のモデルが書いたことによる偏りは残る。人の書き手との比較は範囲外。

## 範囲外

- `witness`（非空虚性）、`law` 単位の `reviewed` と `stale`、`owns` と gap 分析。後の計画で扱う。
- lasso の例（`leads_to` / `eventually`）。
- `rule` の廃止や `law` への自動移行。
