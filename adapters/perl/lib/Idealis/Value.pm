package Idealis::Value;

# Portable value (tagged JSON) for idealis. See docs/portable-core.md.
# A value is a plain hashref with the same shape as the JSON:
#   {type => 'int', value => '42'}
# Integers are always canonical decimal strings.

use strict;
use warnings;
use B ();
use Carp ();
use Encode ();
use JSON::PP ();
use Scalar::Util ();
use Exporter 'import';

our $VERSION = '0.1.0';

our @EXPORT_OK = qw(
  vnull vbool vint vstring vbytes vlist vrecord vset vmap vmodel
  type_of value_of is_type as_bool as_int as_string as_bytes
  canonicalize canonicalize_wire encode_canonical to_native
);
our %EXPORT_TAGS = (all => \@EXPORT_OK);

my $JSON = JSON::PP->new->utf8->canonical->allow_nonref;

my $INT_RE = qr/\A(?:0|-?[1-9][0-9]*)\z/;
my %NEEDS_VALUE = map { $_ => 1 } qw(bool int string bytes list record set map model-value);

# ---- constructors -------------------------------------------------------

sub vnull { return {type => 'null'} }

sub vbool {
  my ($b) = @_;
  return {type => 'bool', value => ($b ? JSON::PP::true() : JSON::PP::false())};
}

# Accepts a canonical decimal string, a Perl integer, or a Math::BigInt.
# Floats, "+1", "-0", "01", " 1", "1\n" are rejected.
sub vint {
  my ($n) = @_;
  Carp::croak('int: undefined') unless defined $n;
  if (ref $n) {
    Carp::croak('int: unsupported reference ' . ref($n))
      unless Scalar::Util::blessed($n) && $n->isa('Math::BigInt');
    Carp::croak('int: Math::BigInt is not finite') unless $n->is_int;
  }
  my $s = "$n";    # fresh string (POK only), so JSON::PP emits a string
  Carp::croak("int: not a canonical integer: '$s'") unless $s =~ $INT_RE;
  return {type => 'int', value => $s};
}

sub vstring {
  my ($s) = @_;
  Carp::croak('string: undefined') unless defined $s;
  Carp::croak('string: reference given') if ref $s;
  _check_scalar_string("$s");
  return {type => 'string', value => "$s"};
}

# Raw octets → lower hex.
sub vbytes {
  my ($raw) = @_;
  Carp::croak('bytes: undefined') unless defined $raw;
  my $copy = "$raw";
  Carp::croak('bytes: wide character (encode first)') unless utf8::downgrade($copy, 1);
  return {type => 'bytes', value => lc unpack('H*', $copy)};
}

sub vlist {
  my @items = @_ == 1 && ref $_[0] eq 'ARRAY' ? @{$_[0]} : @_;
  return {type => 'list', value => [map { canonicalize($_) } @items]};
}

# hashref → fields sorted by UTF-8 byte order.
# Also accepts an arrayref of [field, value] pairs (duplicates rejected).
sub vrecord {
  my ($fields) = @_;
  my @pairs;
  if (ref $fields eq 'HASH') {
    @pairs = map { [$_, $fields->{$_}] } keys %$fields;
  } elsif (ref $fields eq 'ARRAY') {
    @pairs = @$fields;
  } else {
    Carp::croak('record: expected hashref or arrayref of pairs');
  }
  return canonicalize({type => 'record', value => \@pairs});
}

sub vset {
  my @items = @_ == 1 && ref $_[0] eq 'ARRAY' ? @{$_[0]} : @_;
  return canonicalize({type => 'set', value => \@items});
}

# arrayref of [key, value] pairs; keys are portable values.
sub vmap {
  my ($pairs) = @_;
  Carp::croak('map: expected arrayref of pairs') unless ref $pairs eq 'ARRAY';
  return canonicalize({type => 'map', value => $pairs});
}

sub vmodel {
  my ($name) = @_;
  return canonicalize({type => 'model-value', value => $name});
}

