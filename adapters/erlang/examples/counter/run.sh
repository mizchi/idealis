#!/bin/sh
# Launches the counter example driver. Compiles on first use.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
out="$root/_build/examples/counter"
mkdir -p "$out"
for src in "$root"/src/*.erl "$here"/*.erl; do
  beam="$out/$(basename "$src" .erl).beam"
  if [ ! -f "$beam" ] || [ "$src" -nt "$beam" ]; then
    erlc -o "$out" "$src" >&2
  fi
done
exec erl -noshell -pa "$out" -s counter_driver main
