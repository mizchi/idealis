use strict;
use warnings;
use Test::More;
use FindBin ();
use IPC::Open2 ();
use JSON::PP ();

my $J = JSON::PP->new->utf8->canonical;
my $script = "$FindBin::Bin/../examples/counter.pl";

sub session {
  my ($bug, @actions) = @_;
  local $ENV{IDEALIS_EXAMPLE_BUG} = $bug ? '1' : '0';
  my $pid = IPC::Open2::open2(my $out, my $in, $^X, $script);
  my @obs;
  my $send = sub {
    print {$in} $J->encode($_[0]), "\n";
    $in->flush;
    my $line = <$out>;
    return $J->decode($line);
  };
  my $h = $send->({op => 'hello', protocol => 'idealis.stdio-driver', version => 1, model => 'bounded-counter'});
  die 'hello failed' unless $h->{ok};
  push @obs, $send->({op => 'reset', case => 0})->{observation}{value};
  my $i = 0;
  for my $a (@actions) {
    my $r = $send->({op => 'step', case => 0, index => $i++, action => {type => 'string', value => $a}});
    push @obs, $r->{ok} ? $r->{observation}{value} : "error:$r->{error}";
  }
  $send->({op => 'end', case => 0});
  $send->({op => 'bye'});
  close $in;
  my $rest = do { local $/; <$out> } // q();
  waitpid $pid, 0;
  return (\@obs, $? >> 8, $rest);
}

my ($obs, $code, $rest) = session(0, qw(inc inc inc read dec dec dec));
is_deeply $obs, [qw(0 1 2 3 3 2 1 0)], 'correct counter';
is $code, 0, 'exits 0 on EOF';
is $rest, '', 'no extra output';

($obs) = session(1, qw(inc inc inc));
is_deeply $obs, [qw(0 1 2 2)], 'bug: inc from 2 does nothing';

($obs) = session(0, qw(jump));
like $obs->[1], qr/^error:unknown action: jump/;

done_testing;
