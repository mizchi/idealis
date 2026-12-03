#!/usr/bin/env perl
# Test-only stdio driver for tests/specs/stdio-driver/coin.json: a correct SUT whose flip always lands heads.
use strict;
use warnings;
use JSON::PP;
my $json = JSON::PP->new->canonical->utf8;
$| = 1;
my $str = sub { { type => 'string', value => $_[0] } };
while (my $line = <STDIN>) {
    next if $line =~ /^\s*$/;
    my $req = $json->decode($line);
    my $op = $req->{op};
    my $res;
    if ($op eq 'hello') { $res = { ok => JSON::PP::true, version => 1 } }
    elsif ($op eq 'reset') { $res = { ok => JSON::PP::true, observation => $str->('start') } }
    elsif ($op eq 'step') {
        my $a = $req->{action}{value};
        $res = { ok => JSON::PP::true, observation => $str->($a eq 'flip' ? 'heads' : 'start') };
    }
    elsif ($op eq 'end' || $op eq 'bye') { $res = { ok => JSON::PP::true } }
    else { $res = { ok => JSON::PP::false, error => "unknown op $op" } }
    print $json->encode($res), "\n";
}
