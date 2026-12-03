#!/usr/bin/env perl
# Test-only stdio driver for tests/specs/stdio-driver/counter.json (bounded counter).
# IDEALIS_EXAMPLE_BUG=1: inc from 2 does nothing.
# IDEALIS_DRIVER_FAIL selects a protocol fault:
#   step          every step answers ok:false
#   after-bug     with IDEALIS_EXAMPLE_BUG, every step after the bug fired in a case answers ok:false
#   hello-version hello answers version 2
#   not-json      reset answers a line that is not JSON
#   no-observation step answers ok:true without an observation
#   hang          step never answers
#   bye           bye answers ok:false
#   exit          the driver exits with status 3 at EOF
use strict;
use warnings;
use JSON::PP;
my $json = JSON::PP->new->canonical->utf8;
$| = 1;
my $fail = $ENV{IDEALIS_DRIVER_FAIL} // '';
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
        if ($fail eq 'step' || ($fail eq 'after-bug' && $diverged)) {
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
            $res = { ok => JSON::PP::true, observation => $int->($n) };
        }
    }
    elsif ($op eq 'bye' && $fail eq 'bye') { $res = { ok => JSON::PP::false, error => 'bye failure requested' } }
    elsif ($op eq 'end' || $op eq 'bye') { $res = { ok => JSON::PP::true } }
    else { $res = { ok => JSON::PP::false, error => "unknown op $op" } }
    print $json->encode($res), "\n";
}
exit 3 if $fail eq 'exit';
