# idealis Erlang adapter

OTP 27+ (標準の `json` module を使う)。依存なしの rebar3 library app `idealis`。[標準入出力の Driver プロトコル](../../docs/stdio-driver.md) の Driver 側を実装する。照合・生成・縮小はホストの `idealis drive` が持ち、Erlang 側は reset / step を実行して観測を返すだけ。

- `idealis_driver:run(ResetFun, StepFun)` / `run(ResetFun, StepFun, Opts)`: stdin の 1 行 1 JSON を読み、1 行ずつ応答して EOF で戻る。`ResetFun` は arity 0 か 1 (case 番号)、`StepFun` は arity 1 (action) か 2 (action と `#{'case', index}`)。callback の例外は `{"ok":false,"error":...}` にし、stack は stderr に書く。`Opts` の `read` / `write` で入出力を差し替え、`'end'` で case の後始末を登録できる。`erl -noshell -s Mod main` で起動するなら、戻った後に `erlang:halt(0)` を呼ぶ。
- `idealis_value`: portable value の構築 (`null/0` `bool/1` `int/1` `string/1` `bytes/1` `list/1` `record/1` `set/1` `map/1` `model_value/1`)、検証と正規化 (`normalize/1`)、ネイティブ値との変換 (`to_native/1` / `from_native/1`)、canonical JSON (`encode/1`)。int は bignum を含む十進文字列で、float は拒否する。

例は `examples/counter` (上限 3 のカウンタを gen_server で実装)。`IDEALIS_EXAMPLE_BUG=1` で 2 からの inc が何もしない故障版になる。

```sh
idealis drive --model fixtures/stdio-driver/counter.json -- adapters/erlang/examples/counter/run.sh
```

`./test.sh` で EUnit を実行する (erl が無ければ `nix shell nixpkgs#erlang nixpkgs#rebar3` を使う)。`IDEALIS_BIN` を指定すると、正常版が終了コード 0、故障版が edge-cover と `--property --seed 1` で 1 になることも検査する。
