# 0139 native の `idealis-core` binary の global allocator を mimalloc にする

[#169](https://github.com/mizchi/idealis/issues/169)を、[plan](../plans/0139-mimalloc-allocator.md)に従って 1adea0b12（origin/main）の上で変えた。変えたのは `crates/idealis-core` の `Cargo.toml`・`src/main.rs`・README・テストと、依存する crate の `Cargo.lock` だけ。評価器・IR・wire・応答・Wasm は変えていない。

## 変えたもの

- `Cargo.toml`: `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]` に `mimalloc = { version = "=0.1.52", default-features = false }`。`libmimalloc-sys 0.1.49`・`cc 1.11.2`・`find-msvc-tools 0.1.15`・`shlex 2.0.1` は `Cargo.lock` が固定する。license は MIT（`cc` は MIT OR Apache-2.0）。build に C の compiler が要る。
- `src/main.rs`: `#[cfg(not(target_arch = "wasm32"))] #[global_allocator] static ALLOCATOR: mimalloc::MiMalloc`。binary だけ。library と、依存する他の crate の allocator は変わらない。
- `idealis-core` に依存する 6 つの `Cargo.lock`（`idealis-check`・`idealis-connect`・`idealis-model`・`idealis-spec`・`rquint`・`evals/experiments/shared-oracle-rust`）に、上の 5 crate の追加だけを反映した（plan の追記）。
- `README.md` に、mimalloc と C の compiler の要件を足した。

## 証拠

- Red → Green: `crates/idealis-core/tests/global_allocator.rs`。binary を起動し、`MIMALLOC_VERBOSE=1` で標準エラーに `mimalloc` が出ることを調べる（`native_binary_runs_on_mimalloc`）。対照の `native_binary_is_silent_without_the_allocator_switch` は環境変数なしで標準エラーが空であること。基準では前者が「標準エラーが空」で失敗し、後者は通った。変更後は両方通った。
- 時間（`idealis-core` の binary、before / after の交互、各 3 回、user CPU の中央値の比）:
  - [0139-time](../runs/0139-time/README.md)（repository の入力）: `tuple_sets` 0.98、`tagged_union` 1.06。揺れの幅（load 6〜10）に収まり、分離できなかった。
  - [0139-neutral](../runs/0139-neutral/README.md)（生成した中立の入力 4 件）: 0.96、0.76、0.86、0.84。
  - 状態・生成・work・status は、30 回すべてで before と after が同じ。手元のモデルの結果（#169 の表）は、この repository に持ち込んでいない。
- Criterion（[0139-kernel](../runs/0139-kernel/README.md)）: rtlc を変えないので A/A の対照。14 関数 × 3 回が 0.768〜1.124。3 回のうち 2 回で 10% を超えるセルはなかった。
- Wasm: `just wasm-test` が通った。`cargo tree --target wasm32-unknown-unknown` に `mimalloc` が出ず、native の tree には出る。
- 検査: `cargo fmt --check`・`cargo clippy --all-targets --locked -D warnings`（`idealis-core`）、`just rtlc-test`・`compiler-test`・`portable-test`・`safety-test`・`wasm-test`・`check`・`support-check`・`evaluate`・`replay-evaluation` の終了コードは最終の commit で全て 0。

## 読み取り

- 効果は入力で大きく違う。呼び出しと frame の確保が多い入力（`table` 0.76、`const_op` 0.86）で大きく、確保が自己時間の小さな割合の入力（`tuple_sets`・`tagged_union`）では揺れに埋もれる。
- 0.76 のような値は 1 host・3 回の中央値で、load の下で測った。大きさは参考にし、方向（後退がないこと）を採る。
