<?php

declare(strict_types=1);

use Idealis\InvalidValue;
use Idealis\Value;

test('scalar constructors encode tagged JSON', function (): void {
    assert_same('{"type":"null"}', Value::null()->encode());
    assert_same('{"type":"bool","value":true}', Value::bool(true)->encode());
    assert_same('{"type":"string","value":"a/é\n"}', Value::string("a/é\n")->encode());
    assert_same('{"type":"bytes","value":"00ff"}', Value::bytes("\x00\xff")->encode());
    assert_same('{"type":"model-value","value":"p_1"}', Value::modelValue('p_1')->encode());
});

test('int accepts PHP int and canonical decimal strings', function (): void {
    assert_same('{"type":"int","value":"42"}', Value::int(42)->encode());
    assert_same('{"type":"int","value":"-7"}', Value::int(-7)->encode());
    assert_same('{"type":"int","value":"0"}', Value::int(0)->encode());
    assert_same((string) PHP_INT_MIN, Value::int(PHP_INT_MIN)->value);
    assert_same('9007199254740993123456789', Value::int('9007199254740993123456789')->value);
});

test('int rejects non-canonical strings and floats', function (): void {
    foreach (['+1', '-0', '01', '00', '', '-', '1.0', '1e3', ' 1', "1\n", '0x1'] as $bad) {
        assert_throws(InvalidValue::class, fn () => Value::int($bad), var_export($bad, true));
    }
    assert_throws(\TypeError::class, fn () => Value::int(1.5));
});

test('record sorts fields by UTF-8 bytes', function (): void {
    $value = Value::record(['b' => Value::int(2), '😀' => Value::bool(false), '' => Value::null(), 'a' => Value::int(1)]);
    assert_same(
        '{"type":"record","value":[["",{"type":"null"}],["a",{"type":"int","value":"1"}],["b",{"type":"int","value":"2"}],["😀",{"type":"bool","value":false}]]}',
        $value->encode(),
    );
});

test('set sorts by canonical JSON and removes duplicates', function (): void {
    $value = Value::set([Value::int(2), Value::int(1), Value::int(2)]);
    assert_same('{"type":"set","value":[{"type":"int","value":"1"},{"type":"int","value":"2"}]}', $value->encode());
});

test('map sorts by key and rejects duplicate keys', function (): void {
    $value = Value::map([[Value::string('x'), Value::null()], [Value::int(-2), Value::list([])]]);
    assert_same(
        '{"type":"map","value":[[{"type":"int","value":"-2"},{"type":"list","value":[]}],[{"type":"string","value":"x"},{"type":"null"}]]}',
        $value->encode(),
    );
    assert_throws(InvalidValue::class, fn () => Value::map([[Value::int(1), Value::null()], [Value::int(1), Value::bool(true)]]));
});

test('record casts PHP integer keys back to strings', function (): void {
    assert_same('{"type":"record","value":[["1",{"type":"null"}]]}', Value::record(['1' => Value::null()])->encode());
});

test('list keeps order', function (): void {
    assert_same(
        '{"type":"list","value":[{"type":"int","value":"2"},{"type":"int","value":"1"}]}',
        Value::list([Value::int(2), Value::int(1)])->encode(),
    );
});

test('invalid constructor inputs are rejected', function (): void {
    assert_throws(InvalidValue::class, fn () => Value::string("\xff"));
    assert_throws(InvalidValue::class, fn () => Value::modelValue('1abc'));
    assert_throws(InvalidValue::class, fn () => Value::modelValue(''));
    assert_throws(InvalidValue::class, fn () => Value::list([1]));
    assert_throws(InvalidValue::class, fn () => Value::record(['a' => 1]));
});

test('from converts native PHP values', function (): void {
    assert_same('{"type":"null"}', Value::from(null)->encode());
    assert_same('{"type":"int","value":"3"}', Value::from(3)->encode());
    assert_same('{"type":"string","value":"inc"}', Value::from('inc')->encode());
    assert_same(
        '{"type":"list","value":[{"type":"bool","value":true},{"type":"record","value":[["k",{"type":"int","value":"1"}]]}]}',
        Value::from([true, ['k' => 1]])->encode(),
    );
    assert_throws(InvalidValue::class, fn () => Value::from(1.5));
});

test('toNative decodes portable values', function (): void {
    assert_same(null, Value::null()->toNative());
    assert_same(42, Value::int('42')->toNative());
    assert_same('9007199254740993123456789', Value::int('9007199254740993123456789')->toNative());
    assert_same("\x00\xff", Value::bytes("\x00\xff")->toNative());
    assert_same(['a' => 1, 'b' => [true]], Value::record(['b' => Value::list([Value::bool(true)]), 'a' => Value::int(1)])->toNative());
    assert_same([1, 2], Value::set([Value::int(2), Value::int(1)])->toNative());
    assert_same([['x', null]], Value::map([[Value::string('x'), Value::null()]])->toNative());
});

test('fromJson accepts and canonicalizes shared fixture values', function (): void {
    $fixture = json_decode((string) file_get_contents(__DIR__ . '/../../../fixtures/portable-values.json'), false, 512, JSON_THROW_ON_ERROR);
    foreach ($fixture->valid as $case) {
        assert_same($case->canonical, Value::fromJson($case->input)->encode(), $case->name);
        assert_same($case->canonical, Value::decode(json_encode($case->input, JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE))->encode(), $case->name);
    }
});

test('fromJson rejects shared fixture invalid values', function (): void {
    $fixture = json_decode((string) file_get_contents(__DIR__ . '/../../../fixtures/portable-values.json'), false, 512, JSON_THROW_ON_ERROR);
    foreach ($fixture->invalid as $case) {
        $json = isset($case->json) ? $case->json : json_encode($case->input, JSON_THROW_ON_ERROR);
        assert_throws(InvalidValue::class, fn () => Value::decode($json), $case->name);
    }
});

test('fromJson rejects wrong payload types', function (): void {
    foreach ([
        '{"type":"int","value":1}',
        '{"type":"bool","value":"true"}',
        '{"type":"bytes","value":"0"}',
        '{"type":"list","value":{}}',
        '{"type":"record","value":[["a"]]}',
        '{"value":"x"}',
        '[]',
        '"x"',
    ] as $json) {
        assert_throws(InvalidValue::class, fn () => Value::decode($json), $json);
    }
});

test('equals compares canonical form', function (): void {
    assert_true(Value::set([Value::int(1), Value::int(2)])->equals(Value::set([Value::int(2), Value::int(1)])));
    assert_true(!Value::int(1)->equals(Value::string('1')));
});
