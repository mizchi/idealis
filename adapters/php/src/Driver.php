<?php

declare(strict_types=1);

namespace Idealis;

/**
 * idealis の標準入出力 Driver プロトコル (docs/stdio-driver.md) の要求ループ。
 *
 * Driver は期待値を計算しない。reset / step で SUT を動かし、観測を portable value で返すだけ。
 */
final class Driver
{
    public const PROTOCOL = 'idealis.stdio-driver';
    public const VERSION = 1;

    private const JSON_FLAGS = JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_LINE_TERMINATORS | JSON_INVALID_UTF8_SUBSTITUTE;

    /**
     * stdin の EOF まで要求を処理する。正常に EOF へ達したら 0、出力に書けなければ (部分書き込みを含む) 1 を返す。空白のみの行は読み飛ばす。
     *
     * @param callable(): Value $reset SUT を初期状態へ完全に戻し、初期観測を返す
     * @param callable(Value): Value $step action を SUT に適用し、観測を返す
     * @param resource $in
     * @param resource $out
     */
    public static function run(callable $reset, callable $step, $in = STDIN, $out = STDOUT): int
    {
        while (($line = fgets($in)) !== false) {
            if (trim($line, " \t\r\n") === '') {
                continue;
            }
            $line = rtrim($line, "\r\n");
            $response = self::handle($line, $reset, $step);
            $encoded = json_encode($response, self::JSON_FLAGS);
            if ($encoded === false) {
                $encoded = json_encode(['ok' => false, 'error' => 'failed to encode response: ' . json_last_error_msg()], self::JSON_FLAGS);
            }
            $payload = $encoded . "\n";
            $n = fwrite($out, $payload);
            if ($n !== strlen($payload) || !fflush($out)) {
                return 1;
            }
        }
        return 0;
    }

    /** @return array<string, mixed> */
    private static function handle(string $line, callable $reset, callable $step): array
    {
        try {
            $request = json_decode($line, false, 512, JSON_THROW_ON_ERROR);
            if (!$request instanceof \stdClass) {
                return self::failure('request must be a JSON object');
            }
            $op = $request->op ?? null;
            switch ($op) {
                case 'hello':
                    $protocol = $request->protocol ?? null;
                    $version = $request->version ?? null;
                    if ($protocol !== self::PROTOCOL) {
                        return self::failure(sprintf('unsupported protocol %s', json_encode($protocol, self::JSON_FLAGS)));
                    }
                    if ($version !== self::VERSION) {
                        return self::failure(sprintf('unsupported version %s (driver speaks %d)', json_encode($version, self::JSON_FLAGS), self::VERSION));
                    }
                    return ['ok' => true, 'version' => self::VERSION];
                case 'reset':
                    return ['ok' => true, 'observation' => self::observation($reset(), 'reset')];
                case 'step':
                    if (!property_exists($request, 'action')) {
                        return self::failure('step requires action');
                    }
                    $action = Value::fromJson($request->action);
                    return ['ok' => true, 'observation' => self::observation($step($action), 'step')];
                case 'end':
                case 'bye':
                    return ['ok' => true];
                default:
                    return self::failure(sprintf('unknown op %s', json_encode($op, self::JSON_FLAGS)));
            }
        } catch (\Throwable $e) {
            return self::failure(get_class($e) . ': ' . $e->getMessage());
        }
    }

    /** @return array<string, mixed> */
    private static function observation(mixed $value, string $op): array
    {
        if (!$value instanceof Value) {
            throw new \UnexpectedValueException(sprintf('%s callback must return %s, got %s', $op, Value::class, get_debug_type($value)));
        }
        return $value->toJson();
    }

    /** @return array{ok: false, error: string} */
    private static function failure(string $message): array
    {
        return ['ok' => false, 'error' => $message];
    }
}
