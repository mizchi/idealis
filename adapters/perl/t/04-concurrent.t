use strict;
use warnings;
use Test::More;
use JSON::PP ();
use Math::BigInt ();
use Idealis::Driver ();
use Idealis::Value qw(vint vstring as_string);

my $J = JSON::PP->new->utf8->canonical;

sub request {
  my ($cb, $req) = @_;
  return Idealis::Driver::handle_line($cb, $J->encode($req));
}

my @procs = ([vstring('a'), vstring('b')], [vstring('c')]);

subtest 'run_forked records one invoke and one return per action' => sub {
  my $events = Idealis::Driver::run_forked(\@procs, sub {
    my ($action, $p, $i) = @_;
    print "stray stdout from a child\n";    # must not reach the protocol channel
    return vstring(as_string($action) . "\@$p.$i");
  });
  is scalar @$events, 6, 'two events per action';
  my %by;
  push @{ $by{"$_->{process}.$_->{index}"} }, $_ for @$events;
  is_deeply [sort keys %by], ['0.0', '0.1', '1.0'], 'every action is present';
  for my $k (sort keys %by) {
    my ($inv) = grep { $_->{kind} eq 'invoke' } @{ $by{$k} };
    my ($ret) = grep { $_->{kind} eq 'return' } @{ $by{$k} };
    ok $inv && $ret, "$k has invoke and return";
    like $inv->{at}, qr/\A[0-9]+\z/, "$k at is a decimal string";
    ok(Math::BigInt->new($ret->{at}) >= Math::BigInt->new($inv->{at}), "$k returns after its invoke");
  }
  my ($r) = grep { $_->{kind} eq 'return' && $_->{process} == 0 && $_->{index} == 1 } @$events;
  is $r->{observation}{value}, 'b@0.1', 'observation of the callback';
  my ($first) = grep { $_->{kind} eq 'return' && $_->{process} == 0 && $_->{index} == 0 } @$events;
  my ($second) = grep { $_->{kind} eq 'invoke' && $_->{process} == 0 && $_->{index} == 1 } @$events;
  ok(Math::BigInt->new($second->{at}) >= Math::BigInt->new($first->{at}), 'a process runs its actions in order');
};

subtest 'a callback that dies fails the run' => sub {
  my $ok = eval {
    Idealis::Driver::run_forked(\@procs, sub { die "boom\n" if $_[1] == 1; vint(0) });
    1;
  };
  ok !$ok, 'died';
  like $@, qr/process 1: boom/, 'names the process and the error';
};

subtest 'run op' => sub {
  my %cb = (reset => sub { vint(0) }, step => sub { vint(0) });
  my $res = request(\%cb, {op => 'run', case => 0, processes => [[{type => 'string', value => 'a'}]]});
  ok !$res->{ok}, 'without a run callback';
  like $res->{error}, qr/does not support run/;

  my $seen;
  $cb{run} = sub {
    my ($p, $case) = @_;
    $seen = [map { [map { as_string($_) } @$_] } @$p];
    return [
      {process => 0, index => 0, kind => 'invoke', at => 1},
      {process => 0, index => 0, kind => 'return', at => 2, observation => vint(5)},
    ];
  };
  $res = request(\%cb, {op => 'run', case => 3, processes => [[{type => 'string', value => 'a'}], []]});
  ok $res->{ok}, 'ok';
  is_deeply $seen, [['a'], []], 'processes reach the callback as portable values';
  is $J->encode($res->{events}),
    '[{"at":"1","index":0,"kind":"invoke","process":0},{"at":"2","index":0,"kind":"return","observation":{"type":"int","value":"5"},"process":0}]',
    'events go out with string at and canonical observations';

  $res = request(\%cb, {op => 'run', case => 0, processes => 'x'});
  ok !$res->{ok}, 'processes must be a list of lists';
  $cb{run} = sub { [{process => 0, index => 0, kind => 'return', at => 1, observation => 3}] };
  $res = request(\%cb, {op => 'run', case => 0, processes => [[]]});
  ok !$res->{ok}, 'a non-portable observation fails';
};

done_testing;
