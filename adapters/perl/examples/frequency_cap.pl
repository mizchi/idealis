#!/usr/bin/env perl
# Concurrent driver for crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json (cap = 2).
#   idealis drive --model ../../crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json \
#     --concurrent --processes 3 -- perl -Ilib examples/frequency_cap.pl
# The SUT keeps its count in a file so that forked processes share it. `request` serves while the
# count is below the cap and then increments it, under an exclusive flock.
# IDEALIS_EXAMPLE_RACE=1 plants a race: no lock, and a short pause between the check and the
# write, so concurrent requests can all be served (check-then-act with a lost update).
use strict;
use warnings;
use FindBin ();
use lib "$FindBin::Bin/../lib";
use File::Temp ();
use Time::HiRes ();
use Idealis::Driver ();
use Idealis::Value qw(vint vstring as_string);

# ---- SUT (system under test): a frequency cap stored in a file ----
package FrequencyCap {
  use Fcntl qw(:flock);
  sub new {
    my ($class, %o) = @_;
    my $s = bless {dir => File::Temp->newdir, cap => $o{cap}, race => $o{race}}, $class;
    $s->_write(0);
    return $s;
  }
  sub _path { "$_[0]{dir}/count" }
  sub _read {
    open my $fh, '<', $_[0]->_path or die "read: $!\n";
    my $n = <$fh>;
    return 0 + $n;
  }
  # Written to a temporary file and renamed, so a reader never sees a partial file.
  sub _write {
    my ($s, $n) = @_;
    my $tmp = $s->_path . ".$$";
    open my $fh, '>', $tmp or die "write: $!\n";
    print {$fh} "$n\n";
    close $fh or die "close: $!\n";
    rename $tmp, $s->_path or die "rename: $!\n";
  }
  sub _locked {
    my ($s, $mode, $code) = @_;
    return $code->() if $s->{race};
    open my $lock, '>>', "$s->{dir}/lock" or die "lock: $!\n";
    flock $lock, $mode or die "flock: $!\n";
    return $code->();    # the lock is released when $lock goes out of scope
  }
  sub request {
    my $s = shift;
    return $s->_locked(LOCK_EX, sub {
      my $n = $s->_read;
      return 'rejected' if $n >= $s->{cap};
      Time::HiRes::sleep(0.002) if $s->{race};    # widen the check-then-act window
      $s->_write($n + 1);
      return 'served';
    });
  }
  sub read { my $s = shift; return $s->_locked(LOCK_SH, sub { $s->_read }) }
}

# ---- Driver ----
my $race = ($ENV{IDEALIS_EXAMPLE_RACE} // '') eq '1';
my $sut;

my $step = sub {
  my ($action) = @_;
  my $name = as_string($action);
  return vstring($sut->request) if $name eq 'request';
  return vint($sut->read) if $name eq 'read';
  die "unknown action: $name\n";
};

Idealis::Driver::run(
  reset => sub {
    $sut = FrequencyCap->new(cap => 2, race => $race);
    return vint($sut->read);
  },
  step => $step,
  run  => sub {
    my ($processes) = @_;
    return Idealis::Driver::run_forked($processes, $step);
  },
);
