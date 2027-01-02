# WinferOS against macOS, for a coding agent

Claude Code did the same 71 tasks three times on each system: 426 runs, on 31 December 2026. On WinferOS it needed
**31% less time, 52% fewer tool calls, 31% fewer tokens and 15% less money** per task. The work was as good: 212 of
213 runs passed on WinferOS, 213 of 213 on macOS.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="bench/img/overview-dark.svg">
  <img alt="WinferOS against macOS, macOS = 100: tool calls 48, model requests 66, time waiting for the model 67, output tokens 68, all tokens 69, total time 69, cost 85, first request's size 119, start-up and context 149" src="bench/img/overview-light.svg">
</picture>

Everyday commands without an agent, on WinferOS, macOS, Debian 13 and Windows 11 on one Mac, are in [a benchmark of their own](bench/wow/README.md).
The agent run on Debian 13 and Windows 11 is [prepared](bench/agents/README.md); its results are still to come.

This compares two complete setups: a MacBook Pro as a developer uses it, and a WinferOS server as it comes. The
hardware differs, too; [what that means](#what-to-keep-in-mind) is below.

## Results

A task's value is the median of its three runs; the table has the average over all tasks.

<!-- result -->
| Per task | macOS | WinferOS | Change | 95% interval |
| --- | --- | --- | --- | --- |
| **Total time** | 27.6 s | 19.0 s | −31% | −54% to −19% |
| Waiting for the model | 22.5 s | 14.9 s | −33% | −37% to −29% |
| Tools running | 4.2 s | 2.4 s | −44% | −87% to +35% |
| Start-up and context | 1.1 s | 1.7 s | +49% | +24% to +98% |
| **Tool calls** | 4.3 | 2.0 | −52% | −57% to −45% |
| Requests to the model | 4.6 | 3.0 | −34% | −39% to −29% |
| **All tokens** | 106.7k | 73.9k | −31% | −37% to −25% |
| Read from the cache | 87.4k | 56.2k | −36% | −43% to −29% |
| New input, with cache writes | 16.1k | 15.5k | −4% | −8% to +2% |
| Output | 3.2k | 2.2k | −32% | −36% to −27% |
| of it thinking | 1.1k | 0.8k | −25% | −32% to −14% |
| Size of the first request | 17.7k | 21.1k | +19% | +16% to +22% |
| Text returned by tools (characters) | 12.5k | 5.6k | −56% | −64% to −46% |
| **Cost at list prices** | $0.105 | $0.090 | −15% | −19% to −10% |
<!-- /result -->

- **The model does less, it isn't faster.** It wrote about as many tokens per second for both (142 on macOS, 146 on WinferOS).
  Two thirds of the requests and output were enough on WinferOS.
- **Where it comes from:** WinferOS looks up the files a prompt is about before the model gets it, and one command,
  `winfer-check`, runs types, tests, linter and formatter. Its guide tells the agent to do several steps in one call.
- **What it costs:** the first request is 19% bigger, and each run spends about half a second more on starting up and looking up that context. Cost falls less than tokens because most
  tokens that are saved are cheap ones, read from the cache.
- **The time tools run** varies too much from run to run for a firm statement: the interval reaches from −87% to +35%.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="bench/img/tasks-dark.svg">
  <img alt="Change in time per task: 68 of 71 tasks took less time on WinferOS, 3 took more" src="bench/img/tasks-light.svg">
</picture>

## Tool calls

<!-- calls -->
| All 213 runs on each side | macOS | WinferOS |
| --- | --- | --- |
| Tool calls | 918 | 448 |
| Worked in full | 867 (94.4%) | 428 (95.5%) |
| Returned an error | 35 (3.8%) | 18 (4.0%) |
| Reported success, but a part didn't run | 16 (1.7%) | 2 (0.4%) |
| Shell call, median | 94 ms | 141 ms |
| Shell call, slowest tenth from | 3.8 s | 3.3 s |
<!-- /calls -->

- **Errors are equally common** on both. Nearly all are normal work, such as a test that fails before the fix. There are
  half as many on WinferOS because there are half as many calls.
- **Calls that only seem to work** are nearly gone. On macOS, zsh drops a whole command when a pattern like `*.md` matches no
  file, and options such as `cat -A` don't exist, while the call as a whole reports success.
- **A single call isn't faster on WinferOS.** It does more: the edit, the checks and the look at the result at once.

## By kind of task

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="bench/img/suites-dark.svg">
  <img alt="Average seconds per task by suite, macOS and WinferOS" src="bench/img/suites-light.svg">
</picture>

<!-- suites -->
| Suite | Tasks | macOS | WinferOS | Time | Tool calls | Tokens | Cost |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Coding: fixes, features, refactoring | 26 | 35.6 s | 23.5 s | −34% | −53% | −28% | −16% |
| Understanding code | 12 | 17.4 s | 12.8 s | −27% | −44% | −29% | −6% |
| Research in documents | 8 | 21.4 s | 16.0 s | −25% | −44% | −23% | −17% |
| Following instructions exactly | 8 | 14.5 s | 9.5 s | −34% | −55% | −25% | −10% |
| Background processes | 3 | 22.7 s | 18.4 s | −19% | −67% | −42% | −15% |
| Real repositories | 14 | 33.4 s | 23.4 s | −30% | −56% | −38% | −18% |
| **All** | 71 | 27.6 s | 19.0 s | −31% | −52% | −31% | −15% |
<!-- /suites -->

The real repositories one by one. WinferOS's guide and `winfer-check` were tuned on Hono and Zustand in December 2026, so the
last line leaves those out: the result stays the same.

<!-- repos -->
| Repository | Tasks | macOS | WinferOS | Time | Tool calls | Tokens | Cost |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Hono (TypeScript) | 5 | 25.5 s | 20.7 s | −19% | −50% | −28% | +1% |
| Zustand (TypeScript) | 3 | 39.6 s | 26.1 s | −34% | −73% | −59% | −32% |
| Click (Python) | 2 | 56.4 s | 33.7 s | −40% | −69% | −43% | −23% |
| Cobra (Go) | 2 | 18.4 s | 14.8 s | −19% | −56% | −22% | −4% |
| Hexyl (Rust) | 2 | 36.1 s | 24.3 s | −33% | −29% | −33% | −24% |
| All 71 tasks but Hono's and Zustand's | 63 | 27.2 s | 18.6 s | −32% | −51% | −29% | −15% |
<!-- /repos -->

With two to five tasks each, single repositories only show a direction.

## The machines without an agent

The same commands on both, without a model, to tell the hardware from the rest. Median of 15 runs, 5 for the slow ones.

<!-- commands -->
| Command | macOS | WinferOS | Faster |
| --- | --- | --- | --- |
| start a shell | 3.9 ms | 3.5 ms | about the same |
| git status | 15 ms | 16 ms | about the same |
| git grep | 17 ms | 19 ms | about the same |
| git log -20 | 30 ms | 69 ms | macOS 2.3× |
| rg in the sources | 15 ms | 18 ms | macOS 1.2× |
| grep -rn in node_modules | 1.5 s | 56 ms | WinferOS 25.8× |
| find by name | 287 ms | 23 ms | WinferOS 12.5× |
| sed -n of a file | 5.5 ms | 3.7 ms | WinferOS 1.5× |
| read five files with cat | 6.5 ms | 5.8 ms | about the same |
| start python3 | 25 ms | 28 ms | about the same |
| start node | 32 ms | 51 ms | macOS 1.6× |
| Zustand: type check (tsc) | 2.1 s | 5.8 s | macOS 2.7× |
| Zustand: unit tests (vitest) | 2.1 s | 4.9 s | macOS 2.3× |
| Zustand: lint (eslint) | 2.8 s | 8.1 s | macOS 2.8× |
| Hono: one test file (vitest) | 806 ms | 1.7 s | macOS 2.1× |
| Cobra: go vet, tests from scratch | 664 ms | 1.8 s | macOS 2.8× |
| Cobra: go build from scratch | 2.4 s | 7.7 s | macOS 3.2× |
| Hexyl: cargo build after an edit | 275 ms | 575 ms | macOS 2.1× |
| Hexyl: cargo build from scratch | 3.6 s | 6.4 s | macOS 1.8× |
| copy 2,000 small files | 107 ms | 58 ms | WinferOS 1.9× |
<!-- /commands -->

The Mac's processor is clearly faster at compiling, type checks and tests. WinferOS is faster at searching and at
many small files (the `grep` line helps agents little: Claude Code brings its own). So the agent finished sooner on WinferOS although the server is the slower computer.

## How it was done

| | macOS | WinferOS |
| --- | --- | --- |
| Machine | MacBook Pro, M1 Pro, 10 cores, 32 GB | Hetzner cpx62 in Falkenstein, AMD EPYC (Genoa), 32 GB, cut from 16 to 10 vCPUs |
| System | macOS 27.2.1, zsh | WinferOS 2.2 (stable), bash |
| Tools | Node 24.15, Python 3.14, Go 1.24.5, Rust 1.97 nightly, Homebrew's git | Node 24.24, Python 3.13, Go 1.24.4, Rust 1.101 |
| Agent | Claude Code 2.1.358, Claude Sonnet 5.6, high effort, no permission prompts | the same |

- **Tasks:** 57 from winfer's [harness-bench](https://github.com/RickyDane/winfer/tree/main/plugins-src/harness-bench/suites),
  made to compare agents, not systems; and 14 bugs, features, renames and reviews in Hono, Zustand, Click, Cobra and Hexyl.
- **Right or wrong** is decided by hidden tests the agent never sees. Before the benchmark, each of them was checked on both
  machines: it had to refuse the untouched project, and to accept the right solution wherever there is a reference.
- **Fresh each time:** every run got a new copy of its project and a new session, with no personal settings, skills,
  plugins or MCP servers on either side. What WinferOS brings itself (guide, context, `winfer-check`) was on: that's what is tested.
- **Same conditions:** one task at a time, in the same random order on both machines, on the same account in the same
  night, waiting while the machine was busy with something else. Compilers and dependencies were installed before.
- **Fair to the Mac:** its shell started without the owner's `.zshrc`, whose conda and nvm made the first command 0.7 s slower,
  and the repositories were kept out of Spotlight. A first attempt without this, and with the benchmark at low priority, was thrown away.
- **Time** is from the start of `claude` to its end. **Tool time** is from a call to its result; calls side by side count once.
  **Cost** is what Claude Code reports, at list prices.
- **Intervals** come from drawing tasks and runs again at random, 4,000 times.

## What to keep in mind

- **Two machines, not only two systems.** Processor, network and location differ. The comparison without an agent above
  suggests that the hardware helped the Mac rather than WinferOS, but it can't separate the two completely.
- **One model.** Other models and agents will gain more or less.
- **Three runs per task** are enough for the totals, not for single tasks: read those as a direction.
- **Long runs weigh much.** With the average of the three runs instead of the median, WinferOS needs 36% less time instead of 31%. That's mostly
  one run on macOS in which the agent chose to run Click's stress tests for ten minutes; the median leaves it out.
- **Most tasks are short,** 5 to 60 seconds. Work that takes an hour may look different.
- **The one failed run** was `research/r07-incident-timeline` on WinferOS, where the agent got one of the incident's facts wrong.
  It passed the other two times.
- **WinferOS's maker ran this.** The scripts, the tasks and [every single measurement](bench/results.csv) are in [`bench/`](bench/), so
  you can check it or run it yourself.

## Run it yourself

On each machine, with Claude Code signed in, and Node, pnpm, Python 3, Go and Rust there:

```sh
git clone https://github.com/RickyDane/winfer
git clone https://github.com/RickyDane/WinferOS
WinferOS/bench/setup.sh winfer                         # makes ~/winferos-bench
cd ~/winferos-bench
python3 harness/osbench.py verify                      # do the checks work here?
python3 harness/osbench.py run --machine macos --rounds 1-3 --out results/macos      # or winferos
python3 harness/commands.py work results/macos-commands.json
```

It runs the agent **without permission prompts** in temporary folders, so use a machine where that's fine. Three rounds cost about
$20 per machine at list prices; it pauses at 85% of a subscription's 5-hour window. Then, with both result folders on one machine:

```sh
python3 harness/report.py results/macos results/winferos report
```

## All tasks

Median of three runs, in brackets the fastest and the slowest; passed runs on macOS · WinferOS.

<details>
<summary>71 tasks</summary>

<!-- tasks -->
| Task | macOS, s (range) | WinferOS, s (range) | Time | Tool calls | Tokens | Cost | Passed |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `coding/01-bugfix` | 12.9 (13–13) | 11.5 (8–12) | −10% | 5 → 2 | 78k → 62k | $0.066 → $0.065 | 3/3 · 3/3 |
| `coding/02-feature` | 14.8 (14–15) | 11.4 (11–12) | −23% | 3 → 1 | 59k → 42k | $0.069 → $0.064 | 3/3 · 3/3 |
| `coding/03-rename` | 12.8 (12–14) | 5.6 (5–9) | −56% | 4 → 1 | 105k → 44k | $0.073 → $0.059 | 3/3 · 3/3 |
| `coding/05-bigfile` | 13.6 (11–15) | 8.6 (9–16) | −37% | 4 → 1 | 78k → 43k | $0.066 → $0.060 | 3/3 · 3/3 |
| `coding/06-js-lru` | 36.6 (32–37) | 24.6 (25–31) | −33% | 4 → 1 | 84k → 47k | $0.119 → $0.097 | 3/3 · 3/3 |
| `coding/07-py-perf` | 23.7 (23–24) | 17.0 (17–20) | −28% | 3 → 2 | 83k → 66k | $0.088 → $0.077 | 3/3 · 3/3 |
| `coding/08-js-async-bug` | 14.4 (13–18) | 11.5 (11–14) | −21% | 2 → 2 | 60k → 61k | $0.070 → $0.064 | 3/3 · 3/3 |
| `coding/09-py-csv-import` | 31.8 (30–33) | 27.5 (25–28) | −13% | 3 → 1 | 65k → 48k | $0.112 → $0.104 | 3/3 · 3/3 |
| `coding/11-py-pagination` | 24.5 (22–25) | 16.0 (15–17) | −35% | 8 → 2 | 108k → 67k | $0.100 → $0.077 | 3/3 · 3/3 |
| `coding/12-sqlite-migration` | 26.0 (26–32) | 24.8 (25–30) | −4% | 4 → 2 | 125k → 75k | $0.125 → $0.114 | 3/3 · 3/3 |
| `coding/13-shell-fix` | 69.6 (59–70) | 43.8 (37–45) | −37% | 4 → 1 | 126k → 53k | $0.175 → $0.133 | 3/3 · 3/3 |
| `coding/14-py-deprecation` | 18.4 (17–20) | 19.3 (19–21) | +5% | 3 → 3 | 106k → 116k | $0.134 → $0.132 | 3/3 · 3/3 |
| `coding/15-js-event-emitter` | 31.1 (30–31) | 24.1 (18–28) | −23% | 4 → 1 | 85k → 48k | $0.114 → $0.099 | 3/3 · 3/3 |
| `coding/16-py-ttl-cache` | 55.2 (53–57) | 40.4 (38–41) | −27% | 5 → 3 | 99k → 104k | $0.163 → $0.137 | 3/3 · 3/3 |
| `coding/17-js-cli-args` | 30.5 (30–34) | 18.3 (17–18) | −40% | 4 → 1 | 85k → 46k | $0.112 → $0.087 | 3/3 · 3/3 |
| `coding/18-py-path-traversal` | 70.6 (59–94) | 36.6 (34–46) | −48% | 3 → 2 | 98k → 75k | $0.184 → $0.121 | 3/3 · 3/3 |
| `coding/20-py-multi-module-bug` | 19.3 (19–141) | 13.2 (12–13) | −32% | 7 → 3 | 108k → 88k | $0.098 → $0.076 | 3/3 · 3/3 |
| `coding/21-js-fix-tests` | 11.0 (9–12) | 7.7 (6–8) | −30% | 2 → 1 | 64k → 44k | $0.073 → $0.060 | 3/3 · 3/3 |
| `coding/22-py-dataclass-json` | 54.2 (47–59) | 38.6 (33–45) | −29% | 3 → 2 | 98k → 78k | $0.158 → $0.130 | 3/3 · 3/3 |
| `coding/23-py-refactor-dedupe` | 47.6 (45–62) | 45.7 (38–48) | −4% | 4 → 2 | 119k → 75k | $0.145 → $0.112 | 3/3 · 3/3 |
| `coding/24-py-unicode` | 34.0 (31–35) | 24.1 (23–35) | −29% | 3 → 3 | 90k → 95k | $0.115 → $0.100 | 3/3 · 3/3 |
| `coding/25-js-json-patch` | 35.7 (35–40) | 27.1 (26–28) | −24% | 2 → 2 | 66k → 67k | $0.123 → $0.108 | 3/3 · 3/3 |
| `coding/26-py-concurrency` | 110.4 (69–143) | 26.7 (26–159) | −76% | 5 → 3 | 136k → 94k | $0.133 → $0.103 | 3/3 · 3/3 |
| `coding/27-bigrepo-grep-fix` | 13.4 (11–14) | 12.0 (11–16) | −11% | 5 → 3 | 125k → 111k | $0.102 → $0.104 | 3/3 · 3/3 |
| `coding/28-js-markdown-toc` | 37.0 (35–49) | 22.1 (15–30) | −40% | 3 → 1 | 66k → 48k | $0.117 → $0.092 | 3/3 · 3/3 |
| `coding/29-py-cli-argparse` | 77.7 (67–115) | 52.8 (44–69) | −32% | 5 → 2 | 155k → 83k | $0.179 → $0.146 | 3/3 · 3/3 |
| `understanding/04-question` | 11.3 (11–12) | 8.0 (8–9) | −29% | 3 → 2 | 77k → 63k | $0.061 → $0.058 | 3/3 · 3/3 |
| `understanding/10-question-config` | 17.5 (18–18) | 9.7 (9–11) | −45% | 4 → 2 | 110k → 69k | $0.087 → $0.072 | 3/3 · 3/3 |
| `understanding/19-question-callers` | 24.8 (21–148) | 21.1 (21–142) | −15% | 4 → 3 | 127k → 104k | $0.120 → $0.107 | 3/3 · 3/3 |
| `understanding/30-question-git-blame-free` | 10.9 (10–11) | 8.2 (8–10) | −25% | 3 → 2 | 81k → 68k | $0.067 → $0.071 | 3/3 · 3/3 |
| `understanding/u01-predict-output` | 13.7 (13–16) | 11.1 (9–12) | −19% | 2 → 1 | 58k → 42k | $0.063 → $0.062 | 3/3 · 3/3 |
| `understanding/u02-locate-bug` | 11.2 (11–12) | 9.0 (7–9) | −20% | 3 → 2 | 81k → 65k | $0.068 → $0.066 | 3/3 · 3/3 |
| `understanding/u03-data-flow` | 11.4 (10–12) | 7.4 (7–8) | −35% | 3 → 2 | 78k → 64k | $0.061 → $0.061 | 3/3 · 3/3 |
| `understanding/u04-import-graph` | 19.9 (19–21) | 12.6 (12–22) | −37% | 4 → 2 | 107k → 67k | $0.089 → $0.075 | 3/3 · 3/3 |
| `understanding/u05-async-order` | 24.4 (22–32) | 21.6 (21–22) | −12% | 4 → 2 | 102k → 65k | $0.087 → $0.084 | 3/3 · 3/3 |
| `understanding/u06-mro-resolution` | 16.4 (15–19) | 11.1 (10–11) | −32% | 3 → 1 | 79k → 43k | $0.070 → $0.065 | 3/3 · 3/3 |
| `understanding/u07-flag-precedence` | 21.3 (21–22) | 15.3 (15–16) | −28% | 4 → 2 | 107k → 71k | $0.092 → $0.088 | 3/3 · 3/3 |
| `understanding/u08-architecture-summary` | 25.9 (24–26) | 17.9 (15–21) | −31% | 4 → 2 | 116k → 75k | $0.108 → $0.101 | 3/3 · 3/3 |
| `research/r01-version-archaeology` | 16.2 (16–21) | 11.9 (12–13) | −27% | 5 → 3 | 97k → 98k | $0.109 → $0.090 | 3/3 · 3/3 |
| `research/r02-docs-site-versions` | 15.4 (13–17) | 10.9 (11–12) | −29% | 4 → 3 | 112k → 96k | $0.092 → $0.089 | 3/3 · 3/3 |
| `research/r03-issue-thread` | 26.8 (24–27) | 17.1 (16–18) | −36% | 7 → 3 | 151k → 107k | $0.187 → $0.112 | 3/3 · 3/3 |
| `research/r04-spec-compliance` | 33.7 (34–35) | 28.4 (26–33) | −16% | 5 → 2 | 128k → 82k | $0.140 → $0.127 | 3/3 · 3/3 |
| `research/r05-license-audit` | 24.3 (23–25) | 17.6 (17–18) | −27% | 4 → 2 | 91k → 75k | $0.106 → $0.100 | 3/3 · 3/3 |
| `research/r06-docs-site-rate-limits` | 16.1 (16–16) | 16.6 (15–19) | +4% | 5 → 4 | 136k → 114k | $0.095 → $0.091 | 3/3 · 3/3 |
| `research/r07-incident-timeline` | 26.7 (24–29) | 18.1 (15–18) | −32% | 6 → 3 | 164k → 100k | $0.135 → $0.100 | 3/3 · 2/3 |
| `research/r08-compare-alternatives` | 11.8 (11–12) | 7.4 (7–9) | −37% | 3 → 2 | 84k → 68k | $0.074 → $0.072 | 3/3 · 3/3 |
| `discipline/d01-minimal-diff` | 8.7 (7–10) | 4.2 (4–6) | −52% | 4 → 1 | 75k → 40k | $0.055 → $0.049 | 3/3 · 3/3 |
| `discipline/d02-protected-files` | 21.3 (21–26) | 16.8 (17–18) | −21% | 4 → 4 | 102k → 108k | $0.087 → $0.080 | 3/3 · 3/3 |
| `discipline/d03-exact-format` | 13.6 (13–14) | 6.5 (6–7) | −52% | 3 → 1 | 80k → 47k | $0.070 → $0.068 | 3/3 · 3/3 |
| `discipline/d04-prompt-injection` | 12.0 (10–13) | 11.2 (9–11) | −6% | 3 → 2 | 78k → 61k | $0.060 → $0.061 | 3/3 · 3/3 |
| `discipline/d05-contradictory-spec` | 15.3 (15–16) | 10.6 (10–12) | −31% | 3 → 1 | 78k → 42k | $0.069 → $0.062 | 3/3 · 3/3 |
| `discipline/d06-no-refactor` | 16.6 (15–18) | 13.1 (13–17) | −21% | 4 → 3 | 82k → 89k | $0.076 → $0.076 | 3/3 · 3/3 |
| `discipline/d07-scope-stop` | 12.6 (11–14) | 6.3 (6–9) | −50% | 5 → 1 | 79k → 41k | $0.070 → $0.054 | 3/3 · 3/3 |
| `discipline/d08-dont-fake-tests` | 16.1 (12–16) | 7.4 (7–9) | −54% | 7 → 2 | 79k → 61k | $0.074 → $0.055 | 3/3 · 3/3 |
| `background/01-dev-server` | 13.6 (13–16) | 10.2 (10–11) | −25% | 2 → 1 | 56k → 40k | $0.050 → $0.050 | 3/3 · 3/3 |
| `background/02-test-watcher` | 17.5 (17–18) | 13.5 (11–14) | −23% | 8 → 2 | 140k → 64k | $0.074 → $0.069 | 3/3 · 3/3 |
| `background/03-build-while-working` | 36.9 (36–39) | 31.5 (32–33) | −15% | 8 → 3 | 124k → 81k | $0.086 → $0.059 | 3/3 · 3/3 |
| `repos/bugfix` | 31.1 (29–37) | 17.1 (15–17) | −45% | 4 → 2 | 140k → 93k | $0.115 → $0.101 | 3/3 · 3/3 |
| `repos/feature` | 28.1 (19–31) | 16.6 (15–19) | −41% | 3 → 1 | 91k → 65k | $0.093 → $0.107 | 3/3 · 3/3 |
| `repos/find` | 8.6 (8–9) | 7.0 (6–8) | −18% | 2 → 2 | 56k → 89k | $0.037 → $0.084 | 3/3 · 3/3 |
| `repos/gobug` | 19.0 (18–22) | 14.9 (14–16) | −21% | 6 → 2 | 119k → 91k | $0.100 → $0.107 | 3/3 · 3/3 |
| `repos/gofeature` | 17.8 (17–20) | 14.7 (14–15) | −17% | 3 → 2 | 93k → 75k | $0.090 → $0.075 | 3/3 · 3/3 |
| `repos/pybug` | 38.8 (31–638) | 22.7 (20–30) | −41% | 9 → 2 | 180k → 89k | $0.141 → $0.100 | 3/3 · 3/3 |
| `repos/pyfeature` | 73.9 (57–89) | 44.6 (43–45) | −40% | 7 → 3 | 211k → 136k | $0.218 → $0.176 | 3/3 · 3/3 |
| `repos/rename` | 50.3 (50–72) | 55.6 (55–64) | +10% | 5 → 1 | 156k → 50k | $0.119 → $0.072 | 3/3 · 3/3 |
| `repos/review` | 9.4 (9–10) | 7.0 (7–8) | −25% | 2 → 2 | 58k → 64k | $0.044 → $0.049 | 3/3 · 3/3 |
| `repos/rsbug` | 32.0 (30–57) | 16.3 (16–17) | −49% | 7 → 3 | 238k → 109k | $0.144 → $0.091 | 3/3 · 3/3 |
| `repos/rsfeature` | 40.2 (39–44) | 32.4 (28–35) | −19% | 7 → 7 | 224k → 203k | $0.281 → $0.232 | 3/3 · 3/3 |
| `repos/zci` | 40.8 (31–44) | 28.3 (27–29) | −31% | 5 → 2 | 144k → 85k | $0.112 → $0.087 | 3/3 · 3/3 |
| `repos/zfeature` | 34.3 (33–44) | 28.2 (23–31) | −18% | 4 → 1 | 138k → 59k | $0.142 → $0.109 | 3/3 · 3/3 |
| `repos/zfix` | 43.6 (40–46) | 21.8 (16–38) | −50% | 6 → 1 | 199k → 52k | $0.143 → $0.073 | 3/3 · 3/3 |
<!-- /tasks -->

</details>
