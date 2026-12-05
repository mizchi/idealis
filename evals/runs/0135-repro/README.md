# 0135-repro

`Repro`, `ReproFew` (`x < 10`) and `ReproFixed` (`[i \in 0..N |-> i + 1]`) of the issue, checked by the JSONL `check-tla` request (IR v2, `CHECK_DEADLOCK FALSE`, maxWork 2^53 - 1, maxDepth 4294967295, maxStates 10,000,000) with the release `idealis-core` of the base 258733c28 (`before`, sha256 86d7e8827836d52cc38bc703928fcae6ede772f62b9138e3d781201b30a02e05) and of the implementation commit (`after`, sha256 372e184fb8795c31cf76d1435bc91455f5e31be5ecc520ce5a3707ed8ebf523d). `drive.py` generates the sources, runs before and after alternately three times for each case, one process at a time, and appends one line per run to `results.jsonl`. `sourceSha256` identifies the generated source. No other build, test or measurement ran at the same time. Host: Darwin arm64, Apple M5 Pro, 15 cores, 64 GiB.

| Input | N | states / generated | work before | work after | before / after | median seconds before | median seconds after |
| ----- | -: | ------------------ | ----------: | ---------: | -------------: | --------------------: | -------------------: |
| Repro | 100 | 103 / 301 | 12,624,582 | 151,797 | 83.2 | 0.637 | 0.012 |
| Repro | 200 | 203 / 601 | 98,479,132 | 593,547 | 165.9 | 4.854 | 0.031 |
| Repro | 400 | 403 / 1,201 | 777,878,232 | 2,347,047 | 331.4 | 38.443 | 0.110 |
| ReproFew | 100 | 13 / 31 | 1,261,188 | 51,453 | 24.5 | 0.067 | 0.007 |
| ReproFew | 200 | 13 / 31 | 4,921,288 | 182,253 | 27.0 | 0.245 | 0.013 |
| ReproFew | 400 | 13 / 31 | 19,441,488 | 683,853 | 28.4 | 0.937 | 0.037 |
| ReproFixed | 400 | 403 / 1,201 | 9,629 | 8,430 | 1.1 | 0.003 | 0.003 |

Work, states and generated are identical in the three repetitions of each cell. The first `after` run of `Repro` N=100 took 0.260 seconds (cold start); the others 0.011 and 0.012. Times are reference values and are not used to judge.

A local variable rename in the implementation followed the first measurement (the `after` binary of the table is the build before the rename). `results-final-binary.jsonl` repeats the whole driver with the build after the rename (sha256 fd5bc4fdf515b98e2778a32c28a578fd2debf70c3f07d6084767004e71300c14): status, states, generated and work of every cell equal those of `results.jsonl`.

`drive.py` creates its output file exclusively and refuses an existing one (changed in the review round; `results.jsonl` and `results-final-binary.jsonl` were each written by one invocation into a new file, so the data are unaffected). A further measurement needs a new file name.
