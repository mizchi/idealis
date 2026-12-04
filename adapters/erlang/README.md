# idealis Erlang adapter

OTP 27+ (標準の `json` module を使う)。依存なしの rebar3 library app `idealis`。[標準入出力の Driver プロトコル](../../docs/stdio-driver.md) の Driver 側を実装する。照合・生成・縮小はホストの `idealis drive` が持ち、Erlang 側は reset / step を実行して観測を返すだけ。

- `idealis_driver:run(ResetFun, StepFun)` / `run(ResetFun, StepFun, Opts)`: stdin の 1 行 1 JSON を読み、1 行ずつ応答して EOF で戻る。`ResetFun` は arity 0 か 1 (case 番号)、`StepFun` は arity 1 (action) か 2 (action と `#{'case', index}`)。callback の例外は `{"ok":false,"error":...}` にし、stack は stderr に書く。`Opts` の `read` / `write` で入出力を差し替え、`'end'` で case の後始末を登録できる。`erl -noshell -s Mod main` で起動するなら、戻った後に `erlang:halt(0)` を呼ぶ。
- `write` を渡さない (実 stdio を使う) 場合、プロトコルは `user` io server (stdout) に直接書き、それ以外が stdout に混ざらないようにする: ループ中は呼び出しプロセスの group leader を `standard_error` に切り替える (callback と、callback から spawn したプロセスの `io:format` は stderr に出る)。logger の `default` handler (`logger_std_h`、出力先 standard_io) は同じ level / filter / formatter のまま出力先 standard_error の handler に置き換える。`run/3` より前に起動したプロセスは元の group leader (stdout) のままなので、それらの出力は自分で stderr に向けること。`run/3` 前の起動時ログも stdout に出るので、避けたいなら `erl -kernel logger '[{handler,default,logger_std_h,#{config=>#{type=>standard_error}}}]'` で起動する。
- `idealis_value`: portable value の構築 (`null/0` `bool/1` `int/1` `string/1` `bytes/1` `list/1` `record/1` `set/1` `map/1` `model_value/1`)、検証と正規化 (`normalize/1`)、ネイティブ値との変換 (`to_native/1` / `from_native/1`)、canonical JSON (`encode/1`)。int は bignum を含む十進文字列で、float は拒否する。

- 並行実行 (`idealis drive --concurrent` の `run` op、[プロトコル](../../docs/stdio-driver.md#並行実行---concurrent)) は `Opts` の `run => fun(Processes, Case) -> Events end` で受ける。`idealis_driver:run_processes(Processes, Call)` は process ごとに spawn し、全員に一斉に `go` を送ってから `Call` (arity 1 の `fun(Action)` か arity 2 の `fun(Action, #{process, index})`) を順に呼び、`erlang:monotonic_time()` の invoke / return の時刻を集めて返す。`Call` は spawn したプロセスで走るので、SUT は登録済みプロセスや ets などで共有する。`Call` が例外を投げると `run` は `ok: false` になる。

例は `examples/counter` (上限 3 のカウンタを gen_server で実装)。`IDEALIS_EXAMPLE_BUG=1` で 2 からの inc が何もしない故障版になる。 `IDEALIS_EXAMPLE_NOISE=1` で callback が `io:format` / `logger:warning` / spawn したプロセスからの `io:format` を出す (stdout が汚れないことの確認用)。

```sh
idealis drive --model crates/idealis-cli/tests/specs/stdio-driver/counter.json -- adapters/erlang/examples/counter/run.sh
```

並行実行の例は `examples/frequency_cap` (上限 2 の frequency cap を gen_server で実装)。`IDEALIS_EXAMPLE_RACE=1` で、request を「read → 2ms 待つ → write」の 3 呼び出しに分けた競合版になる。

```sh
idealis drive --model crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json --concurrent --processes 3 -- adapters/erlang/examples/frequency_cap/run.sh
```

`./test.sh` で EUnit を実行する (erl が無ければ `nix shell nixpkgs#erlang nixpkgs#rebar3` を使う)。`IDEALIS_BIN` を指定すると、正常版が終了コード 0、故障版が edge-cover と `--property --seed 1` で 1 になること、`IDEALIS_EXAMPLE_NOISE=1` でも正常版が 0 になること、frequency cap の正常版が `--concurrent` で 0、競合版が 1 になることも検査する。相対パスの `IDEALIS_BIN` は呼び出し元のディレクトリ基準で解決する。
