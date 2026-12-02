#!/usr/bin/env perl
# Test-only stdio driver for fixtures/stdio-driver/counter.json (bounded counter).
# IDEALIS_EXAMPLE_BUG=1: inc from 2 does nothing. IDEALIS_DRIVER_FAIL=step: answers ok:false.
use strict;
use warnings;
use JSON::PP;
my $json = JSON::PP->new->canonical->utf8;
$| = 1;
my $n = 0;
my $int = sub { { type => 'int', value => "$_[0]" } };
while (my $line = <STDIN>) {
    my $req = $json->decode($line);
    my $op = $req->{op};
    my $res;
    if ($op eq 'hello') { $res = { ok => JSON::PP::true, version => 1 } }
    elsif ($op eq 'reset') { $n = 0; $res = { ok => JSON::PP::true, observation => $int->($n) } }
    elsif ($op eq 'step') {
        if (($ENV{IDEALIS_DRIVER_FAIL} // '') eq 'step') {
            $res = { ok => JSON::PP::false, error => 'driver failure requested' };
        } else {
            my $a = $req->{action}{value};
            if ($a eq 'inc') { $n++ unless ($ENV{IDEALIS_EXAMPLE_BUG} && $n == 2) }
            elsif ($a eq 'dec') { $n-- }
            $res = { ok => JSON::PP::true, observation => $int->($n) };
        }
    }
    elsif ($op eq 'end' || $op eq 'bye') { $res = { ok => JSON::PP::true } }
    else { $res = { ok => JSON::PP::false, error => "unknown op $op" } }
    print $json->encode($res), "\n";
}
