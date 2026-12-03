#!/usr/bin/env bash
# Unit tests and the type check, then (if IDEALIS_BIN is set) end-to-end checks against `idealis drive`.
set -euo pipefail
# A relative IDEALIS_BIN is relative to the caller's directory, so resolve it before cd.
if [[ -n "${IDEALIS_BIN:-}" && "$IDEALIS_BIN" != /* ]]; then
  IDEALIS_BIN="$PWD/$IDEALIS_BIN"
fi
cd "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

node --test test/*.test.mjs

# The declarations and the TypeScript example, with the workspace's tsc when installed.
tsc=../../node_modules/.bin/tsc
if [ -x "$tsc" ]; then
  "$tsc" -p tsconfig.json
  echo "ok   tsc -p adapters/js/tsconfig.json"
else
  echo "$tsc not found (pnpm install at the repository root); skipping the type check"
fi

if [ -z "${IDEALIS_BIN:-}" ]; then
  echo "IDEALIS_BIN is not set; skipping idealis drive checks"
  exit 0
fi
if [ ! -x "$IDEALIS_BIN" ]; then
  echo "IDEALIS_BIN is not executable: $IDEALIS_BIN" >&2
  exit 1
fi

model=../../crates/idealis-cli/tests/specs/stdio-driver/counter.json
cap_model=../../crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json
failed=0
out=$(mktemp -d)
trap 'rm -f "$out"/*.json; rmdir "$out"' EXIT

expect() {
  local want=$1 label=$2
  shift 2
  local got=0
  "$@" >"$out/last.json" || got=$?
  if [ "$got" -eq "$want" ]; then
    echo "ok   $label (exit $got)"
  else
    echo "FAIL $label: expected exit $want, got $got" >&2
    failed=1
  fi
}

# Sequential (reset / step), plain Node ESM.
counter=(node examples/counter.mjs)
expect 0 "edge-cover correct" \
  env IDEALIS_EXAMPLE_BUG=0 "$IDEALIS_BIN" drive --model "$model" -- "${counter[@]}"
expect 1 "edge-cover bug" \
  env IDEALIS_EXAMPLE_BUG=1 "$IDEALIS_BIN" drive --model "$model" -- "${counter[@]}"
expect 0 "property correct" \
  env IDEALIS_EXAMPLE_BUG=0 "$IDEALIS_BIN" drive --model "$model" --property --seed 1 -- "${counter[@]}"
expect 1 "property bug" \
  env IDEALIS_EXAMPLE_BUG=1 "$IDEALIS_BIN" drive --model "$model" --property --seed 1 -- "${counter[@]}"

# The frequency cap in TypeScript (Node strips the types). Run one at a time, the race cannot
# show: both variants match the model in the sequential modes.
cap=(node examples/frequency-cap.ts)
for race in 0 1; do
  expect 0 "sequential edge-cover race=$race" \
    env IDEALIS_EXAMPLE_RACE=$race "$IDEALIS_BIN" drive --model "$cap_model" -- "${cap[@]}"
  expect 0 "sequential property race=$race" \
    env IDEALIS_EXAMPLE_RACE=$race "$IDEALIS_BIN" drive --model "$cap_model" --property --seed 1 -- "${cap[@]}"
done

# Concurrent runs (op run) under the seeded cooperative scheduler. The history depends only on
# the scheduler seed and the case, so these verdicts are reproducible.
for seed in 1 2 3; do
  expect 0 "concurrent locked seed=$seed" \
    env IDEALIS_EXAMPLE_RACE=0 "$IDEALIS_BIN" drive --model "$cap_model" --concurrent --processes 3 --seed "$seed" -- "${cap[@]}"
  expect 1 "concurrent race seed=$seed" \
    env IDEALIS_EXAMPLE_RACE=1 "$IDEALIS_BIN" drive --model "$cap_model" --concurrent --processes 3 --seed "$seed" -- "${cap[@]}"
  # Control: the same racy SUT, with the processes run one after another, is linearizable.
  expect 0 "concurrent race, serial schedule seed=$seed" \
    env IDEALIS_EXAMPLE_RACE=1 IDEALIS_EXAMPLE_SCHEDULE=serial "$IDEALIS_BIN" drive --model "$cap_model" --concurrent --processes 3 --seed "$seed" -- "${cap[@]}"
done

# Same seeds, same report: the counterexample replays byte for byte.
race_run() {
  env IDEALIS_EXAMPLE_RACE=1 IDEALIS_EXAMPLE_SEED=7 "$IDEALIS_BIN" drive --model "$cap_model" \
    --concurrent --processes 2 --length 2 --seed 5 -- "${cap[@]}" 2>/dev/null || true
}
race_run >"$out/first.json"
race_run >"$out/second.json"
if grep -q '"not-linearizable"' "$out/first.json" && cmp -s "$out/first.json" "$out/second.json"; then
  echo "ok   concurrent race reproduces the same counterexample"
else
  echo "FAIL concurrent race: the two runs differ or found no race" >&2
  failed=1
fi

exit "$failed"
