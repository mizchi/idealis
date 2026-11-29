#!/bin/bash
W=<after>
E=$W/target/0129-eval
F=$E/fault-tree
cd $F
cp $W/crates/rtlc/src/safety_coverage.rs $F/crates/rtlc/src/safety_coverage.rs
export SUFFIX=-r3
$E/fault-run.sh none R8
$E/fault-run.sh F9 R8
python3 - <<'PY'
p='<scratch>/fault-tree/crates/rtlc/src/safety_coverage.rs'
s=open(p).read()
a="coverage.record(false, 0, 5_000_000_000, 3_000_000_000, 1);"
b="assert_eq!(step.generated, 7_294_967_295);"
open(p,'w').write(s.replace(a,"coverage.record(false, 0, 5_000_000_000, 5_000_000_000, 1);").replace(b,"assert_eq!(step.generated, 9_294_967_295);"))
PY
$E/R.sh fault-F9ctl-base-R8-r3 $F cargo test --locked -j 8 --manifest-path crates/rtlc/Cargo.toml --lib -- coverage::tests::
git apply $W/evals/experiments/work-width/faults/F9.patch
$E/R.sh fault-F9ctl-fault-R8-r3 $F cargo test --locked -j 8 --manifest-path crates/rtlc/Cargo.toml --lib -- coverage::tests::
git apply -R $W/evals/experiments/work-width/faults/F9.patch
cp $W/crates/rtlc/src/safety_coverage.rs $F/crates/rtlc/src/safety_coverage.rs
cmp $W/crates/rtlc/src/safety_coverage.rs $F/crates/rtlc/src/safety_coverage.rs && echo "restored safety_coverage.rs (after F9ctl r3)" >> $E/fault-restore.txt
echo R8-DONE > $E/fault-r8.done
