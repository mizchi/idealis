use strict;
use warnings;
use utf8;
use Test::More;
use File::Spec ();
use FindBin ();
use JSON::PP ();
use Math::BigInt ();
use Idealis::Value qw(:all);

my $J = JSON::PP->new->utf8->canonical;
sub enc { $J->encode($_[0]) }

subtest 'null / bool' => sub {
  is enc(vnull()), '{"type":"null"}';
  is enc(vbool(1)), '{"type":"bool","value":true}';
  is enc(vbool(0)), '{"type":"bool","value":false}';
  is enc(vbool('')), '{"type":"bool","value":false}';
  is as_bool(vbool(1)), 1;
  is as_bool(vbool(0)), 0;
};

subtest 'canonical ints' => sub {
  is enc(vint(42)), '{"type":"int","value":"42"}';
  is enc(vint(-7)), '{"type":"int","value":"-7"}';
  is enc(vint(0)), '{"type":"int","value":"0"}';
  is enc(vint('9007199254740993123456789')),
    '{"type":"int","value":"9007199254740993123456789"}';
  is enc(vint(Math::BigInt->new('-123456789012345678901234567890'))),
    '{"type":"int","value":"-123456789012345678901234567890"}';
  # a value later used in numeric context is still emitted as a string
  # by encode_canonical / the Driver (canonicalize makes fresh strings)
  my $v = vint(5); my $x = $v->{value} + 1;
  is encode_canonical($v), '{"type":"int","value":"5"}';
  for my $bad (1.5, '1.0', '+1', '-0', '01', ' 1', "1\n", '1e3', 1e20, '', 'abc', undef, [], Math::BigInt->bnan) {
    my $label = defined $bad ? (ref $bad ? ref($bad) . " $bad" : "'$bad'") : 'undef';
    ok !eval { vint($bad); 1 }, "rejects $label";
  }
  is as_int(vint(12)), '12';
};

subtest 'string / bytes' => sub {
  is enc(vstring('héllo')), '{"type":"string","value":"héllo"}' =~ s/é/\xc3\xa9/r;
  is enc(vstring(42)), '{"type":"string","value":"42"}', 'number stringified';
  is enc(vbytes("\x00\xff\xAB")), '{"type":"bytes","value":"00ffab"}';
  is as_bytes(vbytes("\x01\x02")), "\x01\x02";
  ok !eval { vbytes("\x{100}"); 1 }, 'wide char rejected';
  ok !eval { vstring("\x{D800}"); 1 }, 'surrogate rejected';
};

subtest 'record ordering' => sub {
  my $r = vrecord({b => vint(2), a => vnull(), "😀" => vbool(0), '' => vstring('e')});
  is_deeply [map { $_->[0] } @{$r->{value}}], ['', 'a', 'b', "😀"];
  ok !eval { vrecord([['a', vnull()], ['a', vnull()]]); 1 }, 'duplicate field rejected';
  is_deeply to_native($r), {'' => 'e', a => undef, b => 2, "😀" => 0};
};

subtest 'list / set / map' => sub {
  is enc(vlist(vint(2), vint(1))), '{"type":"list","value":[{"type":"int","value":"2"},{"type":"int","value":"1"}]}';
  is enc(vset([vint(2), vint(1), vint(2)])),
    '{"type":"set","value":[{"type":"int","value":"1"},{"type":"int","value":"2"}]}';
  my $m = vmap([[vstring('x'), vnull()], [vint(-2), vlist()]]);
  is enc($m), '{"type":"map","value":[[{"type":"int","value":"-2"},{"type":"list","value":[]}],[{"type":"string","value":"x"},{"type":"null"}]]}';
  ok !eval { vmap([[vint(1), vnull()], [vint(1), vnull()]]); 1 }, 'duplicate key rejected';
  ok !eval { vlist(3); 1 }, 'untagged element rejected';
};

subtest 'to_native' => sub {
  is to_native(vint(42)), 42;
  my $big = to_native(vint('123456789012345678901234567890'));
  isa_ok $big, 'Math::BigInt';
  is "$big", '123456789012345678901234567890';
  is to_native(vbytes("ab")), 'ab';
  is_deeply to_native(vlist(vint(1), vstring('x'), vnull())), [1, 'x', undef];
  is_deeply to_native(vmap([[vint(1), vbool(1)]])), [[1, 1]];
};

subtest 'wire scalars must be JSON strings' => sub {
  my $D = JSON::PP->new->utf8;
  for my $json (
    '{"type":"int","value":1}',
    '{"type":"int","value":-7}',
    '{"type":"string","value":1}',
    '{"type":"string","value":1.5}',
    '{"type":"bytes","value":0}',
    '{"type":"bytes","value":12}',
    '{"type":"model-value","value":1}',
    '{"type":"record","value":[[1,{"type":"null"}]]}',
    '{"type":"list","value":[{"type":"int","value":2}]}',
    '{"type":"map","value":[[{"type":"int","value":1},{"type":"null"}]]}',
  ) {
    ok !eval { canonicalize_wire($D->decode($json)); 1 }, "wire rejects $json";
  }
  is enc(canonicalize_wire($D->decode('{"type":"int","value":"1"}'))), '{"type":"int","value":"1"}';
  # a decoded string later used in numeric context is still a JSON string
  my $v = $D->decode('{"type":"string","value":"12"}');
  my $n = $v->{value} + 0;
  is enc(canonicalize_wire($v)), '{"type":"string","value":"12"}', 'numified string accepted';
  # hand-built observations keep accepting Perl numbers
  is enc(canonicalize({type => 'int', value => 5})), '{"type":"int","value":"5"}';
  is enc(canonicalize({type => 'string', value => 5})), '{"type":"string","value":"5"}';
  is enc(canonicalize({type => 'record', value => [[1, vnull()]]})), '{"type":"record","value":[["1",{"type":"null"}]]}';
};

subtest 'shared fixture fixtures/portable-values.json' => sub {
  my $path = File::Spec->catfile($FindBin::Bin, '..', '..', '..', 'fixtures', 'portable-values.json');
  ok(-f $path, "fixture exists at $path") or BAIL_OUT("shared fixture not found: $path");
  open my $fh, '<:raw', $path or die $!;
  my $fx = JSON::PP->new->utf8->decode(do { local $/; <$fh> });
  for my $c (@{$fx->{valid}}) {
    is enc(canonicalize_wire($c->{input})), Encode::encode('UTF-8', $c->{canonical}), "valid: $c->{name}";
  }
  for my $c (@{$fx->{invalid}}) {
    my $ok = eval {
      my $in = exists $c->{input} ? $c->{input} : JSON::PP->new->utf8->decode($c->{json});
      canonicalize_wire($in); 1;
    };
    ok !$ok, "invalid: $c->{name}";
  }
};

done_testing;
