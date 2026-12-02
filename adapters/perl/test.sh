#!/usr/bin/env bash
# Unit tests, then (if IDEALIS_BIN is set) end-to-end checks against `idealis drive`.
set -euo pipefail
# A relative IDEALIS_BIN is relative to the caller's directory, so resolve it before cd.
if [[ -n "${IDEALIS_BIN:-}" && "$IDEALIS_BIN" != /* ]]; then
  IDEALIS_BIN="$PWD/$IDEALIS_BIN"
fi
cd "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

prove -Ilib t

if [ -z "${IDEALIS_BIN:-}" ]; then
  echo "IDEALIS_BIN is not set; skipping idealis drive checks"
  exit 0
fi
if [ ! -x "$IDEALIS_BIN" ]; then
  echo "IDEALIS_BIN is not executable: $IDEALIS_BIN" >&2
  exit 1
fi

model=../../crates/idealis-cli/tests/specs/stdio-driver/counter.json
failed=0

expect() {
  local want=$1 label=$2
  shift 2
  local got=0
  "$@" >/dev/null || got=$?
  if [ "$got" -eq "$want" ]; then
    echo "ok   $label (exit $got)"
  else
    echo "FAIL $label: expected exit $want, got $got" >&2
    failed=1
  fi
}

expect 0 "edge-cover correct" \
  env IDEALIS_EXAMPLE_BUG=0 "$IDEALIS_BIN" drive --model "$model" -- perl -Ilib examples/counter.pl
expect 1 "edge-cover bug" \
  env IDEALIS_EXAMPLE_BUG=1 "$IDEALIS_BIN" drive --model "$model" -- perl -Ilib examples/counter.pl
expect 0 "property correct" \
  env IDEALIS_EXAMPLE_BUG=0 "$IDEALIS_BIN" drive --model "$model" --property --seed 1 -- perl -Ilib examples/counter.pl
expect 1 "property bug" \
  env IDEALIS_EXAMPLE_BUG=1 "$IDEALIS_BIN" drive --model "$model" --property --seed 1 -- perl -Ilib examples/counter.pl

# Concurrent runs (op run). The race is timing-dependent; 64 cases (the default) make a miss
# vanishingly unlikely (see docs/stdio-driver.md).
cap_model=../../crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json
expect 0 "concurrent correct" \
  env IDEALIS_EXAMPLE_RACE=0 "$IDEALIS_BIN" drive --model "$cap_model" --concurrent --processes 3 --seed 1 -- perl -Ilib examples/frequency_cap.pl
expect 1 "concurrent race" \
  env IDEALIS_EXAMPLE_RACE=1 "$IDEALIS_BIN" drive --model "$cap_model" --concurrent --processes 3 --seed 1 -- perl -Ilib examples/frequency_cap.pl

exit "$failed"
