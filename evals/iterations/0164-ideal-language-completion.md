# 0164: idealis 言語を仕上げ、既存のモデルを書き直し、その意味を測る

計画: [0164](../plans/0164-ideal-language-completion.md)。S1〜S4 は実装済み（構文、期待判定、構成、`rule`）。ここには S5 以降の結果を追記する。

## S5: 構成の書き直し（2026-12-09）

examples の12の `X.project.json` に、同じ構成を `.ideal` で書いた `X.project.ideal` を置いた。部品の `X.component.json` は `X.component.ideal`（`export model`）に、`path` と名前空間で読んでいた worker-microblog の6断片は部品のファイルに書いた。旧形式の JSON は残す（切り替えは S6 の判定による）。

- 断片を並べるだけの7つ（browser、fifo、object-store、worker-locks の2つ、offline-merge/handoff の2つ）は、名前を挙げない `import` だけで書けた。
- 部品を使う5つ（library-membership の2つ、two-stores の2つ、worker-microblog）は `export model`・`port`・`instance`・`connect` と、`guarantee`・`assume`・`exercise`、`dictionary`、`specification`、`localization` で書けた。

### 判定の同値性（測定1）

- `verdicts.py record` で計画の対象全体を `--checker all` で記録した: [記録](../runs/0164-ideal-rewrite-compositions/)（314件、うち判定なし69件）。
- 基準と照合: `verdicts.py compare baseline compositions --map X.project.json=X.project.ideal …` は **287件、差分0**。12の構成は書き直した版で比べた。
- 判定なしの増分13件は、新しい部品のファイル10件と、基準の後に足した S3 の fixture の部品3件で、どれも単独のモデルではない。`crash-recovery/receipt-frontier.ideal` は基準と同じく600秒で打ち切り。
- 回帰試験 [`rewritten_compositions.rs`](../../crates/idealis-check/tests/rewritten_compositions.rs) は12の組で、通常の検査・IR・公開 API の TypeScript・契約・辞書・翻訳・capabilities の出力と終了コードの一致を固定する（契約の `source` は部品のファイルを指すので比較から外し、別に確かめる）。

### 書き直しで見つけたこと

- 検査器のバグ: 構成の `dictionary`・`specification` を構成のディレクトリと二重に連結していた。構成のディレクトリの外から相対パスで実行すると読み込めない（S3 の試験は絶対パスだったため見逃した）。修正し、上の回帰試験で固定した。
- 構文の不足: `library-membership` の `BorrowRequiresActive` と `worker-locks` の `Deadlocked` は、二つの構成が共有する断片の性質で、構成ごとに期待判定が違う（notification と ordered では意図した反例）。構成の側から取り込んだ性質の `expect` を言い直す書き方がないため、`model_gate.rs` に終了コード1として理由付きで記録した。JSON の構成でも同じで、これまではゲートの対象外だった。

### 残り

- S5 のうち構成以外（入れ子の量化1か所、`spec/models`、fixtures、`ideal-clarity` の新しい版、TLA+・Alloy の `.ideal` 版）。
- S6 の測定。
