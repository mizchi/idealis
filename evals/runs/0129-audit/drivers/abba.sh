#!/bin/bash
# usage: abba.sh <run-name> <filter-or-empty>
W=<after>
E=$W/target/0129-eval
cd $W
run=$1; filter=$2
log=$E/abba-$run.load.txt
: > $log
echo "wait-start $(date -u +%FT%TZ) threshold 7 (15 logical cores - 8)" >> $log
while true; do
  l1=$(sysctl -n vm.loadavg | awk '{print $2}')
  if awk -v l=$l1 'BEGIN{exit !(l<7)}'; then break; fi
  sleep 15
done
echo "run-start $(date -u +%FT%TZ) load before: $(sysctl -n vm.loadavg)" >> $log
$E/R.sh kernel-$run $W node $E/kernel-0129.js $E/snapshots/before $E/snapshots/after $E/runs/$run safety-bench $filter
echo "run-end $(date -u +%FT%TZ) load after: $(sysctl -n vm.loadavg)" >> $log
echo done > $E/abba-$run.done
