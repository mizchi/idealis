#!/bin/sh
# EUnit, then (if $IDEALIS_BIN is set) end-to-end checks with `idealis drive`.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
# A relative IDEALIS_BIN is relative to the caller's directory, not to $here.
if [ -n "${IDEALIS_BIN:-}" ]; then
  case $IDEALIS_BIN in
    /*) ;;
    *) IDEALIS_BIN="$PWD/$IDEALIS_BIN"; export IDEALIS_BIN ;;
  esac
fi

if ! command -v erl >/dev/null 2>&1 || ! command -v rebar3 >/dev/null 2>&1; then
  exec nix shell nixpkgs#erlang nixpkgs#rebar3 -c sh "$here/test.sh" "$@"
fi

cd "$here"
rebar3 eunit

if [ -z "${IDEALIS_BIN:-}" ]; then
  echo "IDEALIS_BIN is not set; skipping idealis drive checks" >&2
  exit 0
fi
if [ ! -x "$IDEALIS_BIN" ]; then
  echo "IDEALIS_BIN is not executable: $IDEALIS_BIN" >&2
  exit 1
fi

model="$here/../../crates/idealis-cli/tests/specs/stdio-driver/counter.json"
driver="$here/examples/counter/run.sh"
cap_model="$here/../../crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json"
cap_driver="$here/examples/frequency_cap/run.sh"
# Compile the examples once so the timed runs do not include erlc.
"$driver" </dev/null
"$cap_driver" </dev/null

expect() {
  want=$1; shift
  set +e
  "$@" >/dev/null
  got=$?
  set -e
  if [ "$got" -ne "$want" ]; then
    echo "FAIL (exit $got, want $want): $*" >&2
    exit 1
  fi
  echo "ok (exit $got): $*"
}

expect 0 env IDEALIS_EXAMPLE_BUG=0 "$IDEALIS_BIN" drive --model "$model" -- "$driver"
expect 0 env IDEALIS_EXAMPLE_BUG=0 "$IDEALIS_BIN" drive --model "$model" --property --seed 1 -- "$driver"
expect 1 env IDEALIS_EXAMPLE_BUG=1 "$IDEALIS_BIN" drive --model "$model" -- "$driver"
expect 1 env IDEALIS_EXAMPLE_BUG=1 "$IDEALIS_BIN" drive --model "$model" --property --seed 1 -- "$driver"
# Logger output and io:format in callbacks must not reach the protocol stream.
expect 0 env IDEALIS_EXAMPLE_BUG=0 IDEALIS_EXAMPLE_NOISE=1 "$IDEALIS_BIN" drive --model "$model" -- "$driver"
# Concurrent runs (op run). The race is timing-dependent; 64 cases (the default) make a miss
# vanishingly unlikely (see docs/stdio-driver.md).
expect 0 env IDEALIS_EXAMPLE_RACE=0 "$IDEALIS_BIN" drive --model "$cap_model" --concurrent --processes 3 --seed 1 -- "$cap_driver"
expect 1 env IDEALIS_EXAMPLE_RACE=1 "$IDEALIS_BIN" drive --model "$cap_model" --concurrent --processes 3 --seed 1 -- "$cap_driver"
