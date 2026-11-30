#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 3 ]]; then
  echo "usage: bash $0 BASELINE CANDIDATE NEW_OUTPUT_DIR" >&2
  exit 2
fi
before=$1
after=$2
output=$3
fixtures=fixtures/temporal-atom-cache
mkdir "$output"

for version in 1 2; do
  for config in Pass Violation Composed-FirstReturns Composed-LastReturns; do
    model=FairCounters
    case "$config" in Composed-*) model=ComposedFairness ;; esac
    status=complete
    case "$config" in Violation|Composed-LastReturns) status=liveness-violation ;; esac
    cell="$output/v$version-$config"
    jq -cn --rawfile source "$fixtures/$model.tla" --rawfile config "$fixtures/$config.cfg" \
      --argjson irVersion "$version" '{version:1,request:{kind:"compile-tla",$source,$config,$irVersion}}' > "$cell.compile.json"
    "$before" < "$cell.compile.json" > "$cell.before.ir.json"
    "$after" < "$cell.compile.json" > "$cell.after.ir.json"
    cmp "$cell.before.ir.json" "$cell.after.ir.json"
    jq -ec 'select(.kind=="compiled") | {version:1,request:{kind:"check-safety",program:.program,bounds:{maxDepth:1000,maxStates:2000000,maxWork:2000000000,maxTemporalNodes:4000000}}}' \
      "$cell.before.ir.json" > "$cell.check.json"

    for variant in before after; do
      binary=$before
      if [[ "$variant" == after ]]; then binary=$after; fi
      "$binary" < "$cell.check.json" > "$cell.$variant.json"
      jq -e --arg status "$status" '.kind=="safety" and .result.status==$status and .result.states>0' "$cell.$variant.json" > /dev/null
      jq -S 'del(.result.work)' "$cell.$variant.json" > "$cell.$variant.semantic.json"
    done
    cmp "$cell.before.semantic.json" "$cell.after.semantic.json"

    printf -v before_command 'exec %q < %q' "$before" "$cell.check.json"
    printf -v after_command 'exec %q < %q' "$after" "$cell.check.json"
    hyperfine --shell bash --runs 3 --metrics time_wall_clock:ms,memory_peak_resident:MiB \
      --export-json "$cell.bench.json" -n before "$before_command" -n after "$after_command"
  done
done
