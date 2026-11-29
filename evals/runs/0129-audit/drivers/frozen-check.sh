#!/bin/bash
cd <after>
R=<after>
mixed="crates/idealis-check/src/checkers.rs crates/rtlc/src/safety_coverage.rs crates/rtlc/src/safety_values.rs crates/rtlc/src/safety_work.rs"
ok=0; bad=0
while read -r path sha; do
  rel=${path#$R/}
  skip=0
  for m in $mixed; do [ "$m" = "$rel" ] && skip=1; done
  [ $skip = 1 ] && continue
  want=${sha#sha256=}
  got=$(shasum -a 256 "$path" | cut -d' ' -f1)
  if [ "$want" = "$got" ]; then ok=$((ok+1)); else bad=$((bad+1)); echo "WHOLE-FILE MISMATCH $rel"; fi
done < target/0129-stage-t/frozen.txt
echo "whole-file entries equal=$ok mismatched=$bad"
mok=0; mbad=0
for m in $mixed; do
  base=$(basename $m)
  cur=$(awk '/^#\[cfg\(test\)\]/{f=1} f' "$m")
  old=$(awk '/^#\[cfg\(test\)\]/{f=1} f' target/0129-stage-i/frozen-copy/$base)
  if [ "$base" = safety_work.rs ]; then
    old=$(printf '%s\n' "$old" | sed 's/let consumed: u32 = /let consumed: u64 = /')
  fi
  if [ "$cur" = "$old" ] && [ -n "$cur" ]; then mok=$((mok+1)); else mbad=$((mbad+1)); echo "TEST-TAIL MISMATCH $m"; fi
done
echo "mixed test tails equal=$mok mismatched=$mbad"
