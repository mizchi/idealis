# 0139: native の `idealis-core` binary の global allocator を mimalloc にする

[#169](https://github.com/mizchi/idealis/issues/169)の計画。基準は 1adea0b12（origin/main）。

native の release build で、system malloc の確保と解放が評価器の自己時間の 2〜3 割を占める。評価器は呼び出しの frame、引数、`Vec`、hash-cons の cell を小さく頻繁に確保・解放するため。手元のモデルで、`idealis-core` の global allocator だけを mimalloc に替えた試作が、状態数・生成数・work を変えずに時間を 3〜14% 減らした。この iteration は allocator だけを替える。評価器・IR・wire・応答は変えない。

#163（呼び出しごとの確保を減らす）とは独立で、併用できる。

## 変えるもの

| 場所                                            | 変更                                                                                                                                |
| ----------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `crates/idealis-core/Cargo.toml`                | `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]` に `mimalloc = { version = "=0.1.52", default-features = false }` を足す |
| `crates/idealis-core/src/main.rs`               | `#[global_allocator] static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;` を足す                                             |
| `crates/idealis-core/Cargo.lock`                | 依存の追加に伴う更新だけ                                                                                                            |
| `crates/idealis-core/tests/global_allocator.rs` | 新しいテスト（下の「証拠」）                                                                                                        |

### 指定する場所

- `main.rs` だけ。`#[global_allocator]` は binary crate が 1 つだけ持てて、library と、library に依存する crate（`idealis-check`・`idealis-model`・`idealis-spec`・`rquint`・`idealis-connect`・`shared-oracle-rust`）の allocator には届かない。lib の `src/lib.rs` と他の crate は変えない。
- Wasm は対象外。`wasm32-unknown-unknown` の build は `--lib` で、`main.rs` を含まない。ただし dependency は crate 単位なので、無条件に足すと Wasm の build も mimalloc の C の build（`cc`）を要求する。target 条件つきの dependency にして、Wasm の依存の木に入れない。native の lib（`cdylib` / `rlib`）の build には mimalloc が入るが、`main.rs` から参照されない限り link されない。
- `idealis-core` の `include` は変えない（`src/**` に `main.rs` が含まれる）。

### 版

- `mimalloc` は `=0.1.52`。crates.io の最新の stable で、2026-05-22 に公開され、plan の日（2026-12-01）まで約 6 か月。試作もこの版。
- Cargo.toml は `=` で固定し、`libmimalloc-sys 0.1.49`・`cc 1.11.2`・`find-msvc-tools 0.1.15`・`shlex` は `Cargo.lock` が固定する（`--locked` の build だけを使う）。
- `default-features = false`。default は空で、`secure`（守りの確保で遅くなる）・`override`・`extended` などは使わない。
- 試作では、同梱の C の mimalloc は v3 系の `v3.3.2` と表示された。同梱の版は `libmimalloc-sys` の版で決まるので、Cargo.lock で固定される。

### license と build の要件

- `mimalloc`・`libmimalloc-sys`・C の mimalloc は MIT。`cc` は MIT OR Apache-2.0。`idealis-core` は MIT で、互換。
- build に C の compiler が要る（`cc` crate が `libmimalloc-sys` の build script で C を build する）。macOS の Xcode command line tools と、Linux の `ubuntu-latest` の runner の既定の `cc` で足りる。追加の install は要らない。C の compiler がない環境の `cargo build` は失敗する。この要件は `crates/idealis-core/README.md` の build の節に 1 行で足す。
- 公開済みの crate（`idealis-core 0.0.1`）の `include` に `Cargo.lock` があり、publish は別途扱う。この iteration では publish しない。

## 変えないもの

- 値・状態・生成・work・応答の JSON。allocator は、確保の成否（OOM）以外は結果に影響しない。
- Wasm の build と、その依存の木（`cargo tree --target wasm32-unknown-unknown` に mimalloc が出ない）。
- library としての利用（他の crate の allocator）。
- rtlc の bench（`crates/rtlc/src/benchmarks.rs`）。この bench の binary は `idealis-core` の binary ではなく、allocator は system のまま。

## 証拠

### Red → Green

`crates/idealis-core/tests/global_allocator.rs`。binary の実際の入口を使う。`env!("CARGO_BIN_EXE_idealis-core")` を子 process で起動し、標準入力を空にして終了させる。

- mimalloc は環境変数 `MIMALLOC_VERBOSE=1` で、process の起動時に `mimalloc: process init: ...` と版を標準エラーへ出す。system malloc の binary は何も出さない。
- テスト 1 `native_binary_runs_on_mimalloc`: `MIMALLOC_VERBOSE=1` で、標準エラーに `mimalloc` を含み、標準出力は空で、終了コード 0。
- テスト 2 `native_binary_is_silent_without_the_allocator_switch`（対照）: `MIMALLOC_*` を子の環境から外して起動し、標準エラーが空で、終了コード 0。テスト 1 の信号が環境変数から来て、binary が常に何かを出しているのではないことを示す。

基準では、テスト 1 が「標準エラーに `mimalloc` がない」で失敗し（Red）、テスト 2 は通る。変更後は両方通る（Green）。構文・panic・起動の失敗は Red に数えない。

この検査は allocator を `main.rs` に置いたことを示す。`main.rs` 以外（lib・他の crate）に影響しないことは、依存の木の検査（下）で示す。

### 時間

- 中立の再現入力: `evals/experiments/temporary-allocations/` の `tuple_sets` と `tagged_union`（plan 0137 の入力。`time-0137.py` を引数だけ変えて再利用する）を、release の `idealis-core`（基準の木の binary と変更後の binary）に JSONL の `check-tla`（IR v2、maxWork 2^53 − 1、1 worker）で流す。before / after の順を 1 回ごとに入れ替え、各 3 回。user CPU を記録し、状態・生成・work・status が同じことを確かめる。
- 判定: allocator は work を変えないので、work・状態・生成・status が 1 つでも違えば失敗。時間は、3 回の中央値の比で記録する。中立の入力で、10% を超える後退があれば止めて調べる。改善は予測せず、結果をそのまま記録する。時間は host の load に揺れるので、load を record に書く。
- 手元のモデルの数値（#169 の表）は、この repository に持ち込まず、「手元のモデル」として参照するだけ。

### Criterion

- `crates/rtlc/src/bench-fixtures.json` の kernel のセルを、plan 0121・0137 と同じ手順（20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before、`oracle-tuning/kernel.js`）で 3 回測る。before と after の bench の binary を別々に凍結する。
- この変更は rtlc の bench の binary の allocator を替えない。したがってこの測定は、allocator の効果を測るものではなく、rtlc に副作用がないことを確かめる対照。after / before が 1 の周りの揺れに収まることを期待する。
- 規則: 既存のセルは 10% を超える後退を許さない（3 回のうち 2 回で超えたら後退と数える）。許さない後退が出た場合は、rtlc の source が変わっていないこと（`git diff --stat` が `crates/rtlc` を含まない）を示して、load による揺れとして記録し、再測定する。
- allocator の効果は、上の `idealis-core` の binary の測定が担う。

### 依存の木と Wasm

- `cargo tree --locked --manifest-path crates/idealis-core/Cargo.toml --target wasm32-unknown-unknown -e normal` に `mimalloc` と `cc` が出ない。native では出る。
- `just wasm-test`（Wasm の build・契約テスト・Vitest の wasm project）が通る。

### 他の crate

- `idealis-core` に依存する crate（上の 6 つ）は、`Cargo.lock` が変わらず、build と test が影響を受けないこと。`just rtlc-test`・`compiler-test`・`portable-test` が通ることで確かめる。

## 検査

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`（`idealis-core`）、`just rtlc-test`、`compiler-test`、`portable-test`、`safety-test`、`wasm-test`、`check`、`support-check`、`evaluate`、`replay-evaluation`。実験の記録は run の ID を新しくして残し、上書きしない。

## 計画の変更

この計画の条件を変えるときは、末尾に日付つきの節を追記する。上の本文は編集しない。

## 追記 2026-12-01: 実装での変更

- `idealis-core` に依存する crate（`idealis-check`・`idealis-connect`・`idealis-model`・`idealis-spec`・`rquint`・`evals/experiments/shared-oracle-rust`）の `Cargo.lock` も、`--locked` の build のために更新する。変わるのは `cc`・`find-msvc-tools`・`libmimalloc-sys`・`mimalloc`・`shlex` の追加だけで、既存の版は変わらない。「他の crate の `Cargo.lock` が変わらない」は誤りだった。これらの crate の native の build にも mimalloc の C の build が入る。
- `main.rs` の `#[global_allocator]` に `#[cfg(not(target_arch = "wasm32"))]` を付ける。dependency が target 条件つきなので、wasm32 の bin の build でも参照が残らない。
- Criterion は rtlc の source を変えないので、before と after の bench の binary は同じ。同じ binary を両側に置く A/A の対照にし、`bench-fixtures.json` の 14 関数だけを測る（0137 の 36 関数の追加入力は使わない）。
- 中立の再現入力に、`tuple_sets`・`tagged_union` に加えて、手元の中立の生成入力 4 件（CASE 30 arm、表の lookup、定数の参照 2 件）を同じ手順で測る。この 4 件の入力は repository にない。
