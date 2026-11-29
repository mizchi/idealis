#!/bin/bash
W=<after>
E=$W/target/0129-eval
export SUFFIX=-r4
$E/fault-run.sh none build-native build-wasm build-ts R8 R4
$E/fault-run.sh F8 build-ts R5 R4
$E/fault-run.sh F8b build-ts R5 R4
$E/fault-run.sh F9 build-native build-wasm R1 R238 R8 R5 R6 R7b R7
echo V2-DONE > $E/fault-v2.done
