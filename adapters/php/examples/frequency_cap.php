<?php

// 並行実行の例。モデルは crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json (cap = 2)。
//   idealis drive --model ../../crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json \
//     --concurrent --processes 3 -- php examples/frequency_cap.php
// SUT は回数をファイルに持ち、fork した子プロセス同士で共有する。request は排他 flock の下で、
// 回数が上限未満なら served を返して 1 増やす。
// IDEALIS_EXAMPLE_RACE=1 で競合を仕込む: lock を取らず、確認と書き込みの間に少し待つので、
// 同時の request がまとめて served になりうる (check-then-act と lost update)。

declare(strict_types=1);

require_once __DIR__ . '/../autoload.php';

use Idealis\Driver;
use Idealis\Value;

final class FrequencyCap
{
    public function __construct(private readonly string $dir, private readonly int $cap, private readonly bool $race)
    {
        $this->write(0);
    }

    public function request(): string
    {
        return $this->locked(LOCK_EX, function (): string {
            $n = $this->read();
            if ($n >= $this->cap) {
                return 'rejected';
            }
            if ($this->race) {
                usleep(2000); // check-then-act の窓を広げる
            }
            $this->write($n + 1);
            return 'served';
        });
    }

    public function count(): int
    {
        return $this->locked(LOCK_SH, fn (): int => $this->read());
    }

    private function locked(int $mode, callable $body): mixed
    {
        if ($this->race) {
            return $body();
        }
        $lock = fopen($this->dir . '/lock', 'c');
        if ($lock === false || !flock($lock, $mode)) {
            throw new \RuntimeException('cannot lock');
        }
        try {
            return $body();
        } finally {
            flock($lock, LOCK_UN);
            fclose($lock);
        }
    }

    private function read(): int
    {
        $text = file_get_contents($this->dir . '/count');
        if ($text === false) {
            throw new \RuntimeException('cannot read the count');
        }
        return (int) $text;
    }

    // 一時ファイルへ書いて rename するので、読み手が書きかけを見ることはない。
    private function write(int $n): void
    {
        $tmp = $this->dir . '/count.' . getmypid();
        if (file_put_contents($tmp, "{$n}\n") === false || !rename($tmp, $this->dir . '/count')) {
            throw new \RuntimeException('cannot write the count');
        }
    }
}

$race = getenv('IDEALIS_EXAMPLE_RACE') === '1';
$dir = sys_get_temp_dir() . '/idealis-frequency-cap-' . getmypid();
if (!is_dir($dir) && !mkdir($dir)) {
    throw new \RuntimeException("cannot create {$dir}");
}
// 子プロセスは shutdown 関数を走らせない (Driver::runForked) が、念のため親だけが片付ける。
$owner = getmypid();
register_shutdown_function(function () use ($dir, $owner): void {
    if (getmypid() === $owner) {
        foreach (['count', 'lock'] as $name) {
            @unlink("{$dir}/{$name}");
        }
        @rmdir($dir);
    }
});
$sut = null;

$step = function (Value $action) use (&$sut): Value {
    return match ($action->toNative()) {
        'request' => Value::string($sut->request()),
        'read' => Value::int($sut->count()),
        default => throw new \InvalidArgumentException('unknown action ' . $action->encode()),
    };
};

exit(Driver::run(
    function () use (&$sut, $dir, $race): Value {
        $sut = new FrequencyCap($dir, 2, $race);
        return Value::int($sut->count());
    },
    $step,
    run: fn (array $processes): array => Driver::runForked($processes, $step),
));