# ---- inspectors ---------------------------------------------------------

sub type_of {
  my ($v) = @_;
  Carp::croak('not a portable value') unless ref $v eq 'HASH' && defined $v->{type};
  return $v->{type};
}

sub value_of { my ($v) = @_; type_of($v); return $v->{value} }

sub is_type {
  my ($v, $type) = @_;
  return ref $v eq 'HASH' && defined $v->{type} && $v->{type} eq $type ? 1 : 0;
}

sub _expect {
  my ($v, $type) = @_;
  unless (is_type($v, $type)) {
    my $got = ref $v eq 'HASH' && defined $v->{type} ? $v->{type} : 'non-value';
    Carp::croak("expected $type, got $got");
  }
  return $v->{value};
}

sub as_bool   { return _expect($_[0], 'bool') ? 1 : 0 }
sub as_int    { return '' . _expect($_[0], 'int') }    # canonical decimal string
sub as_string { return '' . _expect($_[0], 'string') }
sub as_bytes  { return pack('H*', _expect($_[0], 'bytes')) }

# ---- validation / normalization -----------------------------------------

sub _check_scalar_string {
  my ($s) = @_;
  Carp::croak('string: not a Unicode scalar string')
    if $s =~ /[\x{D800}-\x{DFFF}]/ || $s =~ /[^\x{0}-\x{10FFFF}]/;
}

sub _utf8 { my ($s) = @_; return Encode::encode('UTF-8', $s) }

# Set (via local) while validating JSON decoded from the wire: scalar payloads of
# int / string / bytes / model-value and record field names must then be JSON strings.
our $WIRE = 0;

# A scalar that JSON::PP would emit as a number (numeric flags without a string
# flag) is a JSON number on the wire. Same rule as JSON::PP's own encoder.
sub _check_wire_string {
  my ($what, $x) = @_;
  return unless $WIRE;
  my $flags = B::svref_2object(\$x)->FLAGS;
  Carp::croak("$what must be a JSON string, got a JSON number")
    if $flags & (B::SVp_IOK | B::SVp_NOK) && !($flags & B::SVp_POK);
}

# canonicalize for a value decoded from wire JSON: additionally rejects JSON numbers
# where the format requires strings (e.g. {"type":"int","value":1}).
sub canonicalize_wire {
  local $WIRE = 1;
  return canonicalize(@_);
}

