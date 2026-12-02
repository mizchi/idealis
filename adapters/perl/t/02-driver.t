use strict;
use warnings;
use Test::More;
use JSON::PP ();
use Idealis::Driver ();
use Idealis::Value qw(vint vstring as_string);

my $J = JSON::PP->new->utf8->canonical;

# Feed scripted request lines, return decoded responses.
sub drive {
  my ($cb, @reqs) = @_;
  my $input = join '', map { (ref $_ ? $J->encode($_) : $_) . "\n" } @reqs;
  open my $in, '<', \$input or die $!;
  my $output = '';
  open my $out, '>', \$output or die $!;
  my $n = Idealis::Driver::run(%$cb, in => $in, out => $out);
  close $out;
  my @lines = split /\n/, $output;
  return ($n, [map { $J->decode($_) } @lines], \@lines);
}

my @calls;
my $n = 0;
my %cb = (
  reset => sub { push @calls, ['reset', @_]; $n = 0; vint($n) },
  step  => sub {
    my ($a, $case, $index) = @_;
    push @calls, ['step', as_string($a), $case, $index];
    my $name = as_string($a);
    die "boom\n" if $name eq 'boom';
    return 3 if $name eq 'raw';    # not a portable value
    print "stray stdout\n" if $name eq 'noisy';
    $n++ if $name eq 'inc' || $name eq 'noisy';
    vint($n);
  },
  end => sub { push @calls, ['end', @_] },
);

subtest 'happy path' => sub {
  @calls = ();
  my ($count, $res, $lines) = drive(\%cb,
    {op => 'hello', protocol => 'idealis.stdio-driver', version => 1, model => 'bounded-counter'},
    {op => 'reset', case => 0},
    {op => 'step', case => 0, index => 0, action => vstring('inc'), extra => 'ignored'},
    {op => 'step', case => 0, index => 1, action => vstring('inc')},
    {op => 'end', case => 0},
    {op => 'reset', case => 1},
    {op => 'bye'},
  );
  is $count, 7;
  is scalar @$res, 7, 'one response per request';
  is $lines->[0], '{"ok":true,"version":1}';
  is $lines->[1], '{"observation":{"type":"int","value":"0"},"ok":true}';
  is_deeply $res->[3], {ok => JSON::PP::true, observation => {type => 'int', value => '2'}};
  is $lines->[4], '{"ok":true}';
  is_deeply $res->[5]{observation}, {type => 'int', value => '0'}, 'reset restores';
  is $lines->[6], '{"ok":true}';
  is_deeply \@calls, [['reset', 0], ['step', 'inc', 0, 0], ['step', 'inc', 0, 1], ['end', 0], ['reset', 1]];
};

subtest 'errors are ok:false and the loop continues' => sub {
  my ($count, $res) = drive(\%cb,
    {op => 'frobnicate'},
    {op => 'reset', case => 0},
    {op => 'step', case => 0, index => 0, action => vstring('boom')},
    {op => 'step', case => 0, index => 1, action => vstring('raw')},
    {op => 'step', case => 0, index => 2, action => {type => 'int', value => '01'}},
    {op => 'step', case => 0, index => 3},
    {op => 'hello', protocol => 'other', version => 1},
    {op => 'hello', protocol => 'idealis.stdio-driver', version => 2},
    'not json',
    '[1]',
    {nope => 1},
    {op => 'step', case => 0, index => 4, action => vstring('inc')},
  );
  is $count, 12;
  for my $i (0, 2 .. 10) {
    ok !$res->[$i]{ok}, "response $i is ok:false";
    ok defined $res->[$i]{error} && length $res->[$i]{error}, "response $i has error";
  }
  like $res->[0]{error}, qr/unknown op: frobnicate/;
  ok $res->[1]{ok};
  is $res->[2]{error}, 'boom', 'die message in error';
  like $res->[3]{error}, qr/invalid observation/;
  like $res->[4]{error}, qr/canonical/;
  like $res->[5]{error}, qr/missing action/;
  ok $res->[11]{ok}, 'still serving after failures';
  is $res->[11]{observation}{value}, '1';
};

subtest 'wire action payloads must be JSON strings' => sub {
  my ($count, $res) = drive(\%cb,
    {op => 'reset', case => 0},
    '{"op":"step","case":0,"index":0,"action":{"type":"string","value":1}}',
    '{"op":"step","case":0,"index":1,"action":{"type":"int","value":1}}',
    {op => 'step', case => 0, index => 2, action => vstring('inc')},
  );
  is $count, 4;
  ok !$res->[1]{ok}, 'numeric string payload rejected';
  like $res->[1]{error}, qr/string/;
  ok !$res->[2]{ok}, 'numeric int payload rejected';
  like $res->[2]{error}, qr/string/;
  ok $res->[3]{ok}, 'still serving';
};

subtest 'stray print goes to stderr, not protocol' => sub {
  my $err = '';
  open my $errfh, '>', \$err or die;
  local *STDERR = $errfh;
  my ($count, $res, $lines) = drive(\%cb,
    {op => 'reset', case => 0},
    {op => 'step', case => 0, index => 0, action => vstring('noisy')},
  );
  is scalar @$lines, 2;
  is $res->[1]{observation}{value}, '1';
};

subtest 'EOF without bye stops; blank lines and CRLF tolerated' => sub {
  my ($count, $res) = drive(\%cb, '', {op => 'reset', case => 0} , "");
  is $count, 1;
  my $input = $J->encode({op => 'bye'}) . "\r\n";
  open my $in, '<', \$input or die;
  my $output = '';
  open my $out, '>', \$output or die;
  is Idealis::Driver::run(%cb, in => $in, out => $out), 1;
  is $output, "{\"ok\":true}\n";
};

subtest 'empty input' => sub {
  my ($count, $res) = drive(\%cb);
  is $count, 0;
  is_deeply $res, [];
};

subtest 'required callbacks' => sub {
  ok !eval { Idealis::Driver::run(step => sub {}); 1 };
  like $@, qr/reset/;
};

done_testing;
