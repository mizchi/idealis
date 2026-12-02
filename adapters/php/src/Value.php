<?php

declare(strict_types=1);

namespace Idealis;

/**
 * portable value (tagged JSON) の immutable な表現。
 *
 * 生成時に検証と正規化 (record の field 順、set の重複除去と順序、map の key 順) を済ませる。
 * `$value` の中身は型ごとに次の形を持つ。
 *  - null: null / bool: bool
 *  - int: 正規の十進文字列 / string: UTF-8 文字列 / bytes: 小文字 hex / model-value: 識別子
 *  - list, set: list<Value>
 *  - record: list<array{string, Value}>
 *  - map: list<array{Value, Value}>
 */
final class Value
{
    private const JSON_FLAGS = JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_LINE_TERMINATORS | JSON_THROW_ON_ERROR;

    private ?string $canonical = null;

    private function __construct(
        public readonly string $type,
        public readonly mixed $value,
    ) {
    }

    public static function null(): self
    {
        return new self('null', null);
    }

    public static function bool(bool $value): self
    {
        return new self('bool', $value);
    }

    /** PHP の int か、正規の十進文字列 (`0` または先頭ゼロのない符号付き) を受け付ける。 */
    public static function int(int|string $value): self
    {
        if (is_int($value)) {
            return new self('int', (string) $value);
        }
        if (preg_match('/\A(?:0|-?[1-9][0-9]*)\z/', $value) !== 1) {
            throw new InvalidValue(sprintf('int must be a canonical decimal string, got %s', json_encode($value, JSON_INVALID_UTF8_SUBSTITUTE)));
        }
        return new self('int', $value);
    }

    public static function string(string $value): self
    {
        if (preg_match('//u', $value) !== 1) {
            throw new InvalidValue('string must be valid UTF-8');
        }
        return new self('string', $value);
    }

    /** 生のバイト列を受け取り、小文字 hex で保持する。 */
    public static function bytes(string $raw): self
    {
        return new self('bytes', bin2hex($raw));
    }

    /** 小文字の偶数桁 hex を受け取る。 */
    public static function bytesHex(string $hex): self
    {
        if (preg_match('/\A(?:[0-9a-f]{2})*\z/', $hex) !== 1) {
            throw new InvalidValue('bytes must be lowercase even-length hex');
        }
        return new self('bytes', $hex);
    }

    public static function modelValue(string $name): self
    {
        if (preg_match('/\A[A-Za-z_][A-Za-z0-9_]*\z/', $name) !== 1) {
            throw new InvalidValue(sprintf('invalid model value name %s', json_encode($name, JSON_INVALID_UTF8_SUBSTITUTE)));
        }
        return new self('model-value', $name);
    }

    /** @param iterable<mixed> $items */
    public static function list(iterable $items): self
    {
        return new self('list', self::values($items, 'list'));
    }

    /** @param iterable<string|int, mixed> $fields field 名 => Value。PHP が整数化した key は文字列へ戻す。 */
    public static function record(iterable $fields): self
    {
        $pairs = [];
        foreach ($fields as $name => $value) {
            $pairs[] = [(string) $name, self::expect($value, 'record field')];
        }
        return self::recordFromPairs($pairs);
    }

    /** @param iterable<mixed> $items */
    public static function set(iterable $items): self
    {
        $unique = [];
        foreach (self::values($items, 'set') as $item) {
            $unique[$item->encode()] = $item;
        }
        ksort($unique, SORT_STRING);
        return new self('set', array_values($unique));
    }

    /** @param iterable<mixed> $entries `[key Value, value Value]` の列 */
    public static function map(iterable $entries): self
    {
        $sorted = [];
        foreach ($entries as $entry) {
            if (!is_array($entry) || !array_is_list($entry) || count($entry) !== 2) {
                throw new InvalidValue('map entry must be [key, value]');
            }
            $key = self::expect($entry[0], 'map key');
            $encoded = $key->encode();
            if (array_key_exists($encoded, $sorted)) {
                throw new InvalidValue("duplicate map key {$encoded}");
            }
            $sorted[$encoded] = [$key, self::expect($entry[1], 'map value')];
        }
        ksort($sorted, SORT_STRING);
        return new self('map', array_values($sorted));
    }

    /**
     * PHP のネイティブ値から変換する。null / bool / int / string / Value、
     * list 配列は list、連想配列は record になる。float は拒否する。
     */
    public static function from(mixed $native): self
    {
        return match (true) {
            $native instanceof self => $native,
            $native === null => self::null(),
            is_bool($native) => self::bool($native),
            is_int($native) => self::int($native),
            is_string($native) => self::string($native),
            is_array($native) && array_is_list($native) => self::list(array_map(self::from(...), $native)),
            is_array($native) => self::record(array_map(self::from(...), $native)),
            default => throw new InvalidValue(sprintf('cannot convert %s to a portable value', get_debug_type($native))),
        };
    }

    /** tagged JSON の文字列を厳密に検証して読み込む。 */
    public static function decode(string $json): self
    {
        try {
            $data = json_decode($json, false, 512, JSON_THROW_ON_ERROR);
        } catch (\JsonException $e) {
            throw new InvalidValue('invalid JSON: ' . $e->getMessage(), 0, $e);
        }
        return self::fromJson($data);
    }

