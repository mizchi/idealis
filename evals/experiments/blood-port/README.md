# Blood 版と Rust 版・TLC の突き合わせ（plan 0185）

[`blood/`](../../../blood/README.md) の3つのプログラムを、`rusmt`・`rtla`・`idealis tlc`・TLC に突き合わせる。[plan](../../plans/0185-blood-port.md)・[記録](../../iterations/0185-blood-port.md)。

```sh
just blood-build
cd evals/experiments/blood-port
cargo build --release --locked
alias compare=target/release/idealis-blood-port

compare smt --seed 0x185a     # 応答の行を rusmt と byte 単位で比べる
compare syntax --seed 0x185a  # 追跡中の .tla と .cfg、1文字を壊した写しを rtla と比べる

# 検査。答えを取っておき、Blood 版だけを何度も比べられるようにする
compare answers --set corpus --idealis <idealis> --jar <tla2tools.jar> > corpus.json
compare answers --set features --idealis <idealis> --jar <tla2tools.jar> > features.json
compare check --answers corpus.json

compare sensitivity --seed 0x185a --corpus corpus.json --features features.json  # 誤りを1つずつ入れる
compare times --seed 0x185a --idealis <idealis> --jar <tla2tools.jar>

# 上のすべてを evals/runs/<run ID>/ に書く。--idealis と --jar を省くと smt と syntax だけ
compare measure --run <新しい run ID> --seed 0x185a --idealis <idealis> --jar <tla2tools.jar>
```

`<idealis>` は `crates/idealis-cli` の release ビルド、`<tla2tools.jar>` は TLC v1.7.4（sha256 `936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88`）。

`check` の数え方:

- `matches`・`mismatches`: Rust 版と TLC の判定と状態の数がそろった組。Blood 版の判定、破れた名前、状態の数、深さ、反例の長さを Rust 版と比べる。
- `others`: そろわなかった組。TLC の判定と状態の数だけを比べる。`asTlc` は同じ、`notAsTlc` は違う、`onlyBloodAnswers` は TLC がエラーにしたのに Blood 版が判定を出したもの。
- `differences`: `mismatches`・`notAsTlc`・`onlyBloodAnswers` の合計。`unsupported` は含めない。

| ファイル        | 中身                                                    |
| --------------- | ------------------------------------------------------- |
| `src/smt.rs`    | SMT の要求の生成と、`solve_cdcl` にも届く Rust 側の応答 |
| `src/syntax.rs` | 構文解析の要求と `rtla` の応答                          |
| `src/models.rs` | モデルの組を集め、3つの検査器を動かし、答えを比べる     |
| `src/faults.rs` | Blood のソースに入れる誤り8件                           |
| `src/timing.rs` | プロセス全体の時間を交互に3回測る                       |
| `src/record.rs` | run の manifest                                         |
