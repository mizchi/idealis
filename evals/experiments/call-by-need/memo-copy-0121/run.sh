#!/bin/bash
set -euo pipefail
# usage: run.sh <worktree> <scratch-dir> <observe|copy-first|partial-copy> <target-dir>
worktree=$1; scratch=$2; mode=$3; target=$4
here=$(cd "$(dirname "$0")" && pwd)
free=$(df -g / | awk 'NR==2 {print $4}')
if [ "$free" -lt 30 ]; then echo "free space ${free} GiB below 30 GiB" >&2; exit 2; fi
rm -rf "$scratch"; mkdir -p "$scratch/crates"
cp -R "$worktree/crates/rtlc" "$scratch/crates/rtlc"
python3 -I "$here/make-memo-copy.py" "$scratch" "$mode"
cp "$here/harness.rs.txt" "$scratch/crates/rtlc/tests/memo_copy_probe.rs"
cargo test --locked -j 4 --manifest-path "$scratch/crates/rtlc/Cargo.toml" --target-dir "$target" \
  --test memo_copy_probe -- --nocapture
