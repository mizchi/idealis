<?php

declare(strict_types=1);

use Idealis\Driver;
use Idealis\Value;

/**
 * @param list<string> $requests
 * @return array{int, list<array<string, mixed>>, string}
 */
function drive(array $requests, callable $reset, callable $step): array
{
    $in = fopen('php://memory', 'w+');
    $out = fopen('php://memory', 'w+');
    fwrite($in, implode("\n", $requests) . ($requests === [] ? '' : "\n"));
    rewind($in);
    $code = Driver::run($reset, $step, $in, $out);
    rewind($out);
    $raw = (string) stream_get_contents($out);
    $responses = [];
    foreach (explode("\n", rtrim($raw, "\n")) as $line) {
        if ($line !== '') {
            $responses[] = json_decode($line, true, 512, JSON_THROW_ON_ERROR);
        }
    }
    return [$code, $responses, $raw];
}

function counter_callbacks(): array
{
    $state = (object) ['n' => 0];
    $reset = function () use ($state): Value {
        $state->n = 0;
        return Value::int($state->n);
    };
    $step = function (Value $action) use ($state): Value {
        match ($action->toNative()) {
            'inc' => $state->n++,
            'dec' => $state->n--,
            'read' => null,
            'boom' => throw new \RuntimeException('boom'),
        };
        return Value::int($state->n);
    };
    return [$reset, $step];
}

test('driver answers a full session and stops on EOF', function (): void {
    [$reset, $step] = counter_callbacks();
    [$code, $responses, $raw] = drive([
        '{"op":"hello","protocol":"idealis.stdio-driver","version":1,"model":"bounded-counter"}',
        '{"op":"reset","case":0}',
        '{"op":"step","case":0,"index":0,"action":{"type":"string","value":"inc"},"extra":true}',
        '{"op":"step","case":0,"index":1,"action":{"type":"string","value":"inc"}}',
        '{"op":"end","case":0}',
        '{"op":"reset","case":1}',
        '{"op":"end","case":1}',
        '{"op":"bye"}',
    ], $reset, $step);
    assert_same(0, $code);
    assert_same([
        ['ok' => true, 'version' => 1],
        ['ok' => true, 'observation' => ['type' => 'int', 'value' => '0']],
        ['ok' => true, 'observation' => ['type' => 'int', 'value' => '1']],
        ['ok' => true, 'observation' => ['type' => 'int', 'value' => '2']],
        ['ok' => true],
        ['ok' => true, 'observation' => ['type' => 'int', 'value' => '0']],
        ['ok' => true],
        ['ok' => true],
    ], $responses);
    assert_same(8, substr_count($raw, "\n"), 'one line per request');
});

test('driver exits 0 on immediate EOF', function (): void {
    [$reset, $step] = counter_callbacks();
    [$code, $responses] = drive([], $reset, $step);
    assert_same(0, $code);
    assert_same([], $responses);
});

test('unknown op returns ok:false and continues', function (): void {
    [$reset, $step] = counter_callbacks();
    [$code, $responses] = drive(['{"op":"frobnicate"}', '{"op":"reset","case":0}'], $reset, $step);
    assert_same(0, $code);
    assert_same(false, $responses[0]['ok']);
    assert_true(is_string($responses[0]['error']) && str_contains($responses[0]['error'], 'frobnicate'));
    assert_same(true, $responses[1]['ok']);
});

test('callback exception becomes ok:false', function (): void {
    [$reset, $step] = counter_callbacks();
    [$code, $responses] = drive([
        '{"op":"reset","case":0}',
        '{"op":"step","case":0,"index":0,"action":{"type":"string","value":"boom"}}',
    ], $reset, $step);
    assert_same(0, $code);
    assert_same(false, $responses[1]['ok']);
    assert_true(str_contains($responses[1]['error'], 'boom'));
});

test('malformed requests return ok:false', function (): void {
    [$reset, $step] = counter_callbacks();
    [, $responses] = drive([
        'not json',
        '[1]',
        '{"case":0}',
        '{"op":"step","case":0,"index":0}',
        '{"op":"step","case":0,"index":0,"action":{"type":"int","value":"01"}}',
        '{"op":"hello","protocol":"idealis.stdio-driver","version":2,"model":"m"}',
        '{"op":"hello","protocol":"other","version":1,"model":"m"}',
    ], $reset, $step);
    assert_same(7, count($responses));
    foreach ($responses as $i => $response) {
        assert_same(false, $response['ok'], "response {$i}");
        assert_true(is_string($response['error']) && $response['error'] !== '', "error {$i}");
    }
});

test('callback returning a non-Value is a failure', function (): void {
    [$code, $responses] = drive(['{"op":"reset","case":0}'], fn () => 0, fn (Value $a) => $a);
    assert_same(0, $code);
    assert_same(false, $responses[0]['ok']);
});

test('observation is encoded canonically', function (): void {
    [, $responses, $raw] = drive(
        ['{"op":"reset","case":0}'],
        fn () => Value::record(['b' => Value::string('é/'), 'a' => Value::null()]),
        fn (Value $a) => $a,
    );
    assert_same(true, $responses[0]['ok']);
    assert_same('{"ok":true,"observation":{"type":"record","value":[["a",{"type":"null"}],["b",{"type":"string","value":"é/"}]]}}' . "\n", $raw);
});

test('whitespace-only lines produce no response', function (): void {
    [$reset, $step] = counter_callbacks();
    $in = fopen('php://memory', 'w+');
    $out = fopen('php://memory', 'w+');
    fwrite($in, "  \t\n\r\n");
    rewind($in);
    assert_same(0, Driver::run($reset, $step, $in, $out));
    rewind($out);
    assert_same('', (string) stream_get_contents($out));
});

/** Stream that accepts at most $limit bytes in total, then reports 0 bytes written. */
final class ShortWriteStream
{
    public static int $limit = 0;
    /** @var resource|null */
    public $context;
    private int $written = 0;

    public function stream_open(string $path, string $mode, int $options, ?string &$opened): bool
    {
        $this->written = 0;
        return true;
    }

    public function stream_write(string $data): int
    {
        $n = max(0, min(strlen($data), self::$limit - $this->written));
        $this->written += $n;
        return $n;
    }

    public function stream_flush(): bool
    {
        return true;
    }
}

test('short write to the output stops the driver with 1', function (): void {
    [$reset, $step] = counter_callbacks();
    if (!in_array('idealis-short', stream_get_wrappers(), true)) {
        stream_wrapper_register('idealis-short', ShortWriteStream::class);
    }
    ShortWriteStream::$limit = 5;
    $in = fopen('php://memory', 'w+');
    fwrite($in, "{\"op\":\"reset\",\"case\":0}\n{\"op\":\"reset\",\"case\":1}\n");
    rewind($in);
    $out = fopen('idealis-short://out', 'w');
    assert_same(1, Driver::run($reset, $step, $in, $out));
});
