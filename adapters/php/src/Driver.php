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
     * @param (callable(list<list<Value>>, int): list<array<string, mixed>>)|null $run
     *        並行実行 (op run)。各 process の action 列を同時に実行し、event の配列を返す。
     *        多くの場合 Driver::runForked() に委ねる。省略すると run 要求は ok:false になる
     */
    public static function run(callable $reset, callable $step, $in = STDIN, $out = STDOUT, ?callable $run = null): int
    {
        while (($line = fgets($in)) !== false) {
            if (trim($line, " \t\r\n") === '') {
                continue;
            }
            $line = rtrim($line, "\r\n");
            $response = self::handle($line, $reset, $step, $run);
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
    private static function handle(string $line, callable $reset, callable $step, ?callable $run = null): array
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
                case 'run':
                    if ($run === null) {
                        return self::failure('this driver does not support run (no run callback)');
                    }
                    $case = $request->case ?? null;
                    if (!is_int($case) || $case < 0) {
                        return self::failure('run requires a non-negative integer case');
                    }
                    $processes = $request->processes ?? null;
                    if (!is_array($processes)) {
                        return self::failure('run requires processes: a list of action lists');
                    }
                    $decoded = [];
                    foreach ($processes as $actions) {
                        if (!is_array($actions)) {
                            return self::failure('run requires processes: a list of action lists');
                        }
                        $decoded[] = array_map(static fn (mixed $a): Value => Value::fromJson($a), array_values($actions));
                    }
                    $events = $run($decoded, $case);
                    if (!is_array($events)) {
                        throw new \UnexpectedValueException('run callback must return a list of events');
                    }
                    return ['ok' => true, 'events' => array_map(self::event(...), array_values($events))];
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

    /** @return array<string, mixed> */
    private static function event(mixed $event): array
    {
        if (!is_array($event)) {
            throw new \UnexpectedValueException('run event must be an array');
        }
        foreach (['process', 'index'] as $key) {
            if (!is_int($event[$key] ?? null) || $event[$key] < 0) {
                throw new \UnexpectedValueException(sprintf('run event %s must be a non-negative int', $key));
            }
        }
        $kind = $event['kind'] ?? null;
        $at = $event['at'] ?? null;
        if (is_int($at)) {
            $at = (string) $at;
        }
        if (!is_string($at) || preg_match('/\A-?[0-9]+\z/', $at) !== 1) {
            throw new \UnexpectedValueException('run event at must be an integer or a decimal string');
        }
        $out = ['process' => $event['process'], 'index' => $event['index'], 'kind' => $kind, 'at' => $at];
        if ($kind === 'return') {
            $out['observation'] = self::observation($event['observation'] ?? null, 'run');
        } elseif ($kind !== 'invoke') {
            throw new \UnexpectedValueException('run event kind must be invoke or return');
        }
        return $out;
    }

    /**
     * 各 process の action 列を pcntl_fork した子プロセスで同時に実行し、op run の event を返す。
     *
     * 子は全員が揃ってから一斉に始める。$call は子プロセスで呼ばれるので、SUT の状態は
     * プロセス間で共有される場所 (ファイル、DB、サーバー) に置き、接続は $call の中で開く。
     * 子は SIGKILL で自分を終えるため、shutdown 関数やデストラクタは子では走らない。
     * $call が例外を投げたら、どの process かを含む例外を投げる。
     *
     * @param list<list<Value>> $processes
     * @param callable(Value, int, int): Value $call ($action, $process, $index) => 観測
     * @return list<array<string, mixed>>
     */
    public static function runForked(array $processes, callable $call): array
    {
        if (!function_exists('pcntl_fork') || !function_exists('posix_kill')) {
            throw new \RuntimeException('runForked needs the pcntl and posix extensions');
        }
        $barrier = self::socketPair();
        $children = [];
        foreach ($processes as $p => $actions) {
            [$read, $write] = self::socketPair();
            $pid = pcntl_fork();
            if ($pid === -1) {
                throw new \RuntimeException('pcntl_fork failed');
            }
            if ($pid === 0) {
                fclose($barrier[1]);
                fclose($read);
                // 子の echo が stdout のプロトコルに混ざらないよう stderr へ流す。
                ob_start(static function (string $buffer): string {
                    fwrite(STDERR, $buffer);
                    return '';
                }, 1);
                fread($barrier[0], 1); // 親が barrier を閉じるまで待つ
                try {
                    foreach (array_values($actions) as $i => $action) {
                        $invoke = hrtime(true);
                        $observation = self::observation($call($action, $p, $i), 'run');
                        $return = hrtime(true);
                        self::send($write, ['process' => $p, 'index' => $i, 'kind' => 'invoke', 'at' => (string) $invoke]);
                        self::send($write, ['process' => $p, 'index' => $i, 'kind' => 'return', 'at' => (string) $return, 'observation' => $observation]);
                    }
                    self::send($write, ['done' => true]);
                } catch (\Throwable $e) {
                    self::send($write, ['error' => get_class($e) . ': ' . $e->getMessage()]);
                }
                fclose($write);
                ob_end_flush();
                posix_kill(getmypid(), SIGKILL);
            }
            fclose($write);
            $children[$p] = [$pid, $read];
        }
        fclose($barrier[0]);
        fclose($barrier[1]); // 全員を一斉に始める
        $events = [];
        $errors = [];
        foreach ($children as $p => [$pid, $read]) {
            $done = false;
            while (($line = fgets($read)) !== false) {
                $message = json_decode($line, false, 512, JSON_THROW_ON_ERROR);
                if (isset($message->error)) {
                    $errors[] = sprintf('process %d: %s', $p, $message->error);
                } elseif (isset($message->done)) {
                    $done = true;
                } else {
                    $event = ['process' => $message->process, 'index' => $message->index, 'kind' => $message->kind, 'at' => $message->at];
                    if (isset($message->observation)) {
                        $event['observation'] = Value::fromJson($message->observation);
                    }
                    $events[] = $event;
                }
            }
            fclose($read);
            pcntl_waitpid($pid, $status);
            if (!$done && !isset($errors[0])) {
                $errors[] = sprintf('process %d ended before it finished its actions', $p);
            }
        }
        if ($errors !== []) {
            throw new \RuntimeException(implode('; ', $errors));
        }
        return $events;
    }

    /** @return array{resource, resource} */
    private static function socketPair(): array
    {
        $pair = stream_socket_pair(STREAM_PF_UNIX, STREAM_SOCK_STREAM, STREAM_IPPROTO_IP);
        if ($pair === false) {
            throw new \RuntimeException('stream_socket_pair failed');
        }
        return $pair;
    }

    /**
     * @param resource $stream
     * @param array<string, mixed> $message
     */
    private static function send($stream, array $message): void
    {
        $line = json_encode($message, self::JSON_FLAGS | JSON_THROW_ON_ERROR) . "\n";
        for ($written = 0; $written < strlen($line); $written += $n) {
            $n = fwrite($stream, substr($line, $written));
            if ($n === false || $n === 0) {
                throw new \RuntimeException('cannot write to the parent');
            }
        }
    }

    /** @return array{ok: false, error: string} */
    private static function failure(string $message): array
    {
        return ['ok' => false, 'error' => $message];
    }
}
