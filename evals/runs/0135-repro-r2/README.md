# 0135-repro-r2

Corrected driver for the measurements of `0135-repro` (the recorded run is unchanged). `drive.py` records the exit code, stdout and stderr of every attempt before decoding the reply, then stops with exit 1 when the reply cannot be decoded or the exit code is not 0; it still creates its output exclusively. No measurement was taken with it; a new measurement needs a new output file name.

`selftest.jsonl` is the output of one run with a stand-in binary that reads its input, writes `boom` to stderr and exits 3: the row of the failed attempt (exit 3, empty stdout, stderr `boom`, `decoded: false`) is kept, the driver exits 1, and a second run onto the same output file is refused.
