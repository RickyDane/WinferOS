# Text tools for agents

`cat`, `head`, `tail`, `wc`, `cut`, `nl`, `uniq`, `sort`, `grep` (also `egrep`, `fgrep`), `sed`, `ls` (also `dir`, `vdir`) and `find` as one static Rust program of 2.6 MB. The name it is called by decides which tool it is.

They take the place of GNU's in WinferOS: Debian's packages that bring those stay, without these files. So every option of GNU's is there, and output, messages and exit codes are the same, down to the odd ones, because Debian's own scripts run on them, too. `grep -r` and `find` read folders on all cores and still print in GNU's order.

## Measured

arm64 VM with 10 cores, median in ms. An empty program takes 0.07 ms.

| | GNU | here |
|---|---|---|
| `cat`, `head -50`, `tail -20`, `wc -l` of a source file | 0.20 | 0.09 |
| `sed -n 100,160p` of a source file | 0.28 | 0.09 |
| `grep -n` in a source file | 0.25 | 0.11 |
| `sed -i` | 0.32 | 0.15 |
| `ls -la` | 0.34 | 0.13 |
| `grep -rn` in 20,000 files, 508 MB | 452 | 40 |
| `grep -rnP '\bfn\s+\w+'` in winfer's source, 68 MB | 438 | 15 |
| `find -name` in 20,000 files | 17.0 | 2.6 |
| `sed -n 1000,1100p` of a 116 MB log | 53.4 | 0.14 |
| `sed s/worker/w/` of the same | 312 | 95 |
| `cut -f2,4` of the same | 144 | 74 |
| `sort` of the same | 283 | 149 |

`sort` on an arm64 VM with 1 CPU and 1 GB of memory: wall-clock seconds, median of 3 (100 MB: 5 runs), GNU with `-T` on disk.

| | GNU 9.7 | here |
|---|---|---|
| 800 MB, default key | 6.68 | 2.33 |
| 800 MB, `-k2,2n` | 9.92 | 6.41 |
| 1.6 GB, default key | 17.29 | 6.93 |
| 100 MB, default key | 0.53 | 0.13 |

`sort` in memory on an arm64 VM with 8 CPUs and 8 GB of memory: median in ms (1 MB: 300 runs, 116 MB: 25 runs).

| | GNU 9.7 | here |
|---|---|---|
| 1 MB, default key | 4.5 | 1.9 |
| 116 MB, default key | 240 | 97 |

Slower than GNU's: `grep -P` with a back reference (`\b(\w+)\s+\1\b` over all of winfer's source takes 3.7 instead of 0.4 s).

Claude Code brings its own `grep` and `find` as shell functions, so its calls of those two don't come here.

## Known to differ

- A repeated anchor (`^*`, `\b{2}`) with `grep -E`: GNU's reads it in two ways, depending on the locale; here it's always the way of the C locale.
- Word boundaries right next to bytes that aren't UTF-8.
- `find` when an action deletes a file and a later test asks for it.
- `sort` writes sorted runs to temporary files only when the input doesn't fit in half of the memory that is available (in the cgroup it is in, if it has a limit), and merges them. Input that fits is sorted in memory whatever `-S` says. When it does go to disk, `-S` sets the size of the runs, read as GNU's `sort` reads it (a bare number is KiB, `b` is bytes, `%` is a share of the memory), and a size under 16 MiB is raised to 16 MiB. For files of known size, `sort` checks before it writes that the temporary folder has room for three times their size; if it doesn't, or the folder can't take a file, `sort` sorts in memory, as 2.2 did. The temporary files are unlinked as they are made, and go to `-T`, `TMPDIR`, `/tmp`, or `/var/tmp` when `/tmp` is in memory.
- `sort -R` gives another random order than GNU's, also with `--random-source`; here the same salt gives the same order in memory and spilled to runs.
- `tail -f` looks for new text at intervals instead of waiting for messages of the kernel (inotify).
- Patterns that GNU's `grep` gives up on ("stack overflow", "exceeded PCRE's backtracking limit") get an answer.
- Messages of `grep -P` about wrong patterns, and the text of `--help`.
- GNU's programs translate their messages; these speak English only.

## Build and test

    tools/build.sh              # for this machine, into os/tools/<arm64|amd64>
    tools/test/run.sh os/tools/arm64/agent-tools 1

`test/run.sh` makes random calls with all options (`compare.py`), with colours and `sort --debug` (`looks.py`) and `grep -P` calls (`perl.sh`), and compares what comes out, and what became of the files, with GNU's. It needs a Debian 13 that still has GNU's, not a WinferOS.
