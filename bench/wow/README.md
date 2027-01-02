# The free benchmark suite

Everyday things a developer with coding agents waits for, on WinferOS, macOS, Debian 13 and Windows 11. No model, no cost. `tests.json` has the tests,
the projects (axios, jotai, flask, each at a fixed version) and the checksums of every tool that's downloaded.

## Run it

Copy this folder (with `../wow.sh` and `../results.csv` if you also want to make the page there) to a Mac with [Lima](https://lima-vm.io), then:

```sh
./wow.sh all --rounds 2        # macOS, WinferOS, Debian, Windows, Windows, Debian, WinferOS, macOS
./wow.sh all --no-windows      # without Windows
./wow.sh winferos              # one round on one system (or macos, debian, windows)
./wow.sh compare               # the results so far
```

Each round is added to `results/<system>.json`. To start over, move that folder away. Try it first with `--quick`: two runs per test, kept apart in
`results/trial`, and never used for anything that's shown.

**Before it starts:** plug the computer in, shut every VM down, close what you can, and leave it alone. It checks that, refuses to start otherwise,
and takes a test again if somebody used the keyboard or mouse meanwhile. It deletes what it made, including its two VMs (`wow-winferos`, `wow-debian`).
Other VMs aren't touched, and two never run at once.

**So that it can't take the computer down,** `guard.py` watches from a process of its own. `./guard.py limits --memory 8` shows what it allows on your
computer; with 32 GB of memory and a VM of 8 GB:

| | Starts from | Stops at |
| --- | --- | --- |
| Memory available | 12 GB (the VM's and an eighth) | 3.2 GB (a tenth) |
| Swap | at most 4 GB in use | 2 GB more than at the start |
| Free disk | 14 GB | 8 GB |
| Processes of its own | | 250 |

It also stops a test that takes far too long. It only ever stops what the suite started, by process number, and its own VMs, by name. Every 2 seconds it
writes how the computer is doing to `~/Library/Logs/wow-bench/`. `./test_guard.py` tests it, without a VM and without using up any memory.

**If it's interrupted,** start the same command again: each test is saved when it's complete, and it goes on after the last one. `--fresh` starts the round over.

**Windows** has to be there already, in Parallels, with SSH that logs in by key: `--ssh winfer-vm` (the default) is its name for `ssh`, `--pvm <file>` the
VM if there is more than one. It opens the VM, copies `wow.ps1` in, and takes all times inside. Before it shuts Windows down it looks for open programs,
and stops if there are any, and the same before it measures. `--close steam` allows it to ask that program to quit (it's never forced; if it stays, the run
stops). Steam only hears that on the user's desktop, so it's asked by a one-time task in Windows' task scheduler, `wow-steam-quit`, which is removed right
after. That's the only thing the suite ever sets in Windows, and only with `--close`. `./wow.sh windows-programs` only shows what's open. What Windows itself runs, like Widgets and Copilot, stays on and is written into the results. Without SSH: put `wow.ps1` and `tests.json` into one folder in Windows and run

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File wow.ps1
```

which leaves `wow-windows.json` there. Nothing gets installed on any system, and Microsoft Defender stays as it is.

**It doesn't measure under load.** If the processor is busy or a process that isn't the suite's takes more than half a core, it waits, and says for what. After
30 seconds of that it names the process and pauses until it's gone. After half an hour it stops; a real run never measures instead. The same look follows each test
(taken again if something was running) and whenever Windows has been ended or restarted. After a restart of the computer, `all` goes on where it was.

**How Windows makes room.** When Windows is shut down, Parallels' `prl_naptd` may keep a core busy until the Mac is restarted. So by default Parallels Desktop is quit
instead, which suspends Windows (`--windows-end suspend`; `shutdown` is the other way). Before each round Windows is restarted from inside, unless it has just been
started. `./wow.sh windows-restart` and `windows-end` try both without measuring. If Parallels doesn't get quiet either way, `--windows-last` puts all rounds of Windows
at the end, and the page and ADVERTISING.md say so.

**Parallels' service is off while anything else is measured,** as its network helper also seems to get stuck when Lima makes VMs. Before each other system the suite makes
sure that no Parallels VM runs, waits for the service to end, calls `prlsrvctl shutdown` if it doesn't (never by force) and goes on only when the service and `prl_naptd` are gone. Opening Parallels Desktop starts it
again; after a whole run the suite does that itself. `./wow.sh parallels-off` tries it. A `prl_naptd` that's stuck already needs admin rights or a restart.

**If something fakes input,** like Caffeine, every longer test looks as if somebody had used the computer. With `--nobody-here "<why>"` you vouch that nobody does: keyboard and
mouse aren't looked at then, everything else is. The results, the page and ADVERTISING.md say in which rounds, and why.

**To measure an interrupted round again from its start:** `./wow.sh set-aside --system winferos --why "..."`. Its samples are kept in `results/set-aside/`, and the page and
ADVERTISING.md tell of it, with the reason as it's written there. Finished rounds stay, and `all` goes on with its plan. Tests it had
finished with sound checks still count. `results/notes.json` holds what a person has to add in words: a reason that turned out wrong, what's known of a single slow run, why rounds differ,
and what happened during the run. It holds no results; `check.py` compares every number on the cards, the page and in ADVERTISING.md with the samples.

**It never waits for ever.** A system that doesn't react to a signal within 2 minutes, or says nothing for 15, ends the run with a message. What an earlier run left in
Windows, processes and folders of ours, is removed at the next start. The tests of all this are `test_*.py`; they need no VM and no Windows.

## Show it

```sh
./make.py      # pictures, page and claims in share/, and ../../ADVERTISING.md
./check.py     # do they match the results? also looks for private details
```

`python3 wow/web.py` then makes `share/web/` for websites: WebP at double resolution, and a manifest with sizes, alt texts and captions in English and German.

The repository has the SVGs (the letters are outlines, so they need no font), the WebP versions and the page. The PNGs, about 45 MB, aren't in it: `make.py` makes them, with macOS's
`sips` or `rsvg-convert`. `web.py` needs `cwebp` and `sips`. `check.py` also looks at the PNGs if they're there.

Never edit those by hand. The words are in `claims.py`, `cards.py` (what's on each picture) and `make.py`, the numbers only in `results/`.
A picture isn't made if a text on it overlaps another, leaves its panel or is too small.

## How it's kept fair

- One system at a time, in an order that's reversed each round, after a pause, on a quiet computer.
- The two Lima VMs have the same size (4 CPUs, 8 GB) as the Windows VM. macOS runs natively on all cores, which helps it.
- One unmeasured run before each test, then the variants take turns. Medians of all runs, with the range and each round's median. If the rounds are more than
  25% apart, it says so and no claim is made from that test.
- "Faster" needs a 95% interval that stays clear of ±10%, and is rounded down.
- Of several usual ways on Windows (PowerShell 7, PowerShell 5.1), the faster one counts. Copies by hand, `robocopy`, `findstr` and the like are listed beside it.
- Debian's apt fetches one file at a time here. As it comes, it stood still for 30 s in most larger downloads (gcc: 33 s instead of 3.4), which would have been an unfair win.

Geist, the font in `assets/`, is under the SIL Open Font License (`assets/OFL.txt`).
