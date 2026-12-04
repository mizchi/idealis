#!/usr/bin/env bash
# PHP adapter のテスト。単体テストの後、$IDEALIS_BIN があれば `idealis drive` で counter example を検査する。
set -euo pipefail

# 相対パスの IDEALIS_BIN は呼び出し元のディレクトリ基準なので、cd (と nix 再実行) の前に解決する。
if [[ -n "${IDEALIS_BIN:-}" && "$IDEALIS_BIN" != /* ]]; then
  IDEALIS_BIN="$PWD/$IDEALIS_BIN"
  export IDEALIS_BIN
fi

cd "$(dirname "${BASH_SOURCE[0]}")"
PHP="${PHP:-php}"
if ! command -v "$PHP" >/dev/null && command -v nix >/dev/null && [[ -z "${IDEALIS_IN_NIX:-}" ]]; then
  IDEALIS_IN_NIX=1 exec nix shell nixpkgs#php -c bash "$PWD/test.sh" "$@"
fi
MODEL="../../crates/idealis-cli/tests/specs/stdio-driver/counter.json"

"$PHP" tests/run.php

if [[ -z "${IDEALIS_BIN:-}" ]]; then
  echo "skip e2e: IDEALIS_BIN is not set"
  exit 0
fi
if [[ ! -x "$IDEALIS_BIN" ]]; then
  echo "IDEALIS_BIN is not executable: $IDEALIS_BIN" >&2
  exit 1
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

expect 0 "edge-cover" env IDEALIS_EXAMPLE_BUG=0 "$IDEALIS_BIN" drive --model "$MODEL" -- "$PHP" examples/counter.php
expect 0 "property" env IDEALIS_EXAMPLE_BUG=0 "$IDEALIS_BIN" drive --model "$MODEL" --property --seed 1 -- "$PHP" examples/counter.php
expect 1 "edge-cover bug" env IDEALIS_EXAMPLE_BUG=1 "$IDEALIS_BIN" drive --model "$MODEL" -- "$PHP" examples/counter.php
expect 1 "property bug" env IDEALIS_EXAMPLE_BUG=1 "$IDEALIS_BIN" drive --model "$MODEL" --property --seed 1 -- "$PHP" examples/counter.php

# 並行実行 (op run)。競合はタイミング次第なので、既定の 64 case で見逃しを実質なくす (docs/stdio-driver.md)。
CAP_MODEL="../../crates/idealis-cli/tests/specs/stdio-driver/frequency-cap.json"
expect 0 "concurrent" env IDEALIS_EXAMPLE_RACE=0 "$IDEALIS_BIN" drive --model "$CAP_MODEL" --concurrent --processes 3 --seed 1 -- "$PHP" examples/frequency_cap.php
expect 1 "concurrent race" env IDEALIS_EXAMPLE_RACE=1 "$IDEALIS_BIN" drive --model "$CAP_MODEL" --concurrent --processes 3 --seed 1 -- "$PHP" examples/frequency_cap.php
