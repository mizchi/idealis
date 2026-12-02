#!/usr/bin/env bash
# PHP adapter のテスト。単体テストの後、$IDEALIS_BIN があれば `idealis drive` で counter example を検査する。
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")"
PHP="${PHP:-php}"
if ! command -v "$PHP" >/dev/null && command -v nix >/dev/null && [[ -z "${IDEALIS_IN_NIX:-}" ]]; then
  IDEALIS_IN_NIX=1 exec nix shell nixpkgs#php -c bash "$PWD/test.sh" "$@"
fi
MODEL="../../fixtures/stdio-driver/counter.json"

"$PHP" tests/run.php

if [[ -z "${IDEALIS_BIN:-}" || ! -x "${IDEALIS_BIN}" ]]; then
  echo "skip e2e: IDEALIS_BIN is not set or not executable"
  exit 0
fi

expect() {
  local want="$1" label="$2"
  shift 2
  local got=0
  "$@" >/dev/null || got=$?
  if [[ "$got" != "$want" ]]; then
    echo "FAIL e2e ${label}: exit ${got}, want ${want}" >&2
    exit 1
  fi
  echo "ok   e2e ${label} (exit ${got})"
}

expect 0 "edge-cover" "$IDEALIS_BIN" drive --model "$MODEL" -- "$PHP" examples/counter.php
expect 0 "property" "$IDEALIS_BIN" drive --model "$MODEL" --property --seed 1 -- "$PHP" examples/counter.php
expect 1 "edge-cover bug" env IDEALIS_EXAMPLE_BUG=1 "$IDEALIS_BIN" drive --model "$MODEL" -- "$PHP" examples/counter.php
expect 1 "property bug" env IDEALIS_EXAMPLE_BUG=1 "$IDEALIS_BIN" drive --model "$MODEL" --property --seed 1 -- "$PHP" examples/counter.php
