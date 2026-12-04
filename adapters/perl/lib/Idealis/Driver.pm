package Idealis::Driver;

# Driver side of the idealis stdio driver protocol (docs/stdio-driver.md).
# The host (`idealis drive`) sends one JSON request per line; we answer with
# exactly one JSON line per request and flush. Stops at EOF on input.

use strict;
use warnings;
use Carp ();
use IO::Handle ();
use JSON::PP ();
use POSIX ();
use Time::HiRes ();
use Idealis::Value ();

our $VERSION = '0.1.0';

use constant PROTOCOL => 'idealis.stdio-driver';
use constant VERSION  => 1;

my $JSON = JSON::PP->new->utf8->canonical;

# run(
#   reset => sub { my ($case) = @_; ...; return $observation },
#   step  => sub { my ($action, $case, $index) = @_; ...; return $observation },
#   end   => sub { my ($case) = @_; ... },          # optional
#   hello => sub { my ($model_name) = @_; ... },    # optional
#   run   => sub { my ($processes, $case) = @_; ...; return \@events },  # optional
#   in    => \*STDIN, out => \*STDOUT,              # optional
# );
# Observations / actions are portable values (Idealis::Value).
# Returns the number of requests handled.
sub run {
  my %args = @_;
  for my $k (qw(reset step)) {
    Carp::croak("Idealis::Driver::run: '$k' callback is required") unless ref $args{$k} eq 'CODE';
  }
  for my $k (qw(end hello run)) {
    Carp::croak("Idealis::Driver::run: '$k' must be a code ref")
      if defined $args{$k} && ref $args{$k} ne 'CODE';
  }
  my $in  = $args{in}  || \*STDIN;
  my $out = $args{out} || \*STDOUT;
  binmode $in;
  binmode $out;
  $out->autoflush(1);

  my $count = 0;
  while (defined(my $line = readline $in)) {
    $line =~ s/\r?\n\z//;
    next if $line =~ /\A\s*\z/;
    my $res = handle_line(\%args, $line);
    print {$out} $JSON->encode($res), "\n" or Carp::croak("write failed: $!");
    $out->flush;
    $count++;
  }
  return $count;
}

# Handle one request line and return the response hashref. Never dies.
sub handle_line {
  my ($args, $line) = @_;
  my $req = eval { $JSON->decode($line) };
  return _fail('invalid JSON: ' . _msg($@)) unless defined $req;
  return _fail('request must be a JSON object') unless ref $req eq 'HASH';
  my $op = $req->{op};
  return _fail('missing op') unless defined $op && !ref $op;

  my $res = eval {
    # Keep stray `print` from callbacks off the protocol channel.
    my $old = select(STDERR);
    my $r = eval { _dispatch($args, $op, $req) };
    my $err = $@;
    select($old);
    die $err unless defined $r;
    $r;
  };
  return defined $res ? $res : _fail(_msg($@));
}

sub _dispatch {
  my ($args, $op, $req) = @_;
  if ($op eq 'hello') {
    my $p = $req->{protocol};
    die "unsupported protocol: " . (defined $p ? $p : 'null') . "\n"
      unless defined $p && $p eq PROTOCOL;
    my $v = $req->{version};
    die "unsupported version: " . (defined $v ? $v : 'null') . "\n"
      unless defined $v && !ref $v && $v eq VERSION;
    $args->{hello}->($req->{model}) if $args->{hello};
    return {ok => JSON::PP::true(), version => VERSION};
  }
  if ($op eq 'reset') {
    my $case = _int_field($req, 'case');
    my $obs = $args->{reset}->($case);
    return {ok => JSON::PP::true(), observation => _observation($obs)};
  }
  if ($op eq 'step') {
    my $case  = _int_field($req, 'case');
    my $index = _int_field($req, 'index');
    die "missing action\n" unless exists $req->{action};
    my $action = Idealis::Value::canonicalize_wire($req->{action});
    my $obs = $args->{step}->($action, $case, $index);
    return {ok => JSON::PP::true(), observation => _observation($obs)};
  }
  if ($op eq 'run') {
    die "this driver does not support run (no 'run' callback)\n" unless $args->{run};
    my $case = _int_field($req, 'case');
    my $procs = $req->{processes};
    die "missing or invalid processes\n"
      unless ref $procs eq 'ARRAY' && !grep { ref $_ ne 'ARRAY' } @$procs;
    my @processes = map { [map { Idealis::Value::canonicalize_wire($_) } @$_] } @$procs;
    my $events = $args->{run}->(\@processes, $case);
    die "run callback must return an array ref of events\n" unless ref $events eq 'ARRAY';
    return {ok => JSON::PP::true(), events => [map { _event($_) } @$events]};
  }
  if ($op eq 'end') {
    my $case = _int_field($req, 'case');
    $args->{end}->($case) if $args->{end};
    return {ok => JSON::PP::true()};
  }
  if ($op eq 'bye') {
    return {ok => JSON::PP::true()};
  }
  die "unknown op: $op\n";
}

