# 0135-tlc

TLC (`TLC2 Version 2.19 of 08 August 2024 (rev: 5a47802)`, the pinned revision) on the inputs of plan `0135-nullary-function-memo`, with `Apalache.tla` of sha256 a9115b404e72c58fd085f81bc59cc918f8adac49feabfb57f8e285bc7ab5cfac, `java -XX:+UseParallelGC -cp tla2tools.jar tlc2.TLC -deadlock -metadir <scratch> -config M.cfg M.tla`, one input at a time. Paths in the logs are replaced by placeholders.

| Input | Exit | Result |
| ----- | ---: | ------ |
| `LazyErr` (`T == [k \in 0..3 \|-> IF k = 2 THEN CHOOSE y \in {} : TRUE ELSE k + 1]`, only `T[0]` and `T[1]` referenced) | 0 | no error, 3 generated, 2 distinct: the unreferenced key is never evaluated |
| `Unref` (an unreferenced failing definition) | 0 | no error, 3 generated, 2 distinct |
| `Dup` (`SetAsFun` with a duplicate key, then `T[2]`, `T[4]`) | 75 | the exception is the application `T[4]` outside the domain after `T[2]`; the duplicate key itself is not diagnosed |
| `DupKey` (the duplicate key is referenced: `T[1]`) | 0 | no error: TLC with `Apalache.tla` does not refuse a duplicate key |

idealis answers `LazyErr` and `Unref` as complete with the same counts, before and after, and refuses a duplicate key with `SetAsFun: a key has more than one value`, before and after. The duplicate-key refusal is a refusal TLC does not make; it is unchanged by this iteration.
