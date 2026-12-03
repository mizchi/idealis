# idealis Perl adapter

Perl 5.16+。core module (JSON::PP、Math::BigInt) だけを使い、CPAN 依存はない。[標準入出力の Driver プロトコル](../../docs/stdio-driver.md) の Driver 側を実装する。照合・操作列の生成・縮小はホストの `idealis drive` が担当し、Perl 側は reset / step を受けて観測を返すだけにする。

`Idealis::Driver::run(reset => sub { ($case) }, step => sub { ($action, $case, $index) }, end => ..., hello => ...)` が JSONL ループを回す。callback の die と不正な観測は `{"ok":false,"error":...}` になる (ホストは終了コード 2)。callback 内の素の `print` は STDERR へ向けるので、stdout のプロトコルは壊れない。stdin が EOF になると終了する。

`Idealis::Value` は [portable value](../../docs/portable-core.md#値とトレース) の constructor (`vnull` `vbool` `vint` `vstring` `vbytes` `vlist` `vrecord` `vset` `vmap` `vmodel`)、`as_*`、`canonicalize`、`encode_canonical`、`to_native` を提供する。`vint` は十進文字列・Perl の整数・Math::BigInt を受け付け、浮動小数点、`+1`、`-0`、`01` を拒否する。値は plain hashref なので、`{value}` を数値として使ったあとに JSON::PP へ直接渡さず、`encode_canonical` か Driver を通して出力する。

```sh
idealis drive --model ../../crates/idealis-cli/tests/specs/stdio-driver/counter.json -- perl -Ilib examples/counter.pl
```

## 並行実行

`idealis drive --concurrent` の `run` op ([プロトコル](../../docs/stdio-driver.md#並行実行---concurrent)) には `run => sub { my ($processes, $case) = @_; ... return \@events }` で応える。`Idealis::Driver::run_forked($processes, sub { my ($action, $process, $index) = @_; ... })` は process ごとに fork し、全員が揃ってから一斉に callback を順に呼び、`CLOCK_MONOTONIC` の invoke / return の時刻を集めて返す。callback は子プロセスで走るので、SUT の状態はファイル・DB・サーバーなどプロセス間で共有される場所に置く。子の STDOUT は STDERR に向け、子は `POSIX::_exit` で終わる (END block は走らない)。

```sh
idealis drive --model ../../crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json \
  --concurrent --processes 3 -- perl -Ilib examples/frequency_cap.pl
```

`examples/frequency_cap.pl` は上限 2 の frequency cap をファイルと flock で実装する。`IDEALIS_EXAMPLE_RACE=1` で lock を外し、確認と書き込みの間に 2ms 待つ競合版になる。

`./test.sh` は `prove -Ilib t` を実行する。`IDEALIS_BIN` を設定すると、`examples/counter.pl` (`IDEALIS_EXAMPLE_BUG=1` で故障版) と `examples/frequency_cap.pl` (`IDEALIS_EXAMPLE_RACE=1` で競合版、`--concurrent`) を `idealis drive` で検査する。
