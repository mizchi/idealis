#!/bin/bash
W=<after>
E=$W/target/0129-eval
export SUFFIX=-r2
$E/fault-run.sh none build-native build-wasm build-ts R5 R4
$E/fault-run.sh F7 build-ts R5 R4
$E/fault-run.sh F8 build-ts R5 R4
$E/fault-run.sh F8b build-ts R5 R4
echo TS-DONE > $E/fault-ts.done
