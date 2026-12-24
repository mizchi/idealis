# Blood の所有権規則のモデル（plan 0182）

[Blood](https://github.com/anomalyco/blood) の所有権検査器の規則の一部を `ownership.ideal` に書き、モデルから作ったプログラムを実物の検査器に渡して受理・拒否を突き合わせる試作。crate には入れていない。[plan](../../plans/0182-blood-ownership.md)・[記録](../../iterations/0182-blood-ownership.md)

```sh
cd evals/experiments/blood-ownership
cargo test --release --locked      # Blood は要らない。文書の例題と、保存した実物の判定に照らす
# 全構成。規則を外した構成と誤りを入れた構成は反例を期待する。約3分
idealis-check ownership.ideal --checker rprob --max-states 4000000
```

実物と突き合わせるには、Blood v0.0.21（linux-x86_64、sha256 `d04da5052614a835d88a8b8f8e6a49d1a0351bdb8d20b0428f71d397247ab53c`）が要る。

```sh
cargo run --release --locked -- measure <新しい run ID> --blood <blood> --work <作業場所> \
  --checker <idealis-check> --seed 0x182a --private <リポジトリの外のファイル>
cargo run --release --locked -- record --blood <blood> --work <作業場所>   # fixtures/blood-ownership/verdicts.json を書き直す
```

`measure` は `evals/runs/<run ID>/` に `manifest.json` と `result.json` を書く。既存の run ID には書かない。危険なのに実物が受理したプログラムは件数だけを結果に書き、中身は `--private` のファイルに書く（Blood は安全性の穴を非公開で報告するよう求めている）。

| ファイル          | 中身                                                                                                    |
| ----------------- | ------------------------------------------------------------------------------------------------------- |
| `ownership.ideal` | 検査器の側とメモリの側の状態と文。遷移の規則はここだけにある                                            |
| `src/oracle.rs`   | 参照評価器でモデルを1文ずつ進め、プログラムの判定を返す                                                 |
| `src/program.rs`  | 文を Blood のソースに写す。全列挙                                                                       |
| `src/blood.rs`    | 実物を呼び、診断を関数ごとに読む。各ファイルの末尾に、受理されるはずと拒否されるはずの関数を1つずつ置く |
| `src/measure.rs`  | 3つの集合の比較、規則を外した構成との差、構成ごとの検査                                                 |
| `tests/model.rs`  | 回帰テスト                                                                                              |
