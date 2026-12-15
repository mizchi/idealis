#!/usr/bin/env bash
# Checks the TLA+ lowering of every question of fixtures/closure-lowering
# with TLC and writes the verdicts and the SHA-256 of each lowered module
# (review of #329). crates/idealis-check/tests/closure_lowering.rs compares
# them with the explicit checker and with the current lowering.
# Usage: tlc.sh <java> <tla2tools.jar> <output.json>
set -euo pipefail
java=$1 jar=$2 output=$3
root=$(cd "$(dirname "$0")/../../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cargo build --locked --quiet --manifest-path "$root/crates/idealis-model/Cargo.toml" --example emit
emit="$root/crates/idealis-model/target/debug/examples/emit"
# TLC prints its version in the banner of any run, even a rejected option.
version=$({ "$java" -cp "$jar" tlc2.TLC -help 2>&1 || true; } | grep -o 'Version [^ ]*' | head -1 | cut -d' ' -f2)
rows=()
for path in "$root"/fixtures/closure-lowering/*.ideal; do
  file=$(basename "$path")
  dir="$work/${file%.ideal}"
  "$emit" "$path" "$dir" --builtins
  for tla in "$dir"/*.tla; do
    module=$(basename "$tla" .tla)
    check=${module#*_}
    (cd "$dir" && "$java" -XX:+UseParallelGC -cp "$jar" tlc2.TLC -workers 1 -deadlock -config "$module.cfg" "$module.tla" >"$module.log" 2>&1) || true
    if grep -q "Model checking completed. No error has been found" "$dir/$module.log"; then
      tlc=none
    elif grep -qE "Invariant .* is violated|Temporal propert(y|ies) .*violated|Action property .* is violated" "$dir/$module.log"; then
      tlc=found
    else
      tlc=error
    fi
    rows+=("{\"model\":\"$file\",\"question\":\"$check\",\"tlc\":\"$tlc\",\"tlaSha256\":\"$(shasum -a 256 "$tla" | cut -d' ' -f1)\"}")
  done
done
(IFS=,; printf '{"tlc":"%s","rows":[%s]}\n' "$version" "${rows[*]}") >"$output"
