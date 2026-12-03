# idealis Perl adapter

Perl 5.16+。core module (JSON::PP、Math::BigInt) だけを使い、CPAN 依存はない。[標準入出力の Driver プロトコル](../../docs/stdio-driver.md) の Driver 側を実装する。照合・操作列の生成・縮小はホストの `idealis drive` が担当し、Perl 側は reset / step を受けて観測を返すだけにする。

`Idealis::Driver::run(reset => sub { ($case) }, step => sub { ($action, $case, $index) }, end => ..., hello => ...)` が JSONL ループを回す。callback の die と不正な観測は `{"ok":false,"error":...}` になる (ホストは終了コード 2)。callback 内の素の `print` は STDERR へ向けるので、stdout のプロトコルは壊れない。stdin が EOF になると終了する。

`Idealis::Value` は [portable value](../../docs/portable-core.md#値とトレース) の constructor (`vnull` `vbool` `vint` `vstring` `vbytes` `vlist` `vrecord` `vset` `vmap` `vmodel`)、`as_*`、`canonicalize`、`encode_canonical`、`to_native` を提供する。`vint` は十進文字列・Perl の整数・Math::BigInt を受け付け、浮動小数点、`+1`、`-0`、`01` を拒否する。値は plain hashref なので、`{value}` を数値として使ったあとに JSON::PP へ直接渡さず、`encode_canonical` か Driver を通して出力する。

```sh
idealis drive --model ../../crates/idealis-cli/tests/specs/stdio-driver/counter.json -- perl -Ilib examples/counter.pl
```

`./test.sh` は `prove -Ilib t` を実行する。`IDEALIS_BIN` を設定すると、`examples/counter.pl` (`IDEALIS_EXAMPLE_BUG=1` で故障版) を `idealis drive` で検査する。