sub _int_field {
  my ($req, $name) = @_;
  my $v = $req->{$name};
  die "missing or invalid $name\n" unless defined $v && !ref $v && $v =~ /\A(?:0|[1-9][0-9]*)\z/;
  return 0 + $v;
}

sub _observation {
  my ($obs) = @_;
  my $v = eval { Idealis::Value::canonicalize($obs) };
  die 'callback returned an invalid observation: ' . _msg($@) . "\n" unless defined $v;
  return $v;
}

sub _event {
  my ($e) = @_;
  die "run event must be a hash ref\n" unless ref $e eq 'HASH';
  for my $k (qw(process index kind at)) {
    die "run event without $k\n" unless defined $e->{$k} && !ref $e->{$k};
  }
  my %out = (
    process => 0 + $e->{process},
    index   => 0 + $e->{index},
    kind    => "$e->{kind}",
    at      => "$e->{at}",
  );
  $out{observation} = _observation($e->{observation}) if $out{kind} eq 'return';
  return \%out;
}

# A monotonic clock in nanoseconds as a decimal string. All processes of one machine share it.
sub now_ns {
  return sprintf '%.0f', Time::HiRes::clock_gettime(Time::HiRes::CLOCK_MONOTONIC()) * 1e9;
}

# run_forked(\@processes, sub { my ($action, $process, $index) = @_; ...; return $observation })
# Runs each process's actions in its own forked child, all children released at once, and
# returns the events for the `run` op. The callback runs in the child, so the SUT state it
# touches must be shared between OS processes (a file, a database, a server); open per-process
# handles inside the callback. Dies if a callback dies or a child does not exit 0.
sub run_forked {
  my ($processes, $call) = @_;
  pipe(my $go_r, my $go_w) or die "pipe: $!\n";
  my (@pids, @readers);
  for my $p (0 .. $#$processes) {
    pipe(my $r, my $w) or die "pipe: $!\n";
    my $pid = fork;
    die "fork: $!\n" unless defined $pid;
    if (!$pid) {
      close $go_w;
      close $r;
      # Keep the protocol channel clean: anything the callback prints goes to stderr.
      open STDOUT, '>&', \*STDERR;
      my $buf;
      sysread $go_r, $buf, 1;    # blocks until the parent closes the barrier
      my $ok = eval {
        my $i = 0;
        for my $action (@{ $processes->[$p] }) {
          my $invoke = now_ns();
          my $obs = Idealis::Value::canonicalize($call->($action, $p, $i));
          my $return = now_ns();
          print {$w} $JSON->encode({process => $p, index => $i, kind => 'invoke', at => $invoke}), "\n";
          print {$w} $JSON->encode(
            {process => $p, index => $i, kind => 'return', at => $return, observation => $obs}), "\n";
          $i++;
        }
        1;
      };
      print {$w} $JSON->encode({error => _msg($@)}), "\n" unless $ok;
      close $w;
      POSIX::_exit($ok ? 0 : 1);
    }
    close $w;
    push @pids,    $pid;
    push @readers, $r;
  }
  close $go_r;
  close $go_w;    # release every child at once
  my (@events, @errors);
  for my $p (0 .. $#readers) {
    my $r = $readers[$p];
    while (defined(my $line = <$r>)) {
      my $e = $JSON->decode($line);
      if (exists $e->{error}) { push @errors, "process $p: $e->{error}" }
      else                    { push @events, $e }
    }
    close $r;
  }
  for my $p (0 .. $#pids) {
    waitpid $pids[$p], 0;
    push @errors, "process $p exited with status " . ($? >> 8) if $? && !@errors;
  }
  die join('; ', @errors) . "\n" if @errors;
  return \@events;
}

sub _fail { return {ok => JSON::PP::false(), error => $_[0]} }

sub _msg {
  my ($e) = @_;
  $e = defined $e && length "$e" ? "$e" : 'unknown error';
  $e =~ s/\s+\z//;
  return $e;
}

1;
