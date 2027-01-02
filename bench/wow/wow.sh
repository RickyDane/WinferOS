#!/bin/sh
# WinferOS against what you use today: everyday things a developer with coding agents waits for, without any model.
#
#   ./wow.sh macos | winferos | debian | windows     one round on that system, added to results/<system>.json
#   ./wow.sh all [--rounds 2]                         all of them, one after another, each round in the opposite order
#   ./wow.sh windows-restart | windows-end            tries what happens to Windows between rounds, without measuring
#   ./wow.sh parallels-off                            turns Parallels' service off, if none of its VMs runs, and shows what's left
#   ./wow.sh set-aside --system winferos --why "..."  an interrupted round starts over; its samples are kept
#   ./wow.sh windows-programs [--close steam]         what's open in Windows, which has to run already; changes nothing without --close
#   ./wow.sh compare                                  the results so far, in the terminal
#   ./wow.sh clean                                    remove what it keeps between rounds (disk images)
#
# Options: --trial (other VMs may run; the numbers are marked as a trial and kept apart), --quick (2 runs per test, a trial too),
#   --only <test,test> (a trial too), --cpus 4, --memory 8 (GB, of the Lima VMs), --tag <WinferOS release>, --image <file> and
#   --installer <install.sh> (a WinferOS build of your own), --settle 60 (seconds between
#   systems), --no-windows (for all), --ssh winfer-vm (how Windows is reached), --pvm <file> (the Parallels VM),
#   --windows-end suspend | shutdown (how it makes room; suspend quits Parallels Desktop), --windows-last (all its rounds at the end),
#   --nobody-here "<why>" (you vouch that nobody uses the computer: keyboard and mouse aren't looked at, and the results say so and why),
#   --close steam (programs in Windows that may be asked to quit; never forced)
#
# On a Mac it makes the two Lima VMs itself and deletes them again. Windows has to be there already, in Parallels and with SSH; without
# that, wow.ps1 runs there by hand. It never runs two systems at once, refuses to start while another VM runs, and takes a test again if
# somebody used the computer meanwhile. On Linux it measures the machine it's on. Nothing gets installed: what it needs goes into a work
# folder in ~/Library/Caches (on Linux /var/tmp, on Windows %TEMP%) and is removed at the end.
# On a Mac guard.py watches over it and stops it before the computer gets short of memory; its log is in ~/Library/Logs/wow-bench.
# An interrupted round goes on after its last complete test when the same command is started again (--fresh starts over).
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
PATH="$PATH:/opt/homebrew/bin:/usr/local/bin:$HOME/.local/share/winfer-os/lima/bin"
# The system's own Python, which Apple's command line tools (git) bring as well.
python=/usr/bin/python3; [ -x "$python" ] || python=python3
exec "$python" -B "$here/host.py" "$@"
