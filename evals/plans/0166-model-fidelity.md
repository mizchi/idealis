# 0166: 既存の TLA+ / Quint モデルをそのまま書けるようにする

外部の TLA+ モデル 24 本（cfg 60）と Quint 2 本を `.ideal` に書き直したところ、idealis の制限のためにモデルの形を変えた箇所が残った（2026-12-10）。方針（ユーザーの判断、2026-12-10）: idealis の制限でモデルを曲げない。あるべきモデルを書けるように idealis を直す。

整数の範囲は 0165 で扱った。残りを次の 4 つの PR に分ける。

## 決めた構文（ユーザーの判断、2026-12-10）

1. 複数の検査構成: `config` ブロック。構成ごとに `rel` の値、`scope`、性質ごとの期待判定を並べる。性質は一度だけ書く。
2. 集合の上の和: `sum(x: S | e)`。`select(x: S | p)` と同じ束縛の形。束縛ごとに `e` を足すので、同じ値の重複も数える。
3. `<>[]P`: `eventually always 名前 { P }`。
4. 複数の操作の公平性: `weak (a | b)`、`strong (a | b)`。括弧内のどれかが有効であり続ける（strong なら繰り返し有効になる）なら、どれかが起きる。TLA+ の `WF_vars(A \/ B)`。

## PR 1: 構文を変えない修正

再現（2026-12-10、idealis-check 059904a91）:

- 値（variant・record）を `set` に入れられない: `var items: set Key`（`variant Key = ImpKey | Imp(Nat)`）が `Type: items: a relation to Key holds one or lone value, not a set`。
- 別ファイルから取り込んだ record をリテラルで作れない: `import { Event } from "./types.ideal"` の後の `Event { op: 1, who: 0 }` が `Syntax: expected a name, got "{"`。
- 原子ごとに固定した `rel` が遅い: `rel seq: Run -> one Nat` と `fact { R1.seq = 1, R2.seq = 2, R3.seq = 3 }`（`scope Int = 0..12`）が 60 秒で終わらない。全部分集合を列挙してから `fact` で絞るため。`init` の同じ形も同様。
- enum の構成子名が型をまたいで衝突する: `enum Parent = Waiting | Done` と `enum Child = Running | Done` が `Type: duplicate name Done`。

## PR 2: `sum(x: S | e)`

## PR 3: `eventually always` と `weak (a | b)` / `strong (a | b)`

## PR 4: `config`

## 受け入れ条件（全 PR 共通）

- 先に失敗するテストを書き、失敗を見てから直す。
- 参照評価器と explicit（TLA+ への変換）の両方が新しい構文に答える。対応できない検査器は、理由を書いた `unsupported` を返す。合格に数えない。
- IR（JSON）が新しい構文を保ち、往復して同じ判定になる。
- 既存のモデルの判定が変わらない。`evals/experiments/ideal-rewrite/verdicts.py record` と `compare` を 0164 の基準（`evals/runs/0164-ideal-rewrite-baseline/verdicts.json`）に当て、不一致は 0 件。
- 資料: `crates/idealis-model/CHEATSHEET.md`、`crates/idealis-model/grammar-decisions.md`（構文の判断と検証結果）、該当する `crates/*/SUPPORT.md`。
