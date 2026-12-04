#!/usr/bin/env perl
# Test-only stdio driver for tests/specs/stdio-driver/counter.json (bounded counter).
# IDEALIS_EXAMPLE_BUG=1: inc from 2 does nothing.
# IDEALIS_DRIVER_OBSERVE=ack: inc and dec observe the string "ok" instead of the count, matching
#   tests/specs/stdio-driver/counter-acked.json (only read shows the count).
# IDEALIS_DRIVER_FAIL selects a protocol fault:
#   step          every step answers ok:false
#   after-bug     with IDEALIS_EXAMPLE_BUG, every step after the bug fired in a case answers ok:false
#   hello-version hello answers version 2
#   not-json      reset answers a line that is not JSON
#   no-observation step answers ok:true without an observation
#   hang          step never answers
#   below-zero    dec from 0 answers ok:false (the model never sends it)
#   bye           bye answers ok:false
#   exit          the driver exits with status 3 at EOF
use strict;
use warnings;
use JSON::PP;
my $json = JSON::PP->new->canonical->utf8;
$| = 1;
my $fail = $ENV{IDEALIS_DRIVER_FAIL} // '';
my $ack = ($ENV{IDEALIS_DRIVER_OBSERVE} // '') eq 'ack';
my $n = 0;
my $diverged = 0;
my $int = sub { { type => 'int', value => "$_[0]" } };
while (my $line = <STDIN>) {
    next if $line =~ /^\s*$/;
    my $req = $json->decode($line);
    my $op = $req->{op};
    my $res;
    if ($op eq 'hello') { $res = { ok => JSON::PP::true, version => ($fail eq 'hello-version' ? 2 : 1) } }
    elsif ($op eq 'reset') {
        $n = 0;
        $diverged = 0;
        if ($fail eq 'not-json') { print "this is not json\n"; next }
        $res = { ok => JSON::PP::true, observation => $int->($n) };
    }
    elsif ($op eq 'step') {
        if ($fail eq 'step' || ($fail eq 'after-bug' && $diverged)
            || ($fail eq 'below-zero' && $req->{action}{value} eq 'dec' && $n == 0)) {
            $res = { ok => JSON::PP::false, error => 'driver failure requested' };
        } elsif ($fail eq 'no-observation') {
            $res = { ok => JSON::PP::true };
        } else {
            sleep 3600 if $fail eq 'hang';
            my $a = $req->{action}{value};
            if ($a eq 'inc') {
                if ($ENV{IDEALIS_EXAMPLE_BUG} && $n == 2) { $diverged = 1 } else { $n++ }
            }
            elsif ($a eq 'dec') { $n-- }
            my $obs = ($ack && $a ne 'read') ? { type => 'string', value => 'ok' } : $int->($n);
            $res = { ok => JSON::PP::true, observation => $obs };
        }
    }
    elsif ($op eq 'bye' && $fail eq 'bye') { $res = { ok => JSON::PP::false, error => 'bye failure requested' } }
    elsif ($op eq 'end' || $op eq 'bye') { $res = { ok => JSON::PP::true } }
    else { $res = { ok => JSON::PP::false, error => "unknown op $op" } }
    print $json->encode($res), "\n";
}
exit 3 if $fail eq 'exit';
