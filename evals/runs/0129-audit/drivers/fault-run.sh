#!/bin/bash
# usage: fault-run.sh <ID|none> [dets...]   dets default: build R1 R238 R7b R5 R4 [R6] [R7]
W=<after>
E=$W/target/0129-eval
F=$E/fault-tree
id=$1; shift
dets="$*"
cd $F
patch=$W/evals/experiments/work-width/faults/$id.patch
ts=0
if [ "$id" != none ]; then
  git apply --check $patch || { echo "patch does not apply"; exit 90; }
  git apply $patch
  grep -q 'packages/idealis' $patch && ts=1
  sha256sum=$(shasum -a 256 $patch | cut -d' ' -f1)
  echo "$id patch sha256 $sha256sum" >> $E/fault-patches.txt
fi
r() { n=$1; shift; $E/R.sh fault-$id-$n$SUFFIX $F "$@"; }
for d in $dets; do
  case $d in
    build-ts) r build-ts bash -c "$W/node_modules/.bin/tsc -p packages/idealis/tsconfig.json && node --experimental-strip-types scripts/prepare-model-pattern-assets.ts && $W/node_modules/.bin/tsc -p tsconfig.json" ;;
    build-native) r build-native cargo build --release --locked -j 8 --manifest-path crates/idealis-core/Cargo.toml ;;
    build-wasm) r build-wasm cargo build --release --locked -j 8 --lib --target wasm32-unknown-unknown --manifest-path crates/idealis-core/Cargo.toml ;;
    R1) r R1 cargo test --locked -j 8 --manifest-path crates/idealis-core/Cargo.toml --test work_width ;;
    R238) r R2-R3-R8 cargo test --locked -j 8 --manifest-path crates/rtlc/Cargo.toml --lib -- safety_work:: safety_values:: safety_coverage:: ;;
    R8) r R8 cargo test --locked -j 8 --manifest-path crates/rtlc/Cargo.toml --lib -- coverage::tests:: ;;
    R7b) r R7b cargo test --locked -j 8 --manifest-path crates/idealis-check/Cargo.toml --lib work_width ;;
    R5) r R5 node --test dist/tests/work-width/contract-test.js ;;
    R4) r R4 $W/node_modules/.bin/vp test run --project=core tests/safety.vitest.test.ts ;;
    R6) r R6 cargo test --release --locked -j 8 --manifest-path crates/idealis-core/Cargo.toml --test work_width -- --ignored ;;
    R7) r R7 cargo test --release --locked -j 8 --manifest-path crates/idealis-check/Cargo.toml --lib -- --ignored work_width ;;
  esac
done
if [ "$id" != none ]; then
  git apply -R $patch
  for f in $(grep '^+++ b/' $patch | sed 's|+++ b/||'); do
    cmp $f $W/$f && echo "restored $f" >> $E/fault-restore.txt || echo "NOT RESTORED $f" >> $E/fault-restore.txt
  done
fi
if [ "$ts" = 1 ]; then r build-ts-restore bash -c "$W/node_modules/.bin/tsc -p packages/idealis/tsconfig.json && node --experimental-strip-types scripts/prepare-model-pattern-assets.ts && $W/node_modules/.bin/tsc -p tsconfig.json"; fi
echo "fault-run $id finished" 
