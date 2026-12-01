# 0135-main-merge-r2

Gates on the merge of origin/main a857021d9 (PR 160, 166, 167) into the branch. One command at a time through the heavy-slot wrapper with `NO_AIR=1` and `NPM_CONFIG_USERCONFIG=/dev/null`, no PATH shim. Free disk was 35 GiB at the start and fell to 31 GiB during the builds. `gate-summary.txt` has the exit codes, all 0.
