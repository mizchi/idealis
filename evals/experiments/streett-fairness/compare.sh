#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 5 ]]; then
  echo "usage: bash $0 BASELINE CANDIDATE JAVA TLC_JAR NEW_OUTPUT_DIR" >&2
  exit 2
fi
baseline=$1
candidate=$2
java=$3
tlc_jar=$4
output=$5
fixtures=fixtures/streett-fairness
mkdir "$output"
cp "$fixtures/"*.tla "$output/"
{
  hyperfine --version
  uname -sm
  shasum -a 256 "$baseline" "$candidate" "$tlc_jar"
} > "$output/versions.txt"

compare() {
  local model=$1 config=$2 expected=$3 states=$4 generated=$5 maximum=$6 timed=$7
  local cell version engine binary status a b
  for version in 1 2; do
    cell="$config.v$version"
    jq -cn --rawfile source "$output/$model.tla" --rawfile config "$config" \
      --argjson irVersion "$version" '{version:1,request:{kind:"compile-tla",$source,$config,$irVersion}}' > "$cell.compile.json"
    "$baseline" < "$cell.compile.json" > "$cell.baseline.ir.json"
    "$candidate" < "$cell.compile.json" > "$cell.candidate.ir.json"
    cmp "$cell.baseline.ir.json" "$cell.candidate.ir.json"
    jq -ec --argjson maxTemporalNodes "$maximum" 'select(.kind=="compiled") |
      {version:1,request:{kind:"check-safety",program:.program,bounds:{maxDepth:100,
      maxStates:100000,maxWork:2000000000,$maxTemporalNodes}}}' "$cell.baseline.ir.json" > "$cell.check.json"
    for engine in baseline candidate; do
      binary=$baseline
      status=$expected
      if [[ "$engine" == candidate ]]; then binary=$candidate; fi
      if [[ "$engine" == baseline && "$timed" == bounded ]]; then status=bounded; fi
      "$binary" < "$cell.check.json" > "$cell.$engine.json"
      jq -e --arg status "$status" --argjson states "$states" --argjson generated "$generated" \
        '.kind=="safety" and (.result | .status==$status and .states==$states and
         .generated==$generated and (if $status=="bounded" then .reason=="temporal" else .reason==null end))' \
        "$cell.$engine.json" > /dev/null
    done
    if [[ "$timed" == timed ]]; then
      printf -v a 'exec %q < %q' "$baseline" "$cell.check.json"
      printf -v b 'exec %q < %q' "$candidate" "$cell.check.json"
      hyperfine --shell bash --warmup 1 --runs 5 --metrics time_wall_clock:ms,memory_peak_resident:MiB \
        --export-json "$cell.bench.json" -n baseline "$a" -n candidate "$b"
    fi
  done

  # TLC returns 13 for a liveness violation. Other nonzero exits are errors.
  local code=0
  "$java" -cp "$tlc_jar" tlc2.TLC -deadlock -lncheck final -workers 1 \
    -metadir "$config.tlc-states" -config "$config" "$output/$model.tla" > "$config.tlc.log" 2>&1 || code=$?
  if [[ "$expected" == complete ]]; then
    [[ $code == 0 ]]
    rg -q 'Model checking completed. No error has been found' "$config.tlc.log"
  else
    [[ $code == 13 ]]
    rg -q 'Temporal property .*was violated|Temporal properties were violated' "$config.tlc.log"
  fi
  rg -q "$generated states generated, $states distinct states found" "$config.tlc.log"
}

for spec in Strong Weak Refine Witness Quantified Alternative; do
  expected=complete
  case "$spec" in Weak|Refine|Witness|Alternative) expected=liveness-violation ;; esac
  config="$output/$spec.cfg"
  printf 'SPECIFICATION %s\nPROPERTIES ReachesTwo\nCHECK_DEADLOCK FALSE\n' "$spec" > "$config"
  compare Guarded "$config" "$expected" 3 4 1024 checked
done
printf 'SPECIFICATION Cascade\nPROPERTIES ReachesThree\nCHECK_DEADLOCK FALSE\n' > "$output/Cascade.cfg"
compare Guarded "$output/Cascade.cfg" complete 4 6 1024 checked
for width in 6 8; do
  for count in 0 "$((width / 2))" "$width"; do
    config="$output/FairCounters-w$width-k$count.cfg"
    printf 'CONSTANTS Width = %s StrongCount = %s\nSPECIFICATION Spec\nPROPERTIES FirstReturns\nCHECK_DEADLOCK FALSE\n' \
      "$width" "$count" > "$config"
    mode=checked
    maximum=500000
    if [[ $width == 6 ]]; then mode=timed; maximum=800000
    elif [[ $count != 0 ]]; then mode=bounded
    fi
    compare FairCounters "$config" complete "$((4 ** width))" "$((width * 4 ** width + 1))" "$maximum" "$mode"
  done
done
