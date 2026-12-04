<?php

declare(strict_types=1);

use Idealis\Driver;
use Idealis\Value;

/**
 * @param list<string> $requests
 * @return list<array<string, mixed>>
 */
function drive_run(array $requests, ?callable $run): array
{
    $in = fopen('php://memory', 'w+');
    $out = fopen('php://memory', 'w+');
    fwrite($in, implode("\n", $requests) . "\n");
    rewind($in);
    Driver::run(fn (): Value => Value::int(0), fn (Value $a): Value => $a, $in, $out, $run);
    rewind($out);
    $responses = [];
    foreach (explode("\n", rtrim((string) stream_get_contents($out), "\n")) as $line) {
        $responses[] = json_decode($line, true, 512, JSON_THROW_ON_ERROR);
    }
    return $responses;
}

test('run without a run callback is a driver failure', function (): void {
    [$r] = drive_run(['{"op":"run","case":0,"processes":[[]]}'], null);
    assert_same(false, $r['ok']);
    assert_true(str_contains($r['error'], 'does not support run'), $r['error']);
});

test('run passes processes as values and returns events', function (): void {
    $seen = null;
    $run = function (array $processes, int $case) use (&$seen): array {
        $seen = [$case, array_map(fn (array $p): array => array_map(fn (Value $a): mixed => $a->toNative(), $p), $processes)];
        return [
            ['process' => 0, 'index' => 0, 'kind' => 'invoke', 'at' => 1],
            ['process' => 0, 'index' => 0, 'kind' => 'return', 'at' => '2', 'observation' => Value::int(5)],
        ];
    };
    [$r] = drive_run(['{"op":"run","case":3,"processes":[[{"type":"string","value":"a"}],[]]}'], $run);
    assert_same(true, $r['ok']);
    assert_same([3, [['a'], []]], $seen);
    assert_same([
        ['process' => 0, 'index' => 0, 'kind' => 'invoke', 'at' => '1'],
        ['process' => 0, 'index' => 0, 'kind' => 'return', 'at' => '2', 'observation' => ['type' => 'int', 'value' => '5']],
    ], $r['events']);
});

test('run rejects malformed requests and events', function (): void {
    $ok = fn (array $p, int $c): array => [];
    [$r] = drive_run(['{"op":"run","case":0,"processes":"x"}'], $ok);
    assert_same(false, $r['ok']);
    [$r] = drive_run(['{"op":"run","processes":[]}'], $ok);
    assert_same(false, $r['ok']);
    foreach ([
        ['process' => 0, 'index' => 0, 'kind' => 'return', 'at' => '1', 'observation' => 3],
        ['process' => 0, 'index' => 0, 'kind' => 'start', 'at' => '1'],
        ['process' => -1, 'index' => 0, 'kind' => 'invoke', 'at' => '1'],
        ['process' => 0, 'index' => 0, 'kind' => 'invoke', 'at' => '1.5'],
    ] as $event) {
        [$r] = drive_run(['{"op":"run","case":0,"processes":[[]]}'], fn (array $p, int $c): array => [$event]);
        assert_same(false, $r['ok'], json_encode($event));
    }
});

test('runForked records one invoke and one return per action', function (): void {
    $processes = [[Value::string('a'), Value::string('b')], [Value::string('c')]];
    $events = Driver::runForked($processes, function (Value $action, int $p, int $i): Value {
        echo "stray stdout from a child\n";
        return Value::string($action->toNative() . "@{$p}.{$i}");
    });
    assert_same(6, count($events));
    $by = [];
    foreach ($events as $e) {
        $by["{$e['process']}.{$e['index']}"][$e['kind']] = $e;
    }
    ksort($by);
    assert_same(['0.0', '0.1', '1.0'], array_keys($by));
    foreach ($by as $key => $pair) {
        assert_true(preg_match('/\A[0-9]+\z/', $pair['invoke']['at']) === 1, "{$key} at");
        assert_true((int) $pair['return']['at'] >= (int) $pair['invoke']['at'], "{$key} returns after its invoke");
    }
    assert_same('b@0.1', $by['0.1']['return']['observation']->toNative());
    assert_true((int) $by['0.1']['invoke']['at'] >= (int) $by['0.0']['return']['at'], 'a process runs in order');
});

test('runForked fails when a callback throws', function (): void {
    $processes = [[Value::string('a')], [Value::string('b')]];
    try {
        Driver::runForked($processes, function (Value $action, int $p): Value {
            if ($p === 1) {
                throw new \RuntimeException('boom');
            }
            return $action;
        });
    } catch (\RuntimeException $e) {
        assert_true(str_contains($e->getMessage(), 'process 1: RuntimeException: boom'), $e->getMessage());
        return;
    }
    throw new \RuntimeException('expected runForked to throw');
});
