# rusmt による帰納法の検査の試作（plan 0170）

`.ideal` のモデルの `invariant` が帰納的かを rusmt で検査する試作。有限の sort の個体は scope の中で展開し、整数は範囲を限らない `Int` で表す。crate には入れていない。[plan](../../plans/0170-induction-rusmt.md)・[記録](../../iterations/0170-induction-rusmt.md)。

```sh
cargo build --release --manifest-path evals/experiments/induction-rusmt/Cargo.toml
B=evals/experiments/induction-rusmt/target/release/idealis-induction-rusmt
$B fixtures/composition/timed-wait/handshake.ideal        # invariant ごとに 1 行の JSON
$B --show fixtures/composition/timed-wait/wait.ideal w_GivesUpOnlyAfterRetrying w_tick > vc.smt2
$B --solve vc.smt2                                        # rusmt の答え
RUSMT_WORK=2000000 $B …                                   # VC ごとの work の予算（既定 2 億）
INDUCTION_MUTANT=frame $B …                               # 人工故障（frame / nat）
```

- `src/encode.rs`: 式の記号的な値と、操作の具体例ごとの guard と代入。集合は「ガード付きのタプル」の列で、ガードは Bool の項、要素は個体名か Int の項。
- `src/main.rs`: VC の組み立て、rusmt の呼び出し、答えのまとめ、corpus の実行。構成のあるモデルは、構成を選ばない版（`(any)`、rel のすべての値）と構成ごとの版を検査し、構成ごとの版は参照評価器の判定と並べる。
- `src/recheck.rs`: CTI を bindings の JSON に書き戻し、`init` を外して invariant を 1 つにしたモデルで、`Validator` が深さ0か1で invariant の違反を返すかを確かめる。

答えは、帰納的（`inductive`）、他の invariant を仮定したときだけ示せる（`relative`）、帰納的でない（`not-inductive`）、予算切れ（`budget`）、rusmt が式を拒否（`rejected`）、断片の外（`unsupported`）。
