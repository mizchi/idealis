set -eu
before=$1
after=$2
prefix=$3
for run in 1 2 3; do
  node dist/evals/experiments/oracle-tuning/kernel.js "$before" "$after" "${prefix}-${run}" safety-bench
done
