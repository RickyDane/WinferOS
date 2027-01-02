# Claims for WinferOS

<!-- Made by bench/wow/make.py from bench/wow/results/*.json and bench/results.csv. Don't edit: run it again. bench/wow/check.py tests it. -->

14 claims, ranked by effect. Say what's under "In fairness" wherever there's room for more than one sentence, and print the footnote with each. Every number is a median of real runs; "times faster" is rounded down.

- **Computer:** Apple M1 Pro, 10 cores, 32 GB, the same one for all systems, except in the agent benchmark (Claude Code, WinferOS 2.2).
- **WinferOS:** WinferOS 2.3-60a114b (Debian 13), release own build, sha256 65d35499db78, in a VM (Lima 2.3.1, Apple's Virtualization framework), 4 CPUs, 8 GB, xfs, Node v24.24.0, ripgrep 14.1.1, git version 2.47.3; rounds: 2
- **macOS:** macOS 27.2.1, natively, 10 CPUs, 32 GB, APFS, Node v24.24.0, ripgrep 16.0.0, git version 2.54.0 (Apple Git-156); rounds: 2
- **Debian 13:** Debian GNU/Linux 13 (trixie), in a VM (Lima 2.3.1, Apple's Virtualization framework), 4 CPUs, 8 GB, ext4, Node v24.24.0, ripgrep 14.1.1, git version 2.47.3; rounds: 2
- **Windows 11:** Windows 11 26H2 (Professional), in a VM (Parallels Desktop), 4 CPUs, 8 GB, NTFS, Node v24.24.0, ripgrep 16.0.0, git version 2.54.0.windows.1; rounds: 2; Microsoft Defender's real-time protection on
- **This WinferOS** is a build of the main branch (2.3-60a114b), newer than the last release. `bench/wow.sh all` measures the newest pre-release unless it gets this image with `--image`.
- **Rounds:** one system at a time, in turns with the order reversed each time, and no other VM running.
- **Keyboard and mouse:** Whether somebody used keyboard or mouse was checked before and after each test in macOS round 1. In WinferOS round 1, WinferOS round 2, macOS round 2, Debian 13 round 1, Debian 13 round 2, Windows 11 round 1, Windows 11 round 2 that check was switched off (the app Caffeine, which was to stay open, fakes input every 120 s). There it rests on the word of the person who ran it, and on the checks of processor load and other processes, which stayed on for every test.
- **Set aside:** A first round of WinferOS was broken off and set aside, and the round was measured again. The reason written down then: "Parallels' network helper had kept a processor core busy during it". That reason was wrong for the only test the round had finished: the helper began to take a core about a minute after that test had ended, and the checks before and after it found nothing. So its runs are valid and count. Counted from it: A new machine, ready for agents (160 s, 21.7 s, 20.1 s).
- **The run:** The run stopped three times and was continued each time; no round that was finished was measured again. After the first round of macOS the start check still saw the load of its own tests. Before the first and during the second round of Windows, Visual Studio's download helper was open in Windows; the test it interrupted, five npm worktrees, was measured again from its start.
- **The run:** A VPN was on during the whole run, for all systems. It may have slowed down what's downloaded: setting up the VMs and the first use of a tool.

## 1. A new npm worktree, ready to test, in 0.24 s: WinferOS fills it from your main checkout. npm ci on macOS: 2.01 s.

> Ein neuer npm-Worktree, bereit zum Testen, in 0,24 s: WinferOS füllt ihn aus deinem Haupt-Checkout. npm ci auf macOS: 2,01 s.

| | |
| --- | --- |
| Number | **8.2×**: 0.24 s against 2.01 s |
| **In fairness** | The comparison is with npm ci. Copying node_modules from the main checkout by hand takes 0.26 s on Debian 13 (cp -a, as fast as WinferOS), 2.35 s on macOS (cp -c, 9.6× as long as WinferOS) and 3.83 s on Windows 11 (robocopy /MT, 15× as long as WinferOS). On Linux the gain is that it happens by itself, not speed. |
| **Zur Fairness** | Verglichen wird mit npm ci. node_modules von Hand aus dem Haupt-Checkout zu kopieren dauert 0,26 s auf Debian 13 (cp -a, so schnell wie WinferOS), 2,35 s auf macOS (cp -c, 9,6-mal so lang wie WinferOS) und 3,83 s auf Windows 11 (robocopy /MT, 15-mal so lang wie WinferOS). Unter Linux ist der Gewinn, dass es von selbst geschieht, nicht das Tempo. |
| 95% interval | 7.99× to 8.5× |
| Compared with | macOS: `git worktree add && npm ci` |
| WinferOS does | `git worktree add, which WinferOS fills by itself` |
| Also | 11× against Debian 13 (2.69 s, 14 runs, same commands as in the comparison above); 111× against Windows 11 (27.1 s, 14 runs, same commands as in the comparison above, in Parallels, Defender on) |
| Footnote | Median of 14 and 14 runs (0.21 s–0.36 s against 1.98 s–2.34 s), 2027-01-01. WinferOS 2.3-60a114b in a VM (4 CPUs, 8 GB) against macOS 27.2.1 natively, without a VM, on all 10 cores and with 32 GB, same computer: Apple M1 Pro. axios, 631 packages, 15,000 files. WinferOS copies the installed packages from a sibling checkout, sharing their data on disk; macOS installs them with npm ci from a warm cache. |
| Fußnote | Median aus 14 bzw. 14 Läufen (0,21 s–0,36 s gegen 1,98 s–2,34 s), 01.01.2027. WinferOS 2.3-60a114b in einer VM (4 CPUs, 8 GB) gegen macOS 27.2.1 nativ, ohne VM, auf allen 10 Kernen und mit 32 GB, gleicher Rechner: Apple M1 Pro. axios, 631 Pakete, 15.000 Dateien. WinferOS kopiert die installierten Pakete aus einem Nachbar-Checkout und teilt dabei die Daten auf der Platte; macOS installiert sie mit npm ci aus warmem Cache. |
| Reproduce | `bench/wow.sh all` |

## 2. Same agent, same 71 tasks, 31% less time on WinferOS 2.2 than on macOS: 19.0 s instead of 27.6 s per task.

> Gleicher Agent, gleiche 71 Aufgaben, 31 % weniger Zeit auf WinferOS 2.2 als auf macOS: 19,0 s statt 27,6 s pro Aufgabe.

| | |
| --- | --- |
| Number | **−31%**: 19.0 s against 27.6 s |
| **In fairness** | An older version, WinferOS 2.2, and different computers: a cloud server against a laptop. One run in 213 failed on WinferOS and none on macOS. It wasn't repeated with the version measured here. |
| **Zur Fairness** | Eine ältere Version, WinferOS 2.2, und verschiedene Rechner: ein Cloud-Server gegen einen Laptop. Einer von 213 Läufen scheiterte auf WinferOS, keiner auf macOS. Mit der hier gemessenen Version wurde es nicht wiederholt. |
| Compared with | macOS: `claude -p <task>` |
| WinferOS does | `claude -p <task>` |
| Footnote | 71 tasks, 3 runs each per system, 426 runs in all, 31 Dec 2026; median per task, then the average. Claude Code with Claude Sonnet 5.6, high effort. WinferOS 2.2 on a cloud server (10 vCPUs, 32 GB) against macOS on a MacBook Pro (M1 Pro, 10 cores, 32 GB), so the hardware differs too. Passed: 212 of 213 against 213 of 213. |
| Fußnote | 71 Aufgaben, je System 3 Läufe, zusammen 426, 31.12.2026; Median je Aufgabe, dann Durchschnitt. Claude Code mit Claude Sonnet 5.6, hoher Aufwand. WinferOS 2.2 auf einem Cloud-Server (10 vCPUs, 32 GB) gegen macOS auf einem MacBook Pro (M1 Pro, 10 Kerne, 32 GB), die Hardware ist also auch verschieden. Bestanden: 212 von 213 gegen 213 von 213. |
| Reproduce | see BENCHMARKS.md, "Run it yourself" (about $20 per machine, and it uses your plan) |

## 3. grep through a whole node_modules in 22 ms. macOS's built-in search takes 1.18 s. With ripgrep it's 21 ms against 0.21 s.

> grep durch ein ganzes node_modules in 22 ms. Die eingebaute Suche von macOS braucht 1,18 s. Mit ripgrep sind es 21 ms gegen 0,21 s.

| | |
| --- | --- |
| Number | **53×**: 22 ms against 1.18 s |
| **In fairness** | These are different programs: each system's own. With ripgrep it's 21 ms on WinferOS (14.1.1), 26 ms on Debian 13 (14.1.1), 0.21 s on macOS (16.0.0), 0.44 s on Windows 11 (16.0.0). The versions differ, so that isn't a pure comparison of systems either. |
| **Zur Fairness** | Das sind verschiedene Programme: das jeweils eigene. Mit ripgrep sind es 21 ms auf WinferOS (14.1.1), 26 ms auf Debian 13 (14.1.1), 0,21 s auf macOS (16.0.0), 0,44 s auf Windows 11 (16.0.0). Die Versionen sind verschieden, auch das ist also kein reiner Systemvergleich. |
| 95% interval | 51.2× to 54.54× |
| Compared with | macOS: `grep -rnI createRequire node_modules` |
| WinferOS does | `grep -rnI createRequire node_modules` |
| Also | 6.0× against Debian 13 (0.13 s, 14 runs, same commands as in the comparison above); 49× against Windows 11 (1.08 s, 14 runs, same commands as in the comparison above, in Parallels, Defender on) |
| Footnote | Median of 14 and 14 runs (21 ms–25 ms against 1.17 s–1.21 s), 2027-01-01. WinferOS 2.3-60a114b in a VM (4 CPUs, 8 GB) against macOS 27.2.1 natively, without a VM, on all 10 cores and with 32 GB, same computer: Apple M1 Pro. One word in axios's node_modules; each system's built-in search (grep -rnI createRequire node_modules on macOS). |
| Fußnote | Median aus 14 bzw. 14 Läufen (21 ms–25 ms gegen 1,17 s–1,21 s), 01.01.2027. WinferOS 2.3-60a114b in einer VM (4 CPUs, 8 GB) gegen macOS 27.2.1 nativ, ohne VM, auf allen 10 Kernen und mit 32 GB, gleicher Rechner: Apple M1 Pro. Ein Wort im node_modules von axios; jeweils die eingebaute Suche (grep -rnI createRequire node_modules auf macOS). |
| Reproduce | `bench/wow.sh all` |

## 4. Five fresh npm worktrees, filled side by side, in 1.23 s: WinferOS fills them from your main checkout. npm ci on macOS: 7.92 s.

> Fünf frische npm-Worktrees, nebeneinander gefüllt, in 1,23 s: WinferOS füllt sie aus deinem Haupt-Checkout. npm ci auf macOS: 7,92 s.

| | |
| --- | --- |
| Number | **6.4×**: 1.23 s against 7.92 s |
| **In fairness** | The comparison is with npm ci. Copying node_modules from the main checkout by hand takes 0.66 s on Debian 13 (cp -a, faster than WinferOS), 4.97 s on macOS (cp -c, 4.0× as long as WinferOS) and 19.6 s on Windows 11 (robocopy /MT, 15× as long as WinferOS). On Linux the gain is that it happens by itself, not speed. |
| **Zur Fairness** | Verglichen wird mit npm ci. node_modules von Hand aus dem Haupt-Checkout zu kopieren dauert 0,66 s auf Debian 13 (cp -a, schneller als WinferOS), 4,97 s auf macOS (cp -c, 4,0-mal so lang wie WinferOS) und 19,6 s auf Windows 11 (robocopy /MT, 15-mal so lang wie WinferOS). Unter Linux ist der Gewinn, dass es von selbst geschieht, nicht das Tempo. |
| 95% interval | 6.38× to 6.56× |
| Compared with | macOS: `5 × git worktree add && npm ci` |
| WinferOS does | `5 × git worktree add, which WinferOS fills by itself` |
| Also | 4.2× against Debian 13 (5.26 s, 10 runs, same commands as in the comparison above); 72× against Windows 11 (88.6 s, 10 runs, same commands as in the comparison above, in Parallels, Defender on) |
| Footnote | Median of 10 and 10 runs (1.16 s–1.32 s against 7.64 s–8.33 s), 2027-01-01. WinferOS 2.3-60a114b in a VM (4 CPUs, 8 GB) against macOS 27.2.1 natively, without a VM, on all 10 cores and with 32 GB, same computer: Apple M1 Pro. Five worktrees of axios, filled side by side: copied from a sibling checkout on WinferOS, npm ci from a warm cache on macOS. |
| Fußnote | Median aus 10 bzw. 10 Läufen (1,16 s–1,32 s gegen 7,64 s–8,33 s), 01.01.2027. WinferOS 2.3-60a114b in einer VM (4 CPUs, 8 GB) gegen macOS 27.2.1 nativ, ohne VM, auf allen 10 Kernen und mit 32 GB, gleicher Rechner: Apple M1 Pro. Fünf Worktrees von axios, nebeneinander gefüllt: auf WinferOS aus einem Nachbar-Checkout kopiert, auf macOS mit npm ci aus warmem Cache. |
| Reproduce | `bench/wow.sh all` |

## 5. Claude Code needs 52% fewer tool calls on WinferOS 2.2 than on macOS: 2.0 instead of 4.3 per task.

> Claude Code braucht auf WinferOS 2.2 52 % weniger Tool-Aufrufe als auf macOS: 2,0 statt 4,3 pro Aufgabe.

| | |
| --- | --- |
| Number | **−52%**: 2.0 against 4.3 |
| **In fairness** | An older version, WinferOS 2.2, and different computers: a cloud server against a laptop. One run in 213 failed on WinferOS and none on macOS. It wasn't repeated with the version measured here. |
| **Zur Fairness** | Eine ältere Version, WinferOS 2.2, und verschiedene Rechner: ein Cloud-Server gegen einen Laptop. Einer von 213 Läufen scheiterte auf WinferOS, keiner auf macOS. Mit der hier gemessenen Version wurde es nicht wiederholt. |
| Compared with | macOS: `claude -p <task>` |
| WinferOS does | `claude -p <task>` |
| Footnote | 71 tasks, 3 runs each per system, 426 runs in all, 31 Dec 2026; median per task, then the average. Claude Code with Claude Sonnet 5.6, high effort. WinferOS 2.2 on a cloud server (10 vCPUs, 32 GB) against macOS on a MacBook Pro (M1 Pro, 10 cores, 32 GB), so the hardware differs too. Passed: 212 of 213 against 213 of 213. |
| Fußnote | 71 Aufgaben, je System 3 Läufe, zusammen 426, 31.12.2026; Median je Aufgabe, dann Durchschnitt. Claude Code mit Claude Sonnet 5.6, hoher Aufwand. WinferOS 2.2 auf einem Cloud-Server (10 vCPUs, 32 GB) gegen macOS auf einem MacBook Pro (M1 Pro, 10 Kerne, 32 GB), die Hardware ist also auch verschieden. Bestanden: 212 von 213 gegen 213 von 213. |
| Reproduce | see BENCHMARKS.md, "Run it yourself" (about $20 per machine, and it uses your plan) |

## 6. Five npm worktrees take 85 MB of disk together. With npm ci on macOS: 1.1 GB.

> Fünf npm-Worktrees brauchen zusammen 85 MB Platz. Mit npm ci auf macOS: 1,1 GB.

| | |
| --- | --- |
| Number | **13×**: 85 MB against 1.1 GB |
| **In fairness** | Copied by hand, they take 62 MB on macOS (cp -c), 1024 MB on Windows 11 (robocopy /MT), 1133 MB on Debian 13 (cp -a). Clones on macOS save even more. The space grows with what you change. |
| **Zur Fairness** | Von Hand kopiert brauchen sie 62 MB auf macOS (cp -c), 1024 MB auf Windows 11 (robocopy /MT), 1133 MB auf Debian 13 (cp -a). Klone auf macOS sparen sogar mehr. Der Platz wächst mit deinen Änderungen. |
| Compared with | macOS: `5 × git worktree add && npm ci` |
| WinferOS does | `5 × git worktree add, which WinferOS fills by itself` |
| Footnote | Free disk space before and after, median of 10 and 10 runs (85–85 MB against 1147–1149 MB), 2027-01-01. WinferOS 2.3-60a114b against macOS 27.2.1 natively, without a VM, on all 10 cores and with 32 GB. Five worktrees of axios; npm ci on macOS, shared copies (reflinks) on WinferOS, which grow with what you change. |
| Fußnote | Freier Platz vorher und nachher, Median aus 10 bzw. 10 Läufen (85–85 MB gegen 1147–1149 MB), 01.01.2027. WinferOS 2.3-60a114b gegen macOS 27.2.1 nativ, ohne VM, auf allen 10 Kernen und mit 32 GB. Fünf Worktrees von axios; npm ci auf macOS, geteilte Kopien (Reflinks) auf WinferOS, die mit deinen Änderungen wachsen. |
| Reproduce | `bench/wow.sh all` |

## 7. 31% fewer tokens for the same tasks on WinferOS 2.2 than on macOS: 74k instead of 107k per task.

> 31 % weniger Tokens für dieselben Aufgaben auf WinferOS 2.2 als auf macOS: 74k statt 107k pro Aufgabe.

| | |
| --- | --- |
| Number | **−31%**: 74k against 107k |
| **In fairness** | An older version, WinferOS 2.2, and different computers: a cloud server against a laptop. One run in 213 failed on WinferOS and none on macOS. It wasn't repeated with the version measured here. |
| **Zur Fairness** | Eine ältere Version, WinferOS 2.2, und verschiedene Rechner: ein Cloud-Server gegen einen Laptop. Einer von 213 Läufen scheiterte auf WinferOS, keiner auf macOS. Mit der hier gemessenen Version wurde es nicht wiederholt. |
| Compared with | macOS: `claude -p <task>` |
| WinferOS does | `claude -p <task>` |
| Footnote | 71 tasks, 3 runs each per system, 426 runs in all, 31 Dec 2026; median per task, then the average. Claude Code with Claude Sonnet 5.6, high effort. WinferOS 2.2 on a cloud server (10 vCPUs, 32 GB) against macOS on a MacBook Pro (M1 Pro, 10 cores, 32 GB), so the hardware differs too. Passed: 212 of 213 against 213 of 213. |
| Fußnote | 71 Aufgaben, je System 3 Läufe, zusammen 426, 31.12.2026; Median je Aufgabe, dann Durchschnitt. Claude Code mit Claude Sonnet 5.6, hoher Aufwand. WinferOS 2.2 auf einem Cloud-Server (10 vCPUs, 32 GB) gegen macOS auf einem MacBook Pro (M1 Pro, 10 Kerne, 32 GB), die Hardware ist also auch verschieden. Bestanden: 212 von 213 gegen 213 von 213. |
| Reproduce | see BENCHMARKS.md, "Run it yourself" (about $20 per machine, and it uses your plan) |

## 8. After an edit, winfer-check gives your agent 527 characters to read. The project's own pnpm test prints 10,578 characters on macOS.

> Nach einer Änderung gibt winfer-check deinem Agenten 527 Zeichen zu lesen. Das pnpm test des Projekts gibt auf macOS 10.578 Zeichen aus.

| | |
| --- | --- |
| Number | **20×**: 527 characters against 10,578 characters |
| **In fairness** | winfer-check runs only the related tests and sums them up. The same selection by hand prints 4,726 characters on Debian 13, 5,129 characters on Windows 11, 5,144 characters on macOS. It was measured only with all checks passing; a failure prints more. Other tools can be told to print less, too, and what it saves an agent wasn't measured. |
| **Zur Fairness** | winfer-check führt nur die zugehörigen Tests aus und fasst sie zusammen. Dieselbe Auswahl von Hand gibt 4.726 Zeichen auf Debian 13, 5.129 Zeichen auf Windows 11, 5.144 Zeichen auf macOS aus. Gemessen wurde nur, wenn alles bestand; ein Fehler gibt mehr aus. Auch andere Werkzeuge lassen sich auf weniger Ausgabe stellen, und was es einem Agenten spart, wurde nicht gemessen. |
| Compared with | macOS: `pnpm test` |
| WinferOS does | `winfer-check` |
| Footnote | Characters printed, median of 10 and 10 runs (525–527 against 10,416–10,581), 2027-01-01. WinferOS 2.3-60a114b against macOS 27.2.1. jotai, one file changed, all checks passed. |
| Fußnote | Ausgegebene Zeichen, Median aus 10 bzw. 10 Läufen (525–527 gegen 10.416–10.581), 01.01.2027. WinferOS 2.3-60a114b gegen macOS 27.2.1. jotai, eine Datei geändert, alle Prüfungen bestanden. |
| Reproduce | `bench/wow.sh all` |

## 9. A new pnpm worktree, ready to test, in 1.43 s: WinferOS fills it from your main checkout. pnpm install on macOS: 5.76 s.

> Ein neuer pnpm-Worktree, bereit zum Testen, in 1,43 s: WinferOS füllt ihn aus deinem Haupt-Checkout. pnpm install auf macOS: 5,76 s.

| | |
| --- | --- |
| Number | **4.0×**: 1.43 s against 5.76 s |
| **In fairness** | pnpm install takes 1.82 s on Debian 13 (1.2× as long as WinferOS), 5.76 s on macOS (4.0× as long as WinferOS) and 27.2 s on Windows 11 (19× as long as WinferOS), and 2.19 s on WinferOS itself. Against a plain Debian the gain is small. |
| **Zur Fairness** | pnpm install dauert 1,82 s auf Debian 13 (1,2-mal so lang wie WinferOS), 5,76 s auf macOS (4,0-mal so lang wie WinferOS) und 27,2 s auf Windows 11 (19-mal so lang wie WinferOS), auf WinferOS selbst 2,19 s. Gegen ein einfaches Debian ist der Gewinn klein. |
| 95% interval | 3.98× to 4.16× |
| Compared with | macOS: `git worktree add && pnpm install --offline --frozen-lockfile` |
| WinferOS does | `git worktree add, which WinferOS fills by itself` |
| Also | 19× against Windows 11 (27.2 s, 14 runs, same commands as in the comparison above, in Parallels, Defender on) |
| Don't name | Debian 13: the gain there is small, unclear or none |
| Footnote | Median of 14 and 14 runs (1.34 s–1.46 s against 5.40 s–6.03 s), 2027-01-01. WinferOS 2.3-60a114b in a VM (4 CPUs, 8 GB) against macOS 27.2.1 natively, without a VM, on all 10 cores and with 32 GB, same computer: Apple M1 Pro. jotai, about 78,000 files; offline from a filled store on macOS. |
| Fußnote | Median aus 14 bzw. 14 Läufen (1,34 s–1,46 s gegen 5,40 s–6,03 s), 01.01.2027. WinferOS 2.3-60a114b in einer VM (4 CPUs, 8 GB) gegen macOS 27.2.1 nativ, ohne VM, auf allen 10 Kernen und mit 32 GB, gleicher Rechner: Apple M1 Pro. jotai, etwa 78.000 Dateien; auf macOS offline aus einem gefüllten Store. |
| Reproduce | `bench/wow.sh all` |

## 10. Checked after an edit: winfer-check takes 3.79 s for format, lint, types and the related tests. The project's own pnpm test, with all tests, takes 6.83 s on macOS.

> Nach einer Änderung geprüft: winfer-check braucht 3,79 s für Format, Lint, Typen und die zugehörigen Tests. Das pnpm test des Projekts, mit allen Tests, braucht auf macOS 6,83 s.

| | |
| --- | --- |
| Number | **1.8×**: 3.79 s against 6.83 s |
| **In fairness** | winfer-check doesn't run all tests, only those related to the change. The same selection, put together by hand, takes 5.76 s on macOS (1.5× as long as WinferOS), 8.54 s on Debian 13 (2.2× as long as WinferOS) and 15.2 s on Windows 11 (3.9× as long as WinferOS). The same pnpm test takes 12.2 s on WinferOS, in its VM with fewer cores. Part of the gain is TypeScript 7, which anybody can install. |
| **Zur Fairness** | winfer-check führt nicht alle Tests aus, nur die zur Änderung gehörenden. Dieselbe Auswahl, von Hand zusammengestellt, dauert 5,76 s auf macOS (1,5-mal so lang wie WinferOS), 8,54 s auf Debian 13 (2,2-mal so lang wie WinferOS) und 15,2 s auf Windows 11 (3,9-mal so lang wie WinferOS). Dasselbe pnpm test dauert auf WinferOS 12,2 s, in seiner VM mit weniger Kernen. Ein Teil des Gewinns ist TypeScript 7, das jeder installieren kann. |
| 95% interval | 1.79× to 1.83× |
| Compared with | macOS: `pnpm test` |
| WinferOS does | `winfer-check` |
| Also | 3.5× against Debian 13 (13.7 s, 10 runs, same commands as in the comparison above); 6.9× against Windows 11 (26.4 s, 10 runs, same commands as in the comparison above, in Parallels, Defender on) |
| Footnote | Median of 10 and 10 runs (3.72 s–3.92 s against 6.79 s–7.37 s), 2027-01-01. WinferOS 2.3-60a114b in a VM (4 CPUs, 8 GB) against macOS 27.2.1 natively, without a VM, on all 10 cores and with 32 GB, same computer: Apple M1 Pro. jotai, one file changed. |
| Fußnote | Median aus 10 bzw. 10 Läufen (3,72 s–3,92 s gegen 6,79 s–7,37 s), 01.01.2027. WinferOS 2.3-60a114b in einer VM (4 CPUs, 8 GB) gegen macOS 27.2.1 nativ, ohne VM, auf allen 10 Kernen und mit 32 GB, gleicher Rechner: Apple M1 Pro. jotai, eine Datei geändert. |
| Reproduce | `bench/wow.sh all` |

## 11. 15% lower cost per task on WinferOS 2.2 than on macOS, at list prices: 9.0¢ instead of 10.5¢.

> 15 % geringere Kosten pro Aufgabe auf WinferOS 2.2 als auf macOS, zu Listenpreisen: 9,0¢ statt 10,5¢.

| | |
| --- | --- |
| Number | **−15%**: 9.0¢ against 10.5¢ |
| **In fairness** | An older version, WinferOS 2.2, and different computers: a cloud server against a laptop. One run in 213 failed on WinferOS and none on macOS. It wasn't repeated with the version measured here. |
| **Zur Fairness** | Eine ältere Version, WinferOS 2.2, und verschiedene Rechner: ein Cloud-Server gegen einen Laptop. Einer von 213 Läufen scheiterte auf WinferOS, keiner auf macOS. Mit der hier gemessenen Version wurde es nicht wiederholt. |
| Compared with | macOS: `claude -p <task>` |
| WinferOS does | `claude -p <task>` |
| Footnote | 71 tasks, 3 runs each per system, 426 runs in all, 31 Dec 2026; median per task, then the average. Claude Code with Claude Sonnet 5.6, high effort. WinferOS 2.2 on a cloud server (10 vCPUs, 32 GB) against macOS on a MacBook Pro (M1 Pro, 10 cores, 32 GB), so the hardware differs too. Passed: 212 of 213 against 213 of 213. |
| Fußnote | 71 Aufgaben, je System 3 Läufe, zusammen 426, 31.12.2026; Median je Aufgabe, dann Durchschnitt. Claude Code mit Claude Sonnet 5.6, hoher Aufwand. WinferOS 2.2 auf einem Cloud-Server (10 vCPUs, 32 GB) gegen macOS auf einem MacBook Pro (M1 Pro, 10 Kerne, 32 GB), die Hardware ist also auch verschieden. Bestanden: 212 von 213 gegen 213 von 213. |
| Reproduce | see BENCHMARKS.md, "Run it yourself" (about $20 per machine, and it uses your plan) |

## 12. git status in 1.6 ms. On macOS: 22 ms.

> git status in 1,6 ms. Auf macOS: 22 ms.

| | |
| --- | --- |
| Number | **13×**: 1.6 ms against 22 ms |
| **In fairness** | On Debian 13 it takes 2.0 ms, about the same (1.2×): most of the gain is Linux's, not WinferOS's. The versions of git differ, and macOS runs Apple's own. Nobody notices a single call; it counts because agents run it again and again. |
| **Zur Fairness** | Auf Debian 13 dauert es 2,0 ms, etwa gleich lang (1,2-mal): Der Gewinn kommt größtenteils von Linux, nicht von WinferOS. Die Versionen von git sind verschieden, und auf macOS läuft Apples eigenes. Einen einzelnen Aufruf bemerkt niemand; es zählt, weil Agenten es immer wieder aufrufen. |
| 95% interval | 12.71× to 13.82× |
| Compared with | macOS: `git status --short` |
| WinferOS does | `git status --short` |
| Also | 30× against Windows 11 (48 ms, 30 runs, same commands as in the comparison above, in Parallels, Defender on) |
| Don't name | Debian 13: the gain there is small, unclear or none |
| Footnote | Median of 30 and 30 runs (1.5 ms–2.2 ms against 20 ms–26 ms), 2027-01-01. WinferOS 2.3-60a114b in a VM (4 CPUs, 8 GB) against macOS 27.2.1 natively, without a VM, on all 10 cores and with 32 GB, same computer: Apple M1 Pro. axios, a repository of ordinary size; git 2.47.3 on WinferOS, 2.54.0 on macOS. |
| Fußnote | Median aus 30 bzw. 30 Läufen (1,5 ms–2,2 ms gegen 20 ms–26 ms), 01.01.2027. WinferOS 2.3-60a114b in einer VM (4 CPUs, 8 GB) gegen macOS 27.2.1 nativ, ohne VM, auf allen 10 Kernen und mit 32 GB, gleicher Rechner: Apple M1 Pro. axios, ein Repository gewöhnlicher Größe; git 2.47.3 auf WinferOS, 2.54.0 auf macOS. |
| Reproduce | `bench/wow.sh all` |

## 13. A new machine with Claude Code and Codex in 21.9 s, once its disk image is there. A plain Debian 13, set up by a script: 35.7 s.

> Eine neue Maschine mit Claude Code und Codex in 21,9 s, sobald ihr Image geladen ist. Ein einfaches Debian 13, per Skript eingerichtet: 35,7 s.

| | |
| --- | --- |
| Number | **1.6×**: 21.9 s against 35.7 s |
| **In fairness** | Debian was set up by a script; a person who looks the steps up takes longer. Both download the agents, Debian its packages as well, so it depends on the connection. macOS and Windows need no VM and weren't measured here. |
| **Zur Fairness** | Debian wurde per Skript eingerichtet; ein Mensch, der die Schritte nachschlägt, braucht länger. Beide laden die Agenten herunter, Debian auch seine Pakete, es hängt also von der Leitung ab. macOS und Windows brauchen keine VM und wurden hier nicht gemessen. |
| 95% interval | 1.57× to 1.69× |
| Compared with | Debian 13: `limactl start, apt-get, the agents' installers` |
| WinferOS does | `install.sh` |
| Footnote | Median of 9 and 6 runs (20.1 s–160 s against 34.6 s–38.2 s), 2027-01-01. WinferOS 2.3-60a114b in a VM (4 CPUs, 8 GB) against Debian 13 in a VM of the same size, same computer: Apple M1 Pro. New VM from a disk image that's downloaded already; agents (and Debian's packages) come from the network, so it depends on the connection. One of the 9 runs on WinferOS took 160 s, probably because a download inside the VM stood still, which can't be proven. |
| Fußnote | Median aus 9 bzw. 6 Läufen (20,1 s–160 s gegen 34,6 s–38,2 s), 01.01.2027. WinferOS 2.3-60a114b in einer VM (4 CPUs, 8 GB) gegen Debian 13 in einer gleich großen VM, gleicher Rechner: Apple M1 Pro. Neue VM aus schon geladenem Image; Agenten (und Debians Pakete) kommen aus dem Netz, hängt also von der Leitung ab. Einer der 9 Läufe auf WinferOS dauerte 160 s, vermutlich, weil ein Download in der VM stockte, was sich nicht beweisen lässt. |
| Reproduce | `bench/wow.sh all` |

## 14. Start the VM and run a command: 2.93 s. Debian: 6.39 s.

> VM starten und einen Befehl ausführen: 2,93 s. Debian: 6,39 s.

| | |
| --- | --- |
| Number | **2.1×**: 2.93 s against 6.39 s |
| **In fairness** | Only against Debian's own cloud image, in the same VM program. macOS and Windows weren't measured here. |
| **Zur Fairness** | Nur gegen Debians eigenes Cloud-Image, im selben VM-Programm. macOS und Windows wurden hier nicht gemessen. |
| 95% interval | 1.99× to 2.35× |
| Compared with | Debian 13: `limactl start` |
| WinferOS does | `limactl start` |
| Footnote | Median of 10 and 10 runs (2.91 s–2.98 s against 5.81 s–6.92 s), 2027-01-01. WinferOS 2.3-60a114b in a VM (4 CPUs, 8 GB) against Debian 13 in a VM of the same size, same computer: Apple M1 Pro. limactl start until the first command answers. |
| Fußnote | Median aus 10 bzw. 10 Läufen (2,91 s–2,98 s gegen 5,81 s–6,92 s), 01.01.2027. WinferOS 2.3-60a114b in einer VM (4 CPUs, 8 GB) gegen Debian 13 in einer gleich großen VM, gleicher Rechner: Apple M1 Pro. limactl start bis zur Antwort auf den ersten Befehl. |
| Reproduce | `bench/wow.sh all` |

## Where WinferOS loses

| What | WinferOS | Faster there |
| --- | --- | --- |
| Type check (tsc) | 2.45 s | macOS: 1.90 s, 1.2× as fast |
| All unit tests (vitest) | 8.35 s | macOS: 5.15 s, 1.6× as fast |
| git worktree add && npm ci, the same commands | 2.68 s | macOS: 2.01 s, 1.3× as fast |
| pnpm test, the same command | 12.2 s | macOS: 6.83 s, 1.7× as fast |
| The related checks by hand, the same commands | 7.73 s | macOS: 5.76 s, 1.3× as fast |
| New Python worktree (uv) | 0.27 s | Debian 13: 0.14 s, 1.8× as fast |
| Copy a node_modules | 0.24 s | Debian 13: 0.21 s, 1.1× as fast (a small lead or few runs) |
| Delete a node_modules | 0.15 s | Debian 13: 81 ms, 1.8× as fast |
| Start node | 17 ms | Debian 13: 14 ms, 1.2× as fast |
| First use of gcc | 7.66 s | Debian 13: 6.41 s, 1.1× as fast (a small lead or few runs) |
| Five npm worktrees at once, copied by hand there | 1.23 s | Debian 13: 0.66 s, 1.8× as fast |
| git worktree add && pnpm install, the same commands | 2.19 s | Debian 13: 1.82 s, 1.2× as fast |

## Don't claim this

- **Ties.** Copy a node_modules (about the same as on Debian 13); Type check (tsc) (about the same as on Debian 13); First use of sqlite3 (about the same as on Debian 13); First use of gcc (about the same as on Debian 13).
- **"Nobody else can do this" about worktrees.** Copying node_modules by hand is fast, too, and on Linux as fast. The gain is over npm ci, and that it happens by itself.
- **"111× faster than Windows" for worktrees.** True against npm ci, but robocopy does it in 3.83 s, which makes it 15×. Windows also ran in another VM program, with Defender on.
- **"Python worktrees are faster, too".** Filling one by itself takes 0.27 s on WinferOS, and a plain uv sync on the same WinferOS 0.21 s. Debian is faster with both.
- **"winfer-check saves N times the tokens".** Only the characters it prints were counted, and only with all checks passing. No agent run has shown what that saves.
- **winfer-check "runs all tests".** It runs those related to the change.
- **"Search is N times faster" without "built-in".** With ripgrep it's 21 ms on WinferOS (14.1.1), 26 ms on Debian 13 (14.1.1), 0.21 s on macOS (16.0.0), 0.44 s on Windows 11 (16.0.0).
- **"Starts a shell 401× faster than Windows".** bash and PowerShell are two different programs (0.5 ms and 0.19 s). It only matters because an agent starts one for each command.
- **"Copies files faster".** Than macOS and Windows, yes, but a plain Debian takes 0.21 s against 0.24 s. That's Linux, not WinferOS.
- **"Takes less memory".** Right after the setup 464 MB are in use on WinferOS and 328 MB on Debian, which has no winferd running.
- **Find files by name on WinferOS, as an exact number.** The rounds don't agree: 3.5 ms, 2.8 ms. The difference is less than a thousandth of a second, at the edge of what this way of timing can tell. No claim is made from it.
- **First use of go on Debian 13, as an exact number.** The rounds don't agree: 11.1 s, 16.0 s. Two of the three runs in the second round were slow. Its packages are downloaded each time, and the connection differs from hour to hour. No claim is made from it.
- **Agent numbers for a newer version than 2.2.** The 71 tasks ran on WinferOS 2.2, on other hardware than the Mac. They weren't repeated since.
- **Fewer tokens from better file lookup.** The newer winfer-context finds the right files more often, but nobody has measured with live agents what that saves.
- **"Agents run commands faster".** In the agent benchmark the median shell call took longer on WinferOS (141 ms against 94 ms). There were fewer of them.
- **The 1 GB kill test, 12,000 connections, minified files, dead networks.** Real fixes, but rare cases, and measured against older WinferOS versions only.
- **"Compiles faster".** macOS on the bare computer was 1.8 to 3.2 times faster at compiling in the earlier comparison. Nothing newer was measured.

## Cards

Each has its comparison and the fairer numbers printed on it, and all but the main one their footnote. Bars go from fastest to slowest. Each comes dark and light, as `-wide-` (1200 × 675) and `-square-` (1080 × 1080); all measurements are one tall picture. If you post only one, post the main one: `-tall-` (4:5, 2160 × 2700) for feeds, `-wide-` (3200 × 1800) for everything else. The PNGs aren't in the repository, as they are large: `bench/wow/make.py` makes them in `bench/wow/share/` on a Mac. The SVGs are there under the same names, and WebP versions in `bench/wow/share/web/`.

### The main one

![The main one](bench/wow/share/web/winferos-main-tall-dark.webp)

- −52% Tool calls per task, WinferOS 2.2 on a cloud server against macOS on an M1 Pro
- −31% Tokens per task, WinferOS 2.2 on a cloud server against macOS on an M1 Pro
- −31% Time per task, WinferOS 2.2 on a cloud server against macOS on an M1 Pro
- −15% Cost per task, WinferOS 2.2 on a cloud server against macOS on an M1 Pro
- 8.2× New npm worktree (vs npm ci), against macOS; By hand: Debian 13 0.26 s · macOS 2.35 s
- 13× Disk, 5 worktrees (vs npm ci), against macOS; By hand: macOS 62 MB · Debian 13 1.1 GB
- 53× Search node_modules (built-in), against macOS; ripgrep: 21 ms · Debian 13 26 ms · macOS 0.21 s
- 13× git status, against macOS; Most of this gain is Linux's
- 1.8× Check an edit (vs all tests), against macOS; Same checks: macOS 5.76 s · Debian 13 8.54 s
- 20× Check output (vs all tests), against macOS; Same checks: Debian 13 4,726 · macOS 5,144

How it was measured, to post beside it: Speed: medians of 10 to 30 runs, 2027-01-01. WinferOS 2.3-60a114b in a VM with 4 CPUs, 8 GB; macOS 27.2.1 natively, without a VM, on all 10 cores and with 32 GB; Debian 13 in a VM of the same size; Windows 11 (NTFS, Defender on) in a Parallels VM of the same size. Apple M1 Pro, same computer for all. npm worktree: axios, 631 packages, from a warm cache. By hand: cp -a on Debian, cp -c on macOS. Check: jotai, related tests against pnpm test. Search: grep, on Windows findstr; ripgrep 14.1.1 on WinferOS and Debian 13, 16.0.0 on macOS and Windows 11. Agents: 71 tasks, 426 runs, median per task, then the average; Claude Sonnet 5.6, high effort; list prices. Cloud server: 10 vCPUs, 32 GB. Passed: WinferOS 212 of 213, macOS 213 of 213. github.com/RickyDane/WinferOS

Files: `card-main-tall-dark.png`, `card-main-tall-light.png`, `card-main-wide-dark.png`, `card-main-wide-light.png`

### Worktrees

![Worktrees](bench/wow/share/web/winferos-worktrees-wide-dark.webp)

- 8.2× New npm worktree, ready to test (others: npm ci), vs npm ci on macOS
- 53× Search node_modules, built-in tools, vs grep on macOS
- 6.4× Five npm worktrees (others: npm ci), vs npm ci on macOS

Files: `card-wide-dark.png`, `card-wide-light.png`, `card-square-dark.png`, `card-square-light.png`

### Agents at work

![Agents at work](bench/wow/share/web/winferos-agents-wide-dark.webp)

- −52% Tool calls per task, WinferOS 2.2 on a cloud server against macOS on an M1 Pro
- −31% Time per task, WinferOS 2.2 on a cloud server against macOS on an M1 Pro
- −31% Tokens per task, WinferOS 2.2 on a cloud server against macOS on an M1 Pro
- −15% Cost per task, at list prices, WinferOS 2.2 on a cloud server against macOS on an M1 Pro

Files: `card-agents-wide-dark.png`, `card-agents-wide-light.png`, `card-agents-square-dark.png`, `card-agents-square-light.png`

### Against Windows 11

![Against Windows 11](bench/wow/share/web/winferos-windows-wide-dark.webp)

- 111× New npm worktree, ready to test, vs npm ci; 15× vs robocopy
- 19× New pnpm worktree, ready to test, vs pnpm install
- 49× Search node_modules, grep vs findstr; 21× ripgrep on both
- 6.9× Check after an edit, vs pnpm test; 3.9× vs same checks
- 30× git status, vs Git for Windows

Files: `card-windows-wide-dark.png`, `card-windows-wide-light.png`, `card-windows-square-dark.png`, `card-windows-square-light.png`

### Everyday work

![Everyday work](bench/wow/share/web/winferos-everyday-wide-dark.webp)

- 4.0× New pnpm worktree, ready to test, vs pnpm install on macOS
- 1.8× Check after an edit (others: pnpm test, all tests), vs pnpm test on macOS
- 13× Disk space for five npm worktrees (others: npm ci), vs npm ci on macOS
- 13× git status, vs Apple's git on macOS

Files: `card-everyday-wide-dark.png`, `card-everyday-wide-light.png`, `card-everyday-square-dark.png`, `card-everyday-square-light.png`

### Machines

![Machines](bench/wow/share/web/winferos-machines-wide-dark.webp)

- 1.6× A new machine, ready for agents, vs plain Debian 13
- 2.1× Start the VM and run a command, vs plain Debian 13

Files: `card-machines-wide-dark.png`, `card-machines-wide-light.png`, `card-machines-square-dark.png`, `card-machines-square-light.png`

### Overview

![Overview](bench/wow/share/web/winferos-overview-wide-dark.webp)

- 8.2× New npm worktree (0.24 s vs 2.01 s, npm ci on macOS)
- 53× Search node_modules (22 ms vs 1.18 s, grep on macOS)
- 13× Disk for five worktrees (85 MB vs 1.1 GB, npm ci on macOS)
- 1.8× Check after an edit (3.79 s vs 6.83 s, pnpm test on macOS)
- 20× Check output to read (527 vs 10,578 characters, pnpm test on macOS)
- −52% Tool calls per task (2.0 vs 4.3, Claude Code on macOS)
- −31% Time per task (19.0 s vs 27.6 s, Claude Code on macOS)
- 2.1× Start the VM (2.93 s vs 6.39 s, Debian 13)

Files: `card-overview-wide-dark.png`, `card-overview-wide-light.png`, `card-overview-square-dark.png`, `card-overview-square-light.png`

### Five comparisons

![Five comparisons](bench/wow/share/web/winferos-five-wide-dark.webp)

- 8.2× New npm worktree, ready to test (others: npm ci), vs npm ci on macOS
- 4.0× New pnpm worktree, ready to test, vs pnpm install on macOS
- 53× Search node_modules, built-in tools, vs grep on macOS
- 1.8× Check after an edit (others: pnpm test, all tests), vs pnpm test on macOS
- 13× git status, vs Apple's git on macOS

Files: `card-five-wide-dark.png`, `card-five-wide-light.png`, `card-five-square-dark.png`, `card-five-square-light.png`

### All measurements

![All measurements](bench/wow/share/web/winferos-all-tall-dark.webp)

- All 20 tests with every way of doing them, without multiples

Files: `card-all-tall-dark.png`, `card-all-tall-light.png`