# Validate and return the canonical form (sorted record / set / map, set deduplicated).
# Croaks on anything that is not a portable value. Hand-built values may use Perl
# numbers for int / string payloads; use canonicalize_wire for decoded wire JSON.
sub canonicalize {
  my ($v) = @_;
  Carp::croak('not a portable value: ' . (defined $v ? "'$v'" : 'undef'))
    unless ref $v eq 'HASH' && defined $v->{type} && !ref $v->{type};
  my $t = $v->{type};
  my @extra = grep { $_ ne 'type' && $_ ne 'value' } keys %$v;
  Carp::croak("$t: unexpected field(s) " . join(',', sort @extra)) if @extra;

  if ($t eq 'null') {
    Carp::croak('null: must not have value') if exists $v->{value};
    return {type => 'null'};
  }
  Carp::croak("unknown type '$t'") unless $NEEDS_VALUE{$t};
  Carp::croak("$t: missing value") unless exists $v->{value};
  my $x = $v->{value};

  if ($t eq 'bool') {
    Carp::croak('bool: value must be JSON true/false')
      unless Scalar::Util::blessed($x) && $x->isa('JSON::PP::Boolean');
    return vbool($x);
  }
  if ($t eq 'int') {
    Carp::croak('int: value must be a string') if !defined $x || ref $x;
    _check_wire_string('int: value', $x);
    return vint($x);
  }
  if ($t eq q(model-value)) {
    _check_wire_string('model-value: value', $x) if defined $x && !ref $x;
    Carp::croak(q(model-value: name must match [A-Za-z_][A-Za-z0-9_]*))
      if !defined $x || ref $x || "$x" !~ /\A[A-Za-z_][A-Za-z0-9_]*\z/;
    return {type => $t, value => "$x"};
  }
  if ($t eq q(string)) {
    Carp::croak("$t: value must be a string") if !defined $x || ref $x;
    _check_wire_string("$t: value", $x);
    _check_scalar_string($x);
    return {type => $t, value => "$x"};
  }
  if ($t eq 'bytes') {
    _check_wire_string('bytes: value', $x) if defined $x && !ref $x;
    Carp::croak('bytes: value must be lower even-length hex')
      if !defined $x || ref $x || "$x" !~ /\A(?:[0-9a-f]{2})*\z/;
    return {type => 'bytes', value => "$x"};
  }
  Carp::croak("$t: value must be an array") unless ref $x eq 'ARRAY';
  if ($t eq 'list') {
    return {type => 'list', value => [map { canonicalize($_) } @$x]};
  }
  if ($t eq 'set') {
    my %seen;
    my @items =
      map { $_->[1] }
      sort { $a->[0] cmp $b->[0] }
      grep { !$seen{$_->[0]}++ }
      map { my $c = canonicalize($_); [$JSON->encode($c), $c] } @$x;
    return {type => 'set', value => \@items};
  }
  if ($t eq 'record') {
    my %seen;
    my @pairs;
    for my $p (@$x) {
      Carp::croak('record: entry must be [field, value]') unless ref $p eq 'ARRAY' && @$p == 2;
      my ($f, $fv) = @$p;
      Carp::croak('record: field must be a string') if !defined $f || ref $f;
      _check_wire_string('record: field', $f);
      _check_scalar_string($f);
      Carp::croak("record: duplicate field '$f'") if $seen{$f}++;
      push @pairs, [_utf8($f), ["$f", canonicalize($fv)]];
    }
    return {type => 'record', value => [map { $_->[1] } sort { $a->[0] cmp $b->[0] } @pairs]};
  }
  if ($t eq 'map') {
    my %seen;
    my @pairs;
    for my $p (@$x) {
      Carp::croak('map: entry must be [key, value]') unless ref $p eq 'ARRAY' && @$p == 2;
      my $k = canonicalize($p->[0]);
      my $kj = $JSON->encode($k);
      Carp::croak("map: duplicate key $kj") if $seen{$kj}++;
      push @pairs, [$kj, [$k, canonicalize($p->[1])]];
    }
    return {type => 'map', value => [map { $_->[1] } sort { $a->[0] cmp $b->[0] } @pairs]};
  }
  Carp::croak("unknown type '$t'");    # unreachable
}

# Canonical JSON bytes (UTF-8).
sub encode_canonical { return $JSON->encode(canonicalize($_[0])) }

# ---- native conversion --------------------------------------------------

# null → undef, bool → 1/0, int → Perl number if it fits in 18 digits else Math::BigInt,
# string / model-value → string, bytes → raw octets, list / set → arrayref,
# record → hashref, map → arrayref of [key, value] (keys may be non-strings).
sub to_native {
  my ($v) = @_;
  my $t = type_of($v);
  my $x = $v->{value};
  return undef if $t eq 'null';
  return $x ? 1 : 0 if $t eq 'bool';
  if ($t eq 'int') {
    return 0 + $x if length($x =~ s/\A-//r) <= 18;
    require Math::BigInt;
    return Math::BigInt->new($x);
  }
  return "$x" if $t eq 'string' || $t eq 'model-value';
  return pack('H*', $x) if $t eq 'bytes';
  return [map { to_native($_) } @$x] if $t eq 'list' || $t eq 'set';
  return {map { ($_->[0] => to_native($_->[1])) } @$x} if $t eq 'record';
  return [map { [to_native($_->[0]), to_native($_->[1])] } @$x] if $t eq 'map';
  Carp::croak("unknown type '$t'");
}

1;
