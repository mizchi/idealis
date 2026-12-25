# idealis-cli の対応範囲

- [x] 標準入力の各行を同一の idealis-connect Engine へ渡し、各応答を JSON と改行で標準出力へ書き、毎回 flush する。
- [x] モデルの許容値と各実装の観測を渡し、応答から対象ごとの照合結果を取得できる。
- [x] `idealis tlc` は .tla と .cfg を読み、有限検査を実行する。`-workers` は使ってよい worker 数の上限で、並列にする得のない層は逐次で展開する。`-workers auto` と明示の `-modelcheck`、反例の変数差分表示 `-difftrace`、`-h` を扱う。探索完了は0、違反は種類別に10〜13。定数 FALSE の invariant / property は設定エラー151。予算切れと空の初期状態はそれぞれ bounded / empty と出力して255で終了する。--fulltrace は変数名と値を全状態について表示する。--expect-violation は通常完了を1、デッドロックと invariant/property 違反を0にする。
- [x] `idealis tla` は構文解析と限定した名前・level の検査を行う。検出した式の level 違反を診断し、`-s`、`-l` と v1.7.4 の `-stat` を受け、未対応オプションを拒否する。
- [x] `idealis tlc` と `idealis tla` は、宣言より前で使った名前を `Unknown operator` として診断する。TLC v1.7.4 と同じく `tlc` は探索せずに150、`tla` は診断を出して0で終了する。[テスト](tests/tla_cli.rs)、[順序の規則](../rtla-compiler/SUPPORT.md)。
- [x] 標準モジュールの演算子は、それを公開するモジュールを取り込んだ場所でだけ使える。`EXTENDS FiniteSets` や `EXTENDS Sequences` だけで `+` などを使う入力も同じ形で診断し、`tlc` は探索せずに150、`tla` は0で終了する。[テスト](tests/tla_cli.rs)、[公開名の規則](../rtla-compiler/SUPPORT.md)。
- [ ] TLC/SANY の全オプション・全意味解析・出力形式との完全互換、Java へのフォールバック。
- [x] `idealis drive` は有限モデルと、標準入出力の Driver プロセス ([プロトコル](../../docs/stdio-driver.md)) を照合する。全遷移被覆 (`--edge-cover`)、idealis-connect の生成と縮小 (`--property`。生成時の最短長を外して縮め直す)、保存 case の再生 (`--replay`) を扱う。`--property` の構造の上限は `--max-actions` `--max-cases` `--max-states` `--max-transitions` `--max-trial-bytes` で変えられ (既定は idealis-connect の既定値、0 と固定の上限超えは終了コード 2)、上限の超過はどの上限か・設定値・変更するオプションを stderr に出して終了コード 2 にする。matched / passed は0、mismatch / failed は1、Driver・プロトコル・モデルの失敗は2。
- [x] `idealis drive` は有限モデルと、標準入出力の Driver プロセス ([プロトコル](../../docs/stdio-driver.md)) を照合する。全遷移被覆 (`--edge-cover`)、idealis-connect の生成と縮小 (`--property`。生成時の最短長を外して縮め直す)、保存 case の再生 (`--replay`) を扱う。matched / passed は0、mismatch / failed は1、Driver・プロトコル・モデルの失敗は2。
- [x] `idealis drive --model` は有限モデルの version 1 と圧縮形式 (version 2) のどちらも受け、同じ報告を返す。
- [x] `idealis drive --concurrent` は、Driver に複数の論理 process の操作列を同時に実行させ (`run` op)、返った invoke / return の event を時刻順の `modelt.concurrent-history` にして idealis-core の `check_concurrent` で線形化可能性を調べる。全 action が全到達状態で実行できるモデルに限る。linearizable は0、not-linearizable は1、inconclusive と不正な event は2。
- [x] `idealis mutate` は有限モデル artifact の変異体 (initial / observation / drop / redirect / swap) を安定した id で列挙し、逐次照合の意味論で distinguishable / undetectable / equivalent / unknown (budget 切れ) に分類する。`run` は baseline が通ったときだけ、`drive` と同じ逐次照合 (edge-cover / property / replay) を各変異体に流し、killed / survived / invalid / not-run / excluded と score を報告する。`--max-mutants` で打ち切ったら bounded、得点対象が無ければ empty で終了コード 2。[説明](../../docs/model-mutants.md)、[テスト](tests/mutate_cli.rs)。
- [ ] 並行照合 (`--concurrent`) の変異体、Driver 側の変異、変異体の並列実行。
- [ ] 並行の反例の縮小と再生、応答を得られなかった操作 (unknown / fail / cancel) の event、crash からの復旧、case ごとのプロセス再起動。
- [ ] TLA+ ソースから直接 Driver を照合する経路 (有限モデル artifact を経由する)。

[実行口](src/main.rs)と[差分の入出力テスト](tests/jsonl.rs)、[Driver 照合のテスト](tests/drive_cli.rs)、[変異体のテスト](tests/mutate_cli.rs)を参照。
