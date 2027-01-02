# What was decided before the first run (2 January 2027)

Windows 11 and Debian 13 do the agent benchmark that macOS and WinferOS 2.2 did on 30 and 31 December 2026. Those two aren't run again. Nobody
had seen a result of the new two when this was written, and it isn't changed afterwards; what turns out differently is added below, with its date.

## What is published, whatever comes out

- Tool calls, tokens, cost and time per task of all four systems, on the agents card and the main graphic, lowest first, even if Debian or Windows is
  better than WinferOS 2.2. How many runs passed is said as well.
- WinferOS 2.2 is Debian 13 with more on it. If plain Debian needs about as few calls and tokens as WinferOS, the gain over macOS is mostly Linux's,
  and then the card and the claims say so.
- The big numbers stay WinferOS against macOS. A claim against Debian or Windows is only made from this run's numbers.
- All runs count, failed and timed-out ones too. Only a run in which the agent couldn't work at all (limit, sign-in, Anthropic's servers down, lost
  connection) is done again; those are kept and counted in `void.jsonl` and `lost.jsonl`. There's no fourth round and no second try for a bad result.
- The number of a task is the median of its three runs, and the number of a system the average over the tasks, as before.

## What can be compared, and what can't

- **Tool calls, tokens and cost** depend on the model, the tools and the system, hardly on the computer's speed. All four can be compared.
- **Time** comes from three kinds of computer: a cloud server with 10 vCPUs (AMD) and 32 GB (WinferOS 2.2), a MacBook Pro M1 Pro natively with 10 cores
  and 32 GB (macOS), and VMs on that MacBook with fewer cores and less memory (Debian, Windows). The card says so, legibly. Most of the time is the model
  answering, which no computer makes faster, so the time is also given in two parts, model and tools. Only Debian and Windows had the same conditions.
- It ran on other days than the first two, and Anthropic's servers aren't equally fast every day. That touches time, not calls or tokens.

## Tasks

69 of the 71. Two are left out for all four systems, and the numbers of macOS and WinferOS are worked out again from their raw data without them:
`coding/13-shell-fix` (a POSIX sh script, to be run with sh) and `background/03-build-while-working` (`./build.sh`). Windows can't start either.
What that does to the two published systems was known when it was decided: −52% calls stays −52%, tokens go from −31% to −30%, time −31% and cost −15% stay.

Before anything is measured, each task runs on both systems without a model: its known solution has to pass, the untouched project has to fail, and the
project's own tests have to pass with the solution. A task for which that isn't so, and for which the setup isn't at fault, is left out for all four.
The list is fixed then (`tasks.json`).

## The same as in the first benchmark

Claude Code 2.1.358, Claude Sonnet 5.6, high effort, no permission prompts, no settings, no MCP servers, no CLAUDE.md, 15 minutes per run, the same
prompts, projects and checks (`pack.id` proves it), three rounds, each in the first benchmark's order, one run at a time.

| | macOS (December) | WinferOS 2.2 (December) | Debian 13 | Windows 11 |
| --- | --- | --- | --- | --- |
| Shell of the agent | zsh, by Bash tool | bash | bash | PowerShell 7.7.1, no Bash tool |
| Python | 3.14.5 | 3.13.5 | 3.13.5 | 3.13.5 |
| Node | 24.15.0 | 24.24.0 | 24.24.0 | 24.24.0 |
| git | 2.54.0 | 2.47.3 | 2.47.3 | 2.54.0 |
| Go | 1.24.5 | 1.24.4 | 1.24.4 | 1.24.4 |
| Rust | 1.97.0 nightly | 1.101.0 | 1.101.0 | 1.101.0 |
| pnpm | 11.0.9 | 12.31.0 | 12.31.0 | 12.31.0 |
| Click's tools | ruff 0.17.8, mypy and pytest the newest of that day | the same | ruff 0.17.8, mypy 2.5.0, pytest 9.2.0 | the same |

The first two didn't have the same versions either. Debian gets those of WinferOS, which is the same Debian underneath; Windows the same as far as they
exist for it, and git as on macOS. ripgrep is on PATH in both.

## What can't be the same

- Windows' agent gets Claude Code's PowerShell tool, and the Bash tool is turned off. Git's Unix tools are there for the checks only, not on the agent's
  PATH. Many people on Windows have Git Bash and would use it; this measures Windows with its own shell, and the card says PowerShell.
- `python3` doesn't exist on Windows. As the tasks say python3, a copy of python.exe has that name there.
- WinferOS 2.2 gives its agents its own guide and tools. That's the product. Nobody else gets help.
- Microsoft Defender stays on. The Windows is a person's own, with what they have installed; the agent works in a new account without their settings.
- The checks are shell scripts and run in Git's sh on Windows. Byte order marks and line ends of answer files are evened out first, on both systems, except
  where the task asks for exact bytes (`d03-exact-format`). Whether a server was left running is looked at by process number on both.
- Projects that the first benchmark generated on each machine are generated once now.
- Debian is started anew for each block of runs, Windows is woken from its suspended state.

## Order and limits

12 rows: three rounds in four parts of about 17 tasks. Debian and Windows do each part one after the other, and who is first alternates. Never two systems
at once. It waits at 85% of the account's 5-hour limit, and for Visual Studio's updater in Windows; neither is counted as time. It stops at 90% of the
weekly limit, at $55 (list prices, trials and lost runs included), and as soon as it's heading beyond that.

Trial runs are kept apart and never counted as results. While it runs, `status` shows how many runs are done, and no result.

## Added later

- 2 January 2027, before any run: both VMs have 4 CPUs and 8 GB, as Parallels' Standard edition doesn't allow more. macOS had 10 cores and 32 GB, WinferOS 2.2
  10 vCPUs and 32 GB. That makes times, mostly those of the tools, harder to compare with those two; calls, tokens and cost hardly.
