# WinferOS

The operating system for machines on which only coding agents work. It's Debian 13 cut down to 205
packages and 488 MB, run by [`winferd`](https://github.com/RickyDane/winfer) and used from winfer on your
desktop: in a VM on your Mac, or on a server. No desktop, no login prompt, nothing that waits for a person.

What an agent needs beyond the basics installs itself the moment it's called: `gcc`, `cargo`, `go`,
`java`, `uv`, `psql`, `ffmpeg`, a headless browser, 81 sets of tools in all.

## Install

From winfer, type in a chat:

```
/os install                   a VM on this Mac
/os install root@my-server    a Debian 13 server, over SSH
```

winfer pairs the machine by itself. Agents do the same with the tool `install_winfer_os`, and the command
palette has an entry for it. This needs a winfer from its Nebula channel until the next stable release (after 0.1.113),
on macOS or Linux.

Without that, or with more options:

```sh
curl -fsSL https://github.com/RickyDane/WinferOS/releases/latest/download/install.sh | sh
```

The Nebula channel has what's new before the next release does, in WinferOS and in `winferd`:

```sh
curl -fsSL https://github.com/RickyDane/WinferOS/releases/download/nebula/install.sh | sh
```

A winfer that is a Nebula build itself installs this one. Which installer you run decides: run the other one on
the same machine to change its channel. That restarts winferd once it gets another build; back on stable, it keeps
its Nebula build until a release is newer.

### On a server you don't have yet

The same winfer orders one for you: connect Hetzner, Vultr or instabox under Settings → Integrations, then order there or
ask an agent for it. You see the price first. The server comes with WinferOS from the channel you pick, paired and signed
in with your Claude, Codex and git logins. At Vultr and instabox it starts from the image here, at Hetzner the installer
turns Debian 13 into WinferOS.

### In scripts

In a terminal the installer asks what it needs. For scripts:

```sh
… | sh -s -- --yes --json --name my-box --pair '<link>'
```

- Without a terminal it never waits for input. Without `--yes` it then changes nothing and exits with 3.
- `--json` puts one line on stdout: `{"ok":true,"kind":"vm","address":"…","ssh":"ssh …","seconds":20,"pairingFailed":false,"status":{…}}`
  or `{"ok":false,"error":"…"}`. Everything else goes to stderr, each step as `==> …`.
- Exit codes: 0 done, 1 failed, 2 wrong options, 3 needs `--yes`.
- Running it again is safe, also after a failure. It updates WinferOS on that machine.

### Updating

On the machine itself, also as an agent:

```sh
winfer-os update                    # or --channel nebula, --channel stable
```

It only ever goes to a newer version, keeps what was chosen for the machine, and leaves winferd and its terminals
alone. Machines with WinferOS 2.0 or older don't have the command: run the installer again there.

In a Nebula winfer, paired machines with an older WinferOS show up in the updates dialog, and "Update all" takes them along.

### Signing in

The installer copies no logins. Log in with the `ssh` line it prints and run `claude` or `codex`, or send your sign-ins
from winfer (Settings → Accounts).

### Options

| Option | |
| --- | --- |
| `--vm`, `--host <[user@]host>`, `--here` | Where. Default: a VM on a Mac, this machine on Debian 13 |
| `--name <name>` | The machine's name in winfer. Default: for a VM `winfer-os` (or `winfer-os-2` …, if a VM of that name isn't this installer's), else the host name |
| `--pair <link>` | Pair at the end, with a link from winfer (Settings → WinferConnect). `-` reads it from stdin, so that no other account on this machine sees it |
| `--cpus`, `--memory <GB>`, `--disk <GB>` | A new VM's size. Default: all cores, a quarter of the Mac's memory (2 to 8 GB), up to 40 GB of disk. It takes from the Mac what it uses |
| `--agents <list>` | `claude`, `codex`, `claude,codex` (default) or `none`. Removes none that are there |
| `--no-browser` | No browser for agents, not even on first use. Back: `--browser` |
| `--lan` | Let winfers on the private network find the machine and connect to it. Back: `--no-lan` |
| `--no-passwordless-sudo` | Agents can't become root; by default their `sudo` asks for no password. Back: `--passwordless-sudo` |
| `--user <name>` | Who winferd and the agents run as; created if missing. Default: `agent` |
| `--ssh-key <key or file>` | A public key that may log in as that user. Default: Lima's for a VM, else the keys you log in to that machine with |
| `--image <file or URL>` | Start the VM from this disk image |
| `--winferd-version <tag>` | A certain winfer release, for the first install |
| `--dry-run` | Only say what it would do |
| `--status` | What the machine is and whether it's ready, as JSON. On the machine itself: `winfer-os` |
| `--pair-only <link>` | Only pair a machine that's set up already |
| `--remove` | Delete a VM this installer made, with everything in it |

Options left out stay as they are when it runs again. Changing `--name` or `--lan` restarts winferd, which
ends its terminals.

`--host` needs a login by key, as root or as a user whose sudo asks for no password, on a server you have
logged in to before: the installer doesn't accept an unknown host key for you. It turns off password logins
on that server.

## What's different from a normal system

**Little is there, everything is at hand.** On the disk: git, Node 24 with npm, pnpm and yarn, Python,
`rg`, `fd`, `jq`, `curl` and the like. 124 further commands are links to a small program that installs
the package and then runs what was asked, so the agent gets its answer instead of "command not found" and a
detour. They come from Debian, but for `uv` (PyPI), `bun` and `deno` (npm). For libraries there's
`winfer-install libssl-dev`. Services in packages don't start.

**Nothing for people.** No login prompt on the console, no manuals, translations, shell completion, boot menu
or boot messages, no audit log. Who wants to look inside uses `ssh`.

**The machine is the agents'.** They run as a user of their own, whose `sudo` asks for no password. With
`--no-passwordless-sudo` the one thing it may do is install packages by name from Debian's and NodeSource's
signed lists. Use that on a server that has other things on it.

**New worktrees start warm.** winfer gives each agent a git worktree of its own. A hook copies `node_modules`
and `target` into it from the worktree with the same lock file that was installed last. The copies share their
disk space (XFS reflinks), so 13,000 files take a quarter of a second and no room.

**Nothing asks.** No pager, no editor, no prompts from git, npm, pip, corepack or apt, no
notices about funding and updates.

**The agents' shell is bash.** Not for speed, a command takes 1.2 to 1.6 ms in any shell, but because it does
what agents mean. Of 25,700 commands from real sessions, played again with stand-ins for the programs, bash got
0.1% wrong and dash 1.9%, most of them without a word (`{a,b}`). With zsh, the shell of macOS, 3.8% of
Claude Code's calls in those sessions had a part that didn't run, nearly always for a pattern like
`--include=*.ts`.

**A screen for each agent that needs one.** (Nebula) There is no desktop, but `winferd screen run <program>` starts a
program with windows, such as an Electron app or a visible browser, on a virtual screen of that agent's own. It clicks and
types there and looks at pictures of it, without getting in another agent's way; you can watch and join in from winfer's
device panel. A screen with a browser takes about 500 MB of memory, and ends by itself when nobody uses it.

**A crash costs no repository.** Git writes each commit to the disk at once, which takes 2 ms more. Without that, a
crash right after a few commits left the whole repository unreadable, 2 of 2 times; with it, at most the last commit was
gone. (Files that weren't committed, and a repository made in the seconds before, can still be lost.) After a kernel panic the machine starts again by itself.

**One agent can't take the others down.** When memory runs out, the kernel ends the command that used it
up; winferd and the other agents go on. Memory is compressed before that, so a type check of a middle-sized
project gets through on 1 GB.

**A prompt comes with its context.** Before the model gets a prompt, `winfer-context` looks up what an agent
would look up first: the files the prompt is about, where its names are used, the project's scripts and git's
state. If the prompt says that checks fail, it runs them and adds what failed. That's a hook for prompts in
`/etc/claude-code/managed-settings.d/50-winfer-os.json` and `/etc/codex/requirements.toml`; it stays on the
machine, adds up to 30,000 characters to a prompt and nothing if it finds nothing.

**One call instead of five.** `winfer-check` formats and lints the changed files, type checks and runs the
tests that go with the change, all at once and with the project's own tools, and prints only what failed. It
knows JavaScript, TypeScript, Rust, Go, Python, Java (Maven, Gradle), PHP, Ruby, C and C++ (CMake, make). What it couldn't check, for a tool that isn't installed
say, it names, and exits with 2 instead of 0 when that's types or tests. A guide in
`/etc/claude-code/CLAUDE.md` and `~/.codex/AGENTS.md` tells agents what's here; the project's instructions
and yours come first.

**The slow tools are swapped for fast ones, if they give the same answer.** `winfer-check` checks types with
TypeScript 7, the native one, in projects that use TypeScript 6. The first time in a repository it runs the
project's own beside it, and goes on with the native one only if both found the same. Rust projects are
linked by mold: building winferd again after an edit takes 0.7 s instead of 3.9 s. A project that sets its
own linker keeps it.

**`grep`, `sed`, `ls` and the like are new.** `cat`, `cut`, `find`, `grep`, `head`, `ls`, `nl`, `sed`, `sort`, `tail`,
`uniq` and `wc` are one program of ours, written in Rust, instead of GNU's. They have all of GNU's options and give
the same output, and take a third to a half of the time for a small file; `grep -r` in a large `node_modules` takes
0.04 s instead of 0.45 s. [tools/](tools/) has the numbers, what is known to differ, and the tests.

**Set for Apple's chips.** The arm64 image has a kernel with 16 KB memory pages, as macOS has. Type checks
take about 15% less time than with 4 KB.

It keeps itself up to date: Debian's fixes come once a day, a new kernel is used from the next restart on
(`winfer-os` says `restartNeeded`, and `updateFailed` if one didn't work, `oomKills` since the last start,
`failedServices` and whether the clock is right, `clockSynced`). winferd and the agents update themselves.

## Measured

December 2026, on one M1 Pro (10 cores, 32 GB). "1.0" is WinferOS before it had an image of its own: the
same installer working on Debian's cloud image. Downloads aren't counted for the image.

| | 1.0 | 2.0 | 2.1 |
| --- | --- | --- | --- |
| Disk used, without agents and browser | 1.7 GB | 0.53 GB | 0.49 GB |
| Packages | 354 | 205 | 205 |
| Installation with both agents | 138 s | 20 s | 19 s |
| Start of the VM | 3.2 s | 2.7 s | 1.4 s |
| New worktree of an npm project (13,000 files), ready to test | 6.1 s | 0.24 s | 0.24 s |
| New worktree of a small Rust project, tests run | 3.6 s | 0.4 s | 0.4 s |
| Type check of Hono with `winfer-check`, from scratch | | 7.6 s | 0.4 s |

The image is a download of 218 MB. Calling a command for the first time takes, from nothing to its answer:

| `file` | `sqlite3` | `pip` | `go` | `gcc` | headless browser | `cargo` |
| --- | --- | --- | --- | --- | --- | --- |
| 1.3 s | 2.2 s | 2.4 s | 6.3 s | 6.8 s | 10.8 s | 11.2 s |

Everyday commands run as fast as on 1.0. Against macOS on the same Mac, in the Hono code base: `git status`
and `git grep` 5 to 6 times as fast, installing cached dependencies 3.4 times, build, tests and lint the
same, a type check from scratch with the project's own TypeScript 0.8 times.

**Against macOS, with an agent at work:** Claude Code (Sonnet 5.6, high effort) did 71 tasks three times on each system, 426 runs in
all, on a MacBook Pro and on a server with WinferOS 2.2. Per task, WinferOS needed:

| | macOS | WinferOS | |
| --- | --- | --- | --- |
| Time | 27.6 s | 19.0 s | −31% |
| Tool calls | 4.3 | 2.0 | −52% |
| Tokens | 106.7k | 73.9k | −31% |
| Cost at list prices | $0.105 | $0.090 | −15% |
| Runs that passed | 213 of 213 | 212 of 213 | |

68 of the 71 tasks took less time, although the server's processor is the slower one. [BENCHMARKS.md](BENCHMARKS.md) has every task,
how it was done, what it doesn't show, and how to run it yourself.

**Against macOS, Debian 13 and Windows 11, without an agent:** [20 everyday things](bench/wow/README.md) that agents wait for, such as worktrees, searches and checks,
measured on one MacBook Pro. [ADVERTISING.md](ADVERTISING.md) has the numbers and charts, also where WinferOS loses.

An earlier, smaller comparison on one Mac, WinferOS in a VM: twelve tasks for Claude Code (Sonnet): bugs to fix, options to add, a function to rename, a red CI. Each was
done three times on each system, taking turns, and all 108 runs were right. Seconds for one round:

| | macOS | 2.0 | 2.1 |
| --- | --- | --- | --- |
| Six tasks in Hono and Zustand (TypeScript) | 229 | 139 | 111 |
| Six tasks in Click (Python), Cobra (Go) and Hexyl (Rust) | 167 | 169 | 104 |
| Together | 396 | 308 | 215 |
| Calls to tools | 64 | 52 | 26 |

What's saved is mostly looking around: with the context in the prompt and one call that checks everything, the
agent needs less than half the calls. Of the 215 s that are left, the model takes 134 s. The guide and
`winfer-check` were tuned on Hono and Zustand; the other three show what to expect elsewhere. The first two
rounds ran on a build of 2.1 from shortly before its release.

## Network

From outside only SSH gets in, with keys only. winferd needs no open port: it connects out to winfer's
relay, and directly to paired winfers on the same network, which it finds over mDNS (open to private
addresses only). With `--lan` it accepts connections itself, on a port the kernel picks, so the range
32768–60999 is then open to private addresses, along with anything else that listens there. The rules are in
`/etc/nftables.d/50-winfer-os.nft`, in a table of their own.

## What it needs

- VM: macOS 13 or newer. [Lima](https://lima-vm.io) runs it and is installed if missing. Nothing of the Mac
  is shared with the VM.
- Server: Debian 13, x86_64 or arm64, a real machine or VM with systemd. It keeps its kernel, file system and
  whatever else is on it, so warm worktrees only work if that file system can share data (XFS, Btrfs), and 16
  KB pages are the VM image's alone.
- 1 GB of memory runs one agent on small projects. For real use plan 4 GB or more, and a few cores.
- Warm worktrees need a winferd newer than 0.1.113, for now the Nebula channel's. With the stable one, new worktrees
  start empty.

There's no Docker in it.

## In here

| | |
| --- | --- |
| `install.sh` | The installer. Everything it needs from here comes from the same release |
| `os/base.sh` | Turns a Debian 13 into WinferOS, a running one or the image's |
| `tools/` | The text tools. `tools/build.sh` builds them into `os/tools/`, which the image and a server's installation need |
| `os/rootfs/` | The files it puts there. `usr/local/lib/winfer-os/on-demand.list` says which command comes from which package; `setup` in the same folder makes a machine somebody's |
| `image/` | Builds the VM's disk image: `image/build.sh <output folder>` as root on Debian 13, on WinferOS too. It needs the packages that `.github/workflows/check.yml` installs. With `WINFER_OS_RAW=1 WINFER_OS_DISK=1900M` it makes a raw one that Vultr takes as a snapshot (with UEFI, from a URL that has the file itself: Vultr doesn't follow GitHub's redirect). Each release since 2.1 has it as `winfer-os-amd64.raw`, and winfer makes its servers at Vultr and instabox from it. One at Vultr gets root's SSH keys, name and host key from Vultr. `install.sh --host` then sets it up |
| `bench/` | The benchmarks: that of [BENCHMARKS.md](BENCHMARKS.md), and in `bench/wow/` the free one without an agent, with their scripts, charts and measurements |
| `image/release.sh` | Puts together what a release has besides the images. For the workflows |
| `test/scripts.sh` | shellcheck, and what the installer refuses. Linux |
| `test/winfer-check.sh` | Whether `winfer-check` finds what a project's own commands find |
| `test/image.sh <image>` | Starts an image in QEMU, sets it up and runs the next one |
| `test/machine.sh` | Checks a machine from the inside |
| `test/on-demand.sh` | Really installs all 81 lines of the list, about 4 GB |

A checkout's `install.sh` takes the files next to it; add `--image` for an image you built. For winfer to use
it, start winfer with `WINFER_OS_INSTALLER=<path to install.sh>`. Run `tools/build.sh` before that, on Linux.

Every push to `main` that passes the checks is a Nebula build, `v` plus the next version and a number, like
`v2.2-17`. The last three are kept.

A release: set `OS_VERSION` in `os/base.sh`, push a tag `v` plus the same number. GitHub Actions builds
both images, starts them, runs the checks and publishes.

Debian's packages come under their own licences. The images hold no agents: `claude` and `codex` are
downloaded from their makers when a machine is set up.
