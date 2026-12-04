<?php

// bounded counter (0..3) の Driver。モデルは crates/idealis-cli/tests/specs/stdio-driver/counter.json。
// IDEALIS_EXAMPLE_BUG=1 で、2 からの inc が何もしない故障版になる。

declare(strict_types=1);

require_once __DIR__ . '/../autoload.php';

use Idealis\Driver;
use Idealis\Value;

final class BoundedCounter
{
    private int $value = 0;

    public function __construct(private readonly int $max, private readonly bool $buggy = false)
    {
    }

    public function inc(): void
    {
        if ($this->buggy && $this->value === 2) {
            return;
        }
        if ($this->value < $this->max) {
            $this->value++;
        }
    }

    public function dec(): void
    {
        if ($this->value > 0) {
            $this->value--;
        }
    }

    public function read(): int
    {
        return $this->value;
    }
}

$buggy = getenv('IDEALIS_EXAMPLE_BUG') === '1';
$counter = null;

exit(Driver::run(
    function () use (&$counter, $buggy): Value {
        $counter = new BoundedCounter(3, $buggy);
        return Value::int($counter->read());
    },
    function (Value $action) use (&$counter): Value {
        match ($action->toNative()) {
            'inc' => $counter->inc(),
            'dec' => $counter->dec(),
            'read' => null,
            default => throw new \InvalidArgumentException('unknown action ' . $action->encode()),
        };
        return Value::int($counter->read());
    },
));
