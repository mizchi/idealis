<?php

declare(strict_types=1);

require_once __DIR__ . '/../autoload.php';

/** @var list<array{string, callable}> */
$GLOBALS['idealis_tests'] = [];

function test(string $name, callable $body): void
{
    $GLOBALS['idealis_tests'][] = [$name, $body];
}

final class AssertionFailed extends \Exception
{
}

function assert_same(mixed $expected, mixed $actual, string $message = ''): void
{
    if ($expected !== $actual) {
        throw new AssertionFailed(sprintf(
            "%sexpected %s, got %s",
            $message === '' ? '' : $message . ': ',
            var_export($expected, true),
            var_export($actual, true),
        ));
    }
}

function assert_true(bool $condition, string $message = 'expected true'): void
{
    if (!$condition) {
        throw new AssertionFailed($message);
    }
}

/** @param class-string<\Throwable> $class */
function assert_throws(string $class, callable $body, string $message = ''): void
{
    try {
        $body();
    } catch (\Throwable $e) {
        if ($e instanceof $class) {
            return;
        }
        throw new AssertionFailed(sprintf('%sexpected %s, got %s: %s', $message === '' ? '' : $message . ': ', $class, get_class($e), $e->getMessage()));
    }
    throw new AssertionFailed(($message === '' ? '' : $message . ': ') . "expected {$class} to be thrown");
}

function run_tests(): int
{
    $failed = 0;
    foreach ($GLOBALS['idealis_tests'] as [$name, $body]) {
        try {
            $body();
            fwrite(STDOUT, "ok   {$name}\n");
        } catch (\Throwable $e) {
            $failed++;
            fwrite(STDOUT, "FAIL {$name}\n     " . get_class($e) . ': ' . $e->getMessage() . "\n");
        }
    }
    $total = count($GLOBALS['idealis_tests']);
    fwrite(STDOUT, sprintf("%d passed, %d failed\n", $total - $failed, $failed));
    return $failed === 0 ? 0 : 1;
}
