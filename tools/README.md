# Text tools for agents

`cat`, `head`, `tail`, `wc`, `cut`, `nl`, `uniq`, `sort`, `grep`, `sed`, `ls` and `find` as one static Rust program of 1.5 MB. The name it is called by decides which tool it is. It isn't part of the image yet.

It does what agents use these tools for and leaves the rest to the GNU original in `/usr/bin`: rare options, `sed -i`, `find -exec`, back references, other locales and every error message about a missing file. That is decided before the first byte is written, so the output is GNU's. Of the calls in a developer's logs, 96% don't need the original.

`grep -r` and `find` read folders on all cores and still print in GNU's order.

## Measured

arm64 VM with 10 cores, median in ms. An empty program takes 0.07 ms.

| | GNU | here | others |
|---|---|---|---|
| `head -5` of a source file | 0.21 | 0.09 | busybox 0.12, Rust coreutils 0.50 |
| `sed -n 200,260p`, 134 KB | 0.42 | 0.10 | |
| `grep -n 'fn '`, 134 KB | 0.55 | 0.15 | ripgrep 0.62 |
| `ls -la` | 0.37 | 0.13 | busybox 0.17, Rust coreutils 0.69 |
| `grep -rn` in 20,000 files, 508 MB | 452 | 40 | ripgrep 32, ugrep 45 |
| `find -name` in the same | 17.0 | 2.6 | busybox 30 |
| `sed -n 1000,1100p`, 134 MB | 48.7 | 0.2 | |
| `sort`, 134 MB | 258 | 225 | |
| `sed -i` (left to GNU) | 0.32 | 0.36 | |

ripgrep skips binary files there; GNU's grep and this one report them.

An agent's call is faster by 0.1 to 0.8 ms, or by about half a second when it searches `node_modules`. Claude Code brings its own `grep` and `find` as shell functions, so its calls of those two don't come here.

## Build and test

    cargo build --release --target "$(uname -m)-unknown-linux-musl"
    test/run.sh 1 2 3

`test/run.sh` compares output, errors and exit codes with GNU's on generated cases. Its header names what is known to differ.
