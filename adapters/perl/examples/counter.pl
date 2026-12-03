#!/usr/bin/env perl
# Driver for crates/idealis-cli/tests/specs/stdio-driver/counter.json (bounded counter 0..3).
#   idealis drive --model ../../crates/idealis-cli/tests/specs/stdio-driver/counter.json -- perl -Ilib examples/counter.pl
# IDEALIS_EXAMPLE_BUG=1 makes the SUT wrong: inc from 2 does nothing.
use strict;
use warnings;
use FindBin ();
use lib "$FindBin::Bin/../lib";
use Idealis::Driver ();
use Idealis::Value qw(vint as_string);

# ---- SUT (system under test) ----
package Counter {
  my $MAX = 3;
  sub new  { my ($class, %o) = @_; return bless {n => 0, bug => $o{bug} ? 1 : 0}, $class }
  sub inc  { my $s = shift; $s->{n}++ if $s->{n} < $MAX && !($s->{bug} && $s->{n} == 2); return $s->{n} }
  sub dec  { my $s = shift; $s->{n}-- if $s->{n} > 0; return $s->{n} }
  sub read { return $_[0]{n} }
}

# ---- Driver: maps actions to SUT calls, observations to portable values ----
my $bug = ($ENV{IDEALIS_EXAMPLE_BUG} // '') eq '1';
my $sut;

Idealis::Driver::run(
  reset => sub {
    $sut = Counter->new(bug => $bug);
    return vint($sut->read);
  },
  step => sub {
    my ($action) = @_;
    my $name = as_string($action);
    die "unknown action: $name\n" unless $name =~ /\A(?:inc|dec|read)\z/;
    return vint($sut->$name);
  },
);
