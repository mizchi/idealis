#!/bin/bash
W=<after>
E=$W/target/0129-eval
$E/fault-run.sh F1 build-native build-wasm R1 R238 R5 R6
$E/fault-run.sh F2 build-native build-wasm R1 R238 R5 R6
$E/fault-run.sh F3 build-native build-wasm R1 R238 R5 R6
$E/fault-run.sh F4 R7b R7
$E/fault-run.sh F5 build-native build-wasm R1 R238 R5 R7b
$E/fault-run.sh F6 build-native build-wasm R1 R238 R5 R7b
$E/fault-run.sh F7 build-ts R5 R4
$E/fault-run.sh F8 build-ts R5 R4
$E/fault-run.sh F8b build-ts R5 R4
$E/fault-run.sh F9 build-native build-wasm R1 R238 R5 R6 R7b R7
echo ALL-DONE > $E/fault-all.done
