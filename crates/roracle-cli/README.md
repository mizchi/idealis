# roracle-cli

外部コマンドを[`roracle`](../roracle)で照合し、保存したreportを比較・表示するCLI。プロセスの起動と時間制限、表示形式はこのcrateが担当し、`roracle`本体の依存には含めない。crates.ioには公開していない。

```sh
cargo run --manifest-path crates/roracle-cli/Cargo.toml -- run suite.json --output run.json
```

| コマンド             | 動作                                                                                                      |
| -------------------- | --------------------------------------------------------------------------------------------------------- |
| `run SUITE`          | referenceと全実装へ同じcaseを送り、照合結果を出力する                                                     |
| `replay SUITE SAVED` | 保存したreferenceの観測に対して、実装だけを実行し直す                                                     |
| `report SAVED`       | `CheckReport`・`RunReport`・`BenchReport`・`MeasuredReport`をHTML・Markdown・GitHub Actions向けに表示する |
| `compare OLD NEW`    | 2つのbenchのreportを比べ、回帰を判定する                                                                  |

終了コードは、合格が0、性能の回帰が1、照合の失敗が2、判定保留が3、引数や入力の誤りが64。

## 外部コマンドの実行

suiteには実装ごとのコマンドと引数、reference、caseを書く。コマンドはshellを通さずに起動する。NodeとPythonの例は[examples/external](examples/external)にある。このcrateのディレクトリで`cargo run -- run examples/external/suite.json`を実行する。

プロセスは実装ごとに1つ起動し、標準入力へ1行に1つの要求を送る。前のcaseの応答を受け取ってから次を送る。

```json
{ "id": "three", "input": [1, 2, 3] }
```

実装は、同じ`id`を付けた応答を標準出力へ1行で返す。`observation`は`roracle`の観測と同じ形式。`elapsed_ns`は実装が測った処理時間で、省略できる。

```json
{ "id": "three", "observation": { "kind": "value", "value": 6 }, "elapsed_ns": 120 }
```

標準出力は応答だけに使う。診断は標準エラーへ書けば、末尾の4 KiBをreportに残す。

次の異常は`faults`で区別し、1つでもあれば全体のstatusを`error`にする。

| kind           | 状況                                                         |
| -------------- | ------------------------------------------------------------ |
| `start-failed` | 起動できない                                                 |
| `invalid-json` | 応答がJSONや観測の形式に合わない                             |
| `unknown-id`   | 要求していないIDの応答                                       |
| `duplicate`    | 同じIDへの2回目の応答。先に受け取った観測も`error`にする     |
| `missing`      | 応答の前に出力が終わった。以降のcaseも`error`になる          |
| `timeout`      | 応答・準備・終了が`timeout_ms`を超えた。プロセスを終了させる |
| `exit-status`  | 終了コードが0以外                                            |

時間は3種類を別々に記録する。

- `startup_ns`は起動から準備完了まで。suiteで`"ready": true`とした実装が、最初に`{"ready":true}`を出力したときだけ測る。指定しなければ、起動時間は最初のcaseの往復時間に含まれる
- `round_trip_ns`は要求の書き込みから応答の受け取りまで。pipeとJSONの費用を含む
- `reported_ns`は実装が返した`elapsed_ns`

往復時間は診断用で、速度比には使わない。

## reportの表示

```sh
roracle-cli report bench.json --before old.json --format github >> "$GITHUB_STEP_SUMMARY"
```

保存したreportだけを読み、再計測しない。正しさ、失敗箇所、測定条件、時間と速度比、回帰の順に並べる。失敗した計測の時間と速度比、値のない項目は`n/a`と表示する。数値は形式を選ぶ前に1回だけ整形するので、どの形式でも同じになる。`faster` / `slower`は丸める前の値で決める。

保存したstatusと観測が矛盾するreport、caseのないreportは拒否する。IDやエラーメッセージなど外部から来た文字列は、形式ごとにエスケープする。`github`はstep summaryの上限1 MiBに収め、超えた分は省略したことを末尾に書く。

速度比は、同じsampleどうしの比の中央値。`roracle`の`speedup`（中央値どうしの比）とは計算が異なる。

[対応チェックリスト](SUPPORT.md)
