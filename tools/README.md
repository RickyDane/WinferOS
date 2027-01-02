# Text tools for agents

`cat`, `head`, `tail`, `wc`, `cut`, `nl`, `uniq`, `sort`, `grep` (also `egrep`, `fgrep`), `sed`, `ls` (also `dir`, `vdir`) and `find` as one static Rust program of 2.8 MB. The name it is called by decides which tool it is.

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

`sort` alone, in a VM with 1 CPU and 1 GB of memory (arm64), in ms. "Tuned" is `LC_ALL=C sort -S 60% --parallel=1`; GNU's needs about half the time with `LC_ALL=C`, here the locale makes no difference. Medians of 30 runs, from 800 MB on of 5:

| `sort` of | GNU | GNU, tuned | here |
|---|---|---|---|
| 1,000 lines | 0.24 | 0.15 | 0.08 |
| 1 MB | 3.9 | 1.9 | 1.1 |
| 10 MB | 48.7 | 24.5 | 14.3 |
| 10 MB, `-k2,2` | 59.7 | 33.3 | 15.4 |
| 10 MB, `-n` | 290 | 291 | 177 |
| 100 MB | 602 | 313 | 162 |
| 800 MB, more than the memory | 7,317 | 3,477 | 1,993 |
| 800 MB, `-k2,2n` | 8,087 | 6,136 | 4,740 |
| 1.6 GB | 14,381 | 6,944 | 4,173 |

Up to 1,000 lines, that is mostly the time to start. Bigger machines and files weren't measured.

Slower than GNU's: `grep -P` with a back reference (`\b(\w+)\s+\1\b` over all of winfer's source takes 3.7 instead of 0.4 s).

Claude Code brings its own `grep` and `find` as shell functions, so its calls of those two don't come here.

## Known to differ

- A repeated anchor (`^*`, `\b{2}`) with `grep -E`: GNU's reads it in two ways, depending on the locale; here it's always the way of the C locale.
- Word boundaries right next to bytes that aren't UTF-8.
- `find` when an action deletes a file and a later test asks for it.
- `sort` ignores `--compress-program`, also one that doesn't exist, where GNU's ends with an error: its temporary files aren't compressed. They are in `/var/tmp` when `$TMPDIR` or `/tmp` is in memory. Without `-S`, it uses up to three quarters of the memory that is free.
- Lines that `sort` has to hold in memory together, such as the two longest ones, and that don't fit there end it with `memory exhausted` and exit code 2. GNU's tries, and may be killed.
- `tail -f` looks for new text at intervals instead of waiting for messages of the kernel (inotify).
- Patterns that GNU's `grep` gives up on ("stack overflow", "exceeded PCRE's backtracking limit") get an answer.
- Messages of `grep -P` about wrong patterns, and the text of `--help`.
- GNU's programs translate their messages; these speak English only.

## Build and test

    tools/build.sh              # for this machine, into os/tools/<arm64|amd64>
    tools/test/run.sh os/tools/arm64/agent-tools 1

`test/run.sh` makes random calls with all options (`compare.py`), with colours and `sort --debug` (`looks.py`) and `grep -P` calls (`perl.sh`) and very long lines (`long.sh`), and `sort` with less memory than its input needs (`sort-disk.py`), and compares what comes out, and what became of the files, with GNU's. It needs a Debian 13 that still has GNU's, not a WinferOS.