    /**
     * json_decode 済みの tagged JSON (stdClass、または連想配列) を厳密に検証して読み込む。
     */
    public static function fromJson(mixed $json): self
    {
        if ($json instanceof \stdClass) {
            $fields = get_object_vars($json);
        } elseif (is_array($json) && $json !== [] && !array_is_list($json)) {
            $fields = $json;
        } else {
            throw new InvalidValue('value must be a JSON object');
        }
        $type = $fields['type'] ?? null;
        if (!is_string($type)) {
            throw new InvalidValue('value.type must be a string');
        }
        $extra = array_diff(array_map('strval', array_keys($fields)), $type === 'null' ? ['type'] : ['type', 'value']);
        if ($extra !== []) {
            throw new InvalidValue(sprintf('unexpected field %s in %s value', json_encode(array_values($extra)[0]), $type));
        }
        if ($type === 'null') {
            return self::null();
        }
        if (!array_key_exists('value', $fields)) {
            throw new InvalidValue("{$type} value requires value");
        }
        $payload = $fields['value'];
        switch ($type) {
            case 'bool':
                if (!is_bool($payload)) {
                    throw new InvalidValue('bool value must be true or false');
                }
                return self::bool($payload);
            case 'int':
                if (!is_string($payload)) {
                    throw new InvalidValue('int value must be a decimal string');
                }
                return self::int($payload);
            case 'string':
                if (!is_string($payload)) {
                    throw new InvalidValue('string value must be a string');
                }
                return self::string($payload);
            case 'bytes':
                if (!is_string($payload)) {
                    throw new InvalidValue('bytes value must be a hex string');
                }
                return self::bytesHex($payload);
            case 'model-value':
                if (!is_string($payload)) {
                    throw new InvalidValue('model-value value must be a string');
                }
                return self::modelValue($payload);
            case 'list':
                return self::list(array_map(self::fromJson(...), self::jsonArray($payload, 'list')));
            case 'set':
                return self::set(array_map(self::fromJson(...), self::jsonArray($payload, 'set')));
            case 'record':
                $pairs = [];
                foreach (self::jsonArray($payload, 'record') as $pair) {
                    $pair = self::jsonArray($pair, 'record field');
                    if (count($pair) !== 2 || !is_string($pair[0])) {
                        throw new InvalidValue('record field must be [string, value]');
                    }
                    $pairs[] = [self::string($pair[0])->value, self::fromJson($pair[1])];
                }
                return self::recordFromPairs($pairs);
            case 'map':
                $entries = [];
                foreach (self::jsonArray($payload, 'map') as $entry) {
                    $entry = self::jsonArray($entry, 'map entry');
                    if (count($entry) !== 2) {
                        throw new InvalidValue('map entry must be [key, value]');
                    }
                    $entries[] = [self::fromJson($entry[0]), self::fromJson($entry[1])];
                }
                return self::map($entries);
            default:
                throw new InvalidValue(sprintf('unknown value type %s', json_encode($type, JSON_INVALID_UTF8_SUBSTITUTE)));
        }
    }

    /** json_encode に渡せる tagged JSON の構造 (正規化済み)。 */
    public function toJson(): array
    {
        return match ($this->type) {
            'null' => ['type' => 'null'],
            'list', 'set' => ['type' => $this->type, 'value' => array_map(static fn (self $v) => $v->toJson(), $this->value)],
            'record' => ['type' => 'record', 'value' => array_map(static fn (array $p) => [$p[0], $p[1]->toJson()], $this->value)],
            'map' => ['type' => 'map', 'value' => array_map(static fn (array $p) => [$p[0]->toJson(), $p[1]->toJson()], $this->value)],
            default => ['type' => $this->type, 'value' => $this->value],
        };
    }

    /** canonical JSON (空白なし、field 順は type, value)。 */
    public function encode(): string
    {
        return $this->canonical ??= json_encode($this->toJson(), self::JSON_FLAGS);
    }

    public function equals(self $other): bool
    {
        return $this->encode() === $other->encode();
    }

    /**
     * PHP のネイティブ値へ変換する。
     * int は PHP int に収まれば int、収まらなければ十進文字列。bytes は生のバイト列。
     * record は連想配列、list / set は list 配列、map は `[key, value]` の list 配列。
     * model-value は名前の文字列。
     */
    public function toNative(): mixed
    {
        return match ($this->type) {
            'null', 'bool', 'string', 'model-value' => $this->value,
            'int' => (string) (int) $this->value === $this->value ? (int) $this->value : $this->value,
            'bytes' => (string) hex2bin($this->value),
            'list', 'set' => array_map(static fn (self $v) => $v->toNative(), $this->value),
            'record' => array_combine(
                array_map(static fn (array $p) => $p[0], $this->value),
                array_map(static fn (array $p) => $p[1]->toNative(), $this->value),
            ),
            'map' => array_map(static fn (array $p) => [$p[0]->toNative(), $p[1]->toNative()], $this->value),
        };
    }

    /** @param list<array{string, Value}> $pairs */
    private static function recordFromPairs(array $pairs): self
    {
        $sorted = [];
        foreach ($pairs as [$name, $value]) {
            self::string($name);
            if (array_key_exists($name, $sorted)) {
                throw new InvalidValue(sprintf('duplicate record field %s', json_encode($name)));
            }
            $sorted[$name] = [$name, $value];
        }
        ksort($sorted, SORT_STRING);
        return new self('record', array_values($sorted));
    }

    /**
     * @param iterable<mixed> $items
     * @return list<Value>
     */
    private static function values(iterable $items, string $context): array
    {
        $values = [];
        foreach ($items as $item) {
            $values[] = self::expect($item, "{$context} item");
        }
        return $values;
    }

    private static function expect(mixed $value, string $context): self
    {
        if (!$value instanceof self) {
            throw new InvalidValue(sprintf('%s must be %s, got %s', $context, self::class, get_debug_type($value)));
        }
        return $value;
    }

    /** @return list<mixed> */
    private static function jsonArray(mixed $value, string $context): array
    {
        if (!is_array($value) || !array_is_list($value)) {
            throw new InvalidValue("{$context} must be a JSON array");
        }
        return $value;
    }
}
