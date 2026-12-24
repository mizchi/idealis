# Blood の所有権規則のモデル（plan 0182・0183）

[Blood](https://github.com/anomalyco/blood) の所有権検査器の規則の一部を `ownership.ideal` に書き、モデルから作ったプログラムを実物の検査器に渡して受理・拒否を突き合わせる試作。crate には入れていない。0182（[plan](../../plans/0182-blood-ownership.md)・[記録](../../iterations/0182-blood-ownership.md)）は分岐までの1つの関数、0183（[plan](../../plans/0183-blood-loops-structs.md)・[記録](../../iterations/0183-blood-loops-structs.md)）はループと view を持つ構造体。

```sh
cd evals/experiments/blood-ownership
cargo test --release --locked      # Blood は要らない。文書の例題と、保存した実物の判定に照らす
# 危険に達しないことの帰納法による証明。数秒
# blood のほかに bystruct・fieldwise・withoutWholeMove・straight でも成り立つ
idealis-check inductive ownership.ideal --config blood
```

規則を外した構成と誤りを入れた構成の反例は、`sat` に手数を渡して出す（[0184](../../iterations/0184-sat-selection.md)）。

```sh
idealis-check ownership.ideal --config omitsStore --question RefusedBeforeHazard --checker sat --sat-steps 4
```

`violated` なら `trace` に文の列が出る。`holds` は、その手数までに反例がないという答えで、証明ではない。`forgetsZeroTurns` だけは反例が出ない（4手まで `holds`、5手は仕事量の上限で `unknown`）。全構成をまとめて測るには `refute` を使う。

```sh
cargo run --release --locked -- refute <新しい run ID> --checker <idealis-check>
```

ほかの検査器は、このモデルには使えない。`rprob` が扱う関係は候補が20組までで、このモデルの `origins` は25組ある。`reference` と `explicit` は、0182 の範囲に絞った `straight` でも170秒で終わらなかった。`straight` の到達状態は `measure` が参照評価器で数える。`fixtures/blood-ownership/witnesses.json` には、`forgetsZeroTurns` を含む全構成の反例のプログラムがあり、`cargo test` で再生する。

実物と突き合わせるには、Blood v0.0.21（linux-x86_64、sha256 `d04da5052614a835d88a8b8f8e6a49d1a0351bdb8d20b0428f71d397247ab53c`）が要る。

```sh
cargo run --release --locked -- measure <新しい run ID> --blood <blood> --work <作業場所> \
  --checker <idealis-check> --seed 0x183a --private <リポジトリの外のファイル>
# fixtures/blood-ownership/ の verdicts.json と keep-verdicts.json を書き直す
cargo run --release --locked -- record --blood <blood> --work <作業場所>
# 文の組を実物に渡し、実物が判定しなかったもの（所有権と関係のない診断と、次の段の unsupported）を
# 種類ごとに数える。受理・拒否は出力しない
cargo run --release --locked -- lint --blood <blood> --work <作業場所>
```

1つのプログラムに書けるループは1つまで。Blood のソースではどのループも同じ `m` 回まわるのに、モデルはループごとに回数を選ぶので、2つ以上あると判定せずにエラーにする。

`measure` は `evals/runs/<run ID>/` に `manifest.json` と `result.json` を書く。既存の run ID には書かない。危険なのに実物が受理したプログラムは件数だけを結果に書き、中身は `--private` のファイルに書く（Blood は安全性の穴を非公開で報告するよう求めている）。

| ファイル          | 中身                                                                                                              |
| ----------------- | ----------------------------------------------------------------------------------------------------------------- |
| `ownership.ideal` | 検査器の側とメモリの側の状態と文。遷移の規則はここだけにある                                                      |
| `src/oracle.rs`   | 参照評価器でモデルを1文ずつ進め、プログラムの判定を返す。ループは、モデルが出口を許すまで本体の文を繰り返し与える |
| `src/program.rs`  | 文を Blood のソースに写す。ループは `loop` と `end` で書く。全列挙                                                |
| `src/blood.rs`    | 実物を呼び、診断を関数ごとに読む。各ファイルの末尾に、受理されるはずと拒否されるはずの関数を1つずつ置く           |
| `src/measure.rs`  | 集合の比較、規則を外した構成との差、構成ごとの証明                                                                |
| `tests/model.rs`  | 回帰テスト                                                                                                        |
