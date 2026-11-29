#!/bin/bash
# usage: R.sh <name> <cwd> <cmd...>
W=<after>
export E=$W/target/0129-eval
name=$1; cwd=$2; shift 2
exec env -u CARGO_TARGET_DIR -u CARGO_BUILD_TARGET_DIR -u CLAUDECODE NPM_CONFIG_USERCONFIG=/dev/null python3 $E/run.py --rss-gib ${RSS:-8} --floor-gib ${FLOOR:-25} --timeout ${TMO:-3000} $name $cwd -- "$@"
