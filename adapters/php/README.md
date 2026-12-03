# idealis PHP adapter

PHP 8.1+ と ext-json。Composer の依存はない。[標準入出力の Driver プロトコル](../../docs/stdio-driver.md) の Driver 側を実装する。照合・操作列の生成・縮小はホストの `idealis drive` が行い、PHP 側は reset / step で SUT を動かして観測を返すだけ。期待値やモデルの遷移を Driver に書かない。

```php
<?php
require_once __DIR__ . '/path/to/adapters/php/autoload.php';

use Idealis\Driver;
use Idealis\Value;

$counter = null;
exit(Driver::run(
    function () use (&$counter): Value {          // case の境界。SUT を完全に初期化する
        $counter = new Counter();
        return Value::int($counter->read());
    },
    function (Value $action) use (&$counter): Value {
        match ($action->toNative()) {
            'inc' => $counter->inc(),
            'dec' => $counter->dec(),
            'read' => null,
        };
        return Value::int($counter->read());
    },
));
```

```sh
idealis drive --model crates/idealis-cli/tests/specs/stdio-driver/counter.json -- php adapters/php/examples/counter.php
```

stdout はプロトコル専用なので、ログは stderr に書く。`Driver::run` は stdin の EOF で 0 を返す。

## 並行実行

`idealis drive --concurrent` の `run` op ([プロトコル](../../docs/stdio-driver.md#並行実行---concurrent)) には、`Driver::run` の名前付き引数 `run:` で応える。`Driver::runForked($processes, $call)` は process ごとに `pcntl_fork` し (pcntl と posix 拡張が必要)、全員が揃ってから一斉に `$call($action, $process, $index)` を順に呼び、`hrtime(true)` の invoke / return の時刻を集めて返す。`$call` は子プロセスで走るので、SUT の状態はファイル・DB・サーバーなどプロセス間で共有される場所に置き、接続は `$call` の中で開く。子の `echo` は stderr に流し、子は SIGKILL で自分を終えるので shutdown 関数やデストラクタは子では走らない。

```php
exit(Driver::run($reset, $step, run: fn (array $processes): array => Driver::runForked($processes, $step)));
```

```sh
idealis drive --model crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json \
  --concurrent --processes 3 -- php adapters/php/examples/frequency_cap.php
```

`examples/frequency_cap.php` は上限 2 の frequency cap をファイルと flock で実装する。`IDEALIS_EXAMPLE_RACE=1` で lock を外し、確認と書き込みの間に 2ms 待つ競合版になる。

## 値

`Idealis\Value` は [portable value](../../docs/portable-core.md#値とトレース) の immutable な表現で、生成時に検証と正規化をする。

- `Value::null()` / `bool()` / `string()` (UTF-8 のみ) / `modelValue()`
- `Value::int()` は PHP の int か正規の十進文字列を受け付ける。`+1`、`-0`、`01`、float は拒否する
- `Value::bytes($raw)` は生のバイト列を小文字 hex にする。hex から作るときは `bytesHex()`
- `Value::list([...])`、`Value::record(['name' => Value])` (field は UTF-8 byte 順)、`Value::set([...])` (重複除去)、`Value::map([[key, value], ...])` (重複 key を拒否)
- `Value::from($native)` は null / bool / int / string / list 配列 / 連想配列 (record) を変換する
- `Value::decode($json)` / `fromJson($decoded)` は tagged JSON を厳密に読む。`encode()` は canonical JSON、`toNative()` はネイティブ値 (PHP int に収まらない int は文字列、map は `[key, value]` の配列) を返す

不正な値は `Idealis\InvalidValue` を投げる。

## 失敗の扱い

callback が投げた例外、callback が `Value` 以外を返したこと、不正な要求・未知の op は `{"ok":false,"error":...}` になる。これは**実行の失敗**で、ホストは終了コード 2 で止まる。SUT が仕様と違う値を返したことは、そのまま観測として返す (ホストが mismatch として終了コード 1 にする)。例外を観測として照合したいときは、callback 内で捕まえて `Value::string('error:...')` などに写す。

## テスト

```sh
adapters/php/test.sh                                   # 単体テスト (Value、in-memory stream でのプロトコル)
IDEALIS_BIN=target/release/idealis adapters/php/test.sh  # counter example を idealis drive で検査
```

`IDEALIS_BIN` を渡すと、正常版が edge-cover / property で終了コード 0、`IDEALIS_EXAMPLE_BUG=1` の故障版が 1 になること、frequency cap の正常版が `--concurrent` で 0、`IDEALIS_EXAMPLE_RACE=1` の競合版が 1 になることを確認する。PHP が無ければ `nix shell nixpkgs#php -c adapters/php/test.sh`。
