#!/bin/sh
# EUnit, then (if $IDEALIS_BIN is set) end-to-end checks with `idealis drive`.
set -eu
here=$(cd "$(dirname "$0")" && pwd)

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

model="$here/../../fixtures/stdio-driver/counter.json"
driver="$here/examples/counter/run.sh"
# Compile the example once so the timed runs do not include erlc.
"$driver" </dev/null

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

expect 0 "$IDEALIS_BIN" drive --model "$model" -- "$driver"
expect 0 "$IDEALIS_BIN" drive --model "$model" --property --seed 1 -- "$driver"
export IDEALIS_EXAMPLE_BUG=1
expect 1 "$IDEALIS_BIN" drive --model "$model" -- "$driver"
expect 1 "$IDEALIS_BIN" drive --model "$model" --property --seed 1 -- "$driver"
