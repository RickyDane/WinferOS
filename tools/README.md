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

`sort` on an arm64 VM with 1 CPU and 1 GB of memory, wall-clock seconds, median of 3; GNU with `-T` on disk. Input bigger than memory goes to GNU's `sort`, so the times are the same:

| | 2.2 | GNU 9.7 | here |
|---|---|---|---|
| 800 MB, file | 39.3 | 4.8 | 4.9 |
| 800 MB, pipe | 38.9 | 4.7 | 4.8 |
| 1.6 GB, file | over 70 (stopped) | 10.3 | 11.1 |
| 1.6 GB, pipe | over 70 (stopped) | 10.6 | 10.3 |

`sort` in memory on the same VM, input that fits: median in ms of alternating runs (1 MB: 300 runs, 40 MB: 30 runs). It is 2.2's code, as before.

| | 2.2 | here |
|---|---|---|
| 1 MB, default key | 0.71 | 0.73 |
| 40 MB, default key | 45.0 | 44.4 |

Slower than GNU's: `grep -P` with a back reference (`\b(\w+)\s+\1\b` over all of winfer's source takes 3.7 instead of 0.4 s).

Claude Code brings its own `grep` and `find` as shell functions, so its calls of those two don't come here.

## Known to differ

- A repeated anchor (`^*`, `\b{2}`) with `grep -E`: GNU's reads it in two ways, depending on the locale; here it's always the way of the C locale.
- Word boundaries right next to bytes that aren't UTF-8.
- `find` when an action deletes a file and a later test asks for it.
- `sort` hands input that doesn't fit in half of the memory available (or of a cgroup's limit) to Debian's own `sort`, kept by `os/base.sh` at `/usr/bin/sort.gnu`, which sorts it in temporary files. Standard input past that size is passed on after what was read. Everything else, and `-c`, `-C`, `-m` and `--debug`, is sorted here as before. Without `/usr/bin/sort.gnu` (machines set up before this), `sort` sorts here, as before.
- `sort -R` gives another random order than GNU's, also with `--random-source`. For input that is handed over to Debian's `sort`, the order is GNU's.
- `tail -f` looks for new text at intervals instead of waiting for messages of the kernel (inotify).
- Patterns that GNU's `grep` gives up on ("stack overflow", "exceeded PCRE's backtracking limit") get an answer.
- Messages of `grep -P` about wrong patterns, and the text of `--help`.
- GNU's programs translate their messages; these speak English only.

## Build and test

    tools/build.sh              # for this machine, into os/tools/<arm64|amd64>
    tools/test/run.sh os/tools/arm64/agent-tools 1

`test/run.sh` makes random calls with all options (`compare.py`), with colours and `sort --debug` (`looks.py`) and `grep -P` calls (`perl.sh`), and compares what comes out, and what became of the files, with GNU's. It needs a Debian 13 that still has GNU's, not a WinferOS.
