#!/bin/bash
set -euo pipefail
if [ $# -lt 3 ]; then echo "usage: run.sh <worktree> <scratch-dir> <target-dir> [inputs.jsonl [names-file [after-responses.jsonl]]]" >&2; exit 2; fi
worktree=$1; scratch=$2; target=$3
here=$(cd "$(dirname "$0")" && pwd)
free=$(df -g / | awk 'NR==2 {print $4}')
if [ "$free" -lt 30 ]; then echo "free space ${free} GiB below 30 GiB" >&2; exit 2; fi
rm -rf "$scratch"; mkdir -p "$scratch/crates"
for crate in rtla rtla-compiler rtlc idealis-core; do
  rsync -a --exclude target "$worktree/crates/$crate/" "$scratch/crates/$crate/"
done
python3 -I "$here/make-memo-decision.py" "$scratch"
unset CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR
profile=${PROFILE:-release}
flag=--release
if [ "$profile" = debug ]; then flag=; fi
cargo build $flag --locked -j 4 --manifest-path "$scratch/crates/idealis-core/Cargo.toml" --target-dir "$target"
binary="$target/$profile/idealis-core"
echo "binary: $binary"
if [ $# -ge 4 ]; then
  inputs=$4
  : > "$scratch/responses.jsonl"
  while IFS= read -r line; do
    printf '%s\n' "$line" | "$binary" | head -n 1 >> "$scratch/responses.jsonl"
  done < "$inputs"
  python3 -I "$here/summarize.py" "$scratch/responses.jsonl" "${5:--}" ${6:+"$6"}
fi
