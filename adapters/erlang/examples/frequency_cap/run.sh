#!/bin/sh
# Launches the frequency cap example driver. Compiles on first use.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
out="$root/_build/examples/frequency_cap"
mkdir -p "$out"
for src in "$root"/src/*.erl "$here"/*.erl; do
  beam="$out/$(basename "$src" .erl).beam"
  if [ ! -f "$beam" ] || [ "$src" -nt "$beam" ]; then
    erlc -o "$out" "$src" >&2
  fi
done
exec erl -noshell -pa "$out" -s frequency_cap_driver main
