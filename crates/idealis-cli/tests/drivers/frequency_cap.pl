#!/usr/bin/env perl
# Test-only stdio driver for tests/specs/stdio-driver/frequency-cap.json (cap = 2).
# `run` simulates concurrency deterministically: the processes' actions at the same index form a
# round, and every action of a round overlaps the others (invoke at 10r, return at 10r + 5).
# IDEALIS_EXAMPLE_RACE=1: inside a round every request checks the count it had at the start of the
#   round and the round adds at most 1 (check-then-act with a lost update).
# IDEALIS_DRIVER_FAIL selects a protocol fault of `run`:
#   run             run answers ok:false
#   run-no-return   the last return event is missing
#   run-early       the first return is timed before its invoke
#   run-bad-obs     return observations are not portable values
use strict;
use warnings;
use JSON::PP;
my $json = JSON::PP->new->canonical->utf8;
$| = 1;
my $cap = 2;
my $race = ($ENV{IDEALIS_EXAMPLE_RACE} // '') eq '1';
my $fail = $ENV{IDEALIS_DRIVER_FAIL} // '';
my $n = 0;
my $int = sub { { type => 'int', value => "$_[0]" } };
my $str = sub { { type => 'string', value => $_[0] } };

sub apply {
    my ($action, $seen) = @_;
    if ($action eq 'read') { return $int->($seen) }
    if ($seen < $cap) { $n++; return $str->('served') }
    return $str->('rejected');
}

while (my $line = <STDIN>) {
    next if $line =~ /^\s*$/;
    my $req = $json->decode($line);
    my $op = $req->{op};
    my $res;
    if ($op eq 'hello') { $res = { ok => JSON::PP::true, version => 1 } }
    elsif ($op eq 'reset') { $n = 0; $res = { ok => JSON::PP::true, observation => $int->($n) } }
    elsif ($op eq 'step') { $res = { ok => JSON::PP::true, observation => apply($req->{action}{value}, $n) } }
    elsif ($op eq 'run' && $fail eq 'run') { $res = { ok => JSON::PP::false, error => 'run failure requested' } }
    elsif ($op eq 'run') {
        my $procs = $req->{processes};
        my @events;
        for (my $r = 0; ; $r++) {
            my @round = grep { $r < @{ $procs->[$_] } } 0 .. $#$procs;
            last unless @round;
            my $start = $n;
            for my $p (@round) {
                push @events, { process => $p, index => $r, kind => 'invoke', at => "" . (10 * $r) };
            }
            for my $p (@round) {
                my $action = $procs->[$p][$r]{value};
                my $obs;
                if ($race) {
                    $obs = apply($action, $start);
                    $n = $start + 1 if $n > $start + 1;    # lost update
                } else {
                    $obs = apply($action, $n);
                }
                $obs = 'served' if $fail eq 'run-bad-obs';
                push @events, { process => $p, index => $r, kind => 'return', at => "" . (10 * $r + 5), observation => $obs };
            }
        }
        pop @events if $fail eq 'run-no-return';
        if ($fail eq 'run-early') {
            my ($first) = grep { $_->{kind} eq 'return' } @events;
            $first->{at} = "-1";
        }
        $res = { ok => JSON::PP::true, events => [reverse @events] };
    }
    elsif ($op eq 'end' || $op eq 'bye') { $res = { ok => JSON::PP::true } }
    else { $res = { ok => JSON::PP::false, error => "unknown op $op" } }
    print $json->encode($res), "\n";
}
