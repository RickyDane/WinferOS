#!/bin/bash
# Checks a WinferOS machine from the inside, as root. It installs a few small packages and cleans up its
# own files, so better not on a machine that's in use:
#
#   limactl shell --workdir / <name> sudo bash -s < test/machine.sh
set -u
failed=0
ok() { # <what> <command...>
  local what="$1" out
  shift
  if out="$("$@" 2>&1)"; then echo "ok      $what"; else echo "FAILED  $what: ${out:0:400}"; failed=1; fi
}
is() { [ "$1" = "$2" ] || { echo "'$1' instead of '$2'"; return 1; }; }
has() { grep -qF -- "$2" <<< "$1" || { echo "no '$2' in: $1"; return 1; }; }
fails() { ! "$@"; }

. /etc/winfer-os.conf
AGENT_HOME="$(getent passwd "$USER_NAME" | cut -d: -f6)"
RUNTIME="/run/user/$(id -u "$USER_NAME")"
# As an agent's terminal has it: a login shell of the user.
agent() { su - "$USER_NAME" -c "$1"; }
LIB=/usr/local/lib/winfer-os

echo "--- system"
ok "winfer-os reports the machine as ready" bash -c 'winfer-os | jq -e ".os == \"WinferOS\" and .winferd == \"running\""'
ok "nothing failed to start" is "$(systemctl --failed --no-legend)" ""
ok "logs are on the disk, where they survive a restart" has "$(journalctl --header -q)" "File path: /var/log/journal/"
ok "swap is compressed memory" has "$(swapon --show=NAME --noheadings)" /dev/zram0
[ "$(getconf PAGESIZE)" != 16384 ] || ok "16 KB pages keep no memory back for fragmentation" is "$(sysctl -n vm.watermark_boost_factor)" 0
ok "SSH takes no passwords" has "$(sshd -T)" "passwordauthentication no"
ok "the firewall drops what isn't asked for" has "$(nft list chain inet winfer_os input)" "policy drop"
# Asked again and again, as an update of systemd itself cuts off whoever waits for it.
systemctl start --no-block winfer-os-update.service
for _ in $(seq 300); do
  sleep 1
  case "$(systemctl show winfer-os-update.service -P ActiveState 2>/dev/null)" in inactive | failed) break ;; esac
done
ok "updates run without errors" is "$(systemctl show winfer-os-update.service -P Result)" success
if [ -e /etc/systemd/system/winfer-seed.service ]; then
  [ "$(uname -m)" != aarch64 ] || ok "16 KB memory pages" is "$(getconf PAGESIZE)" 16384
  ok "XFS" is "$(findmnt -no FSTYPE /)" xfs
  ok "the root file system fills the disk" bash -c '[ $(($(lsblk -bnro SIZE "$(findmnt -no SOURCE /)") / 1048576)) -ge $(($(lsblk -bnro SIZE "/dev/$(lsblk -nro PKNAME "$(findmnt -no SOURCE /)")" | head -n 1) / 1048576 - 600)) ]'
  # XFS's last allocation group is at least 64 MiB. A smaller one is nearly full, and XFS won't clone files in it
  # (cp: "No space left on device").
  ok "the last allocation group isn't a runt" python3 -I -c '
import struct
dev = next(l.split()[0] for l in open("/proc/mounts") if l.split()[1] == "/")
sb = open(dev, "rb").read(512)
bs, blocks, agblocks, agcount = struct.unpack_from(">I", sb, 4)[0], struct.unpack_from(">Q", sb, 8)[0], struct.unpack_from(">I", sb, 84)[0], struct.unpack_from(">I", sb, 88)[0]
last = blocks - (agcount - 1) * agblocks
assert last >= 64 * 2 ** 20 // bs, "%d groups, last %d blocks of %d" % (agcount, last, agblocks)'
  ok "Python's own files are compiled" bash -c '[ "$(find /usr/lib/python3* -name "*.pyc" | wc -l)" -gt 500 ]'
  ok "the running kernel has a boot entry" bash -c 'ls /boot/efi/loader/entries/*"$(uname -r)"*.conf'
fi

if [ "$(systemd-detect-virt)" = apple ]; then
  ok "freed disk space goes back to the Mac every hour" is "$(systemctl show winfer-trim.timer -P ActiveState -P Unit | xargs)" "fstrim.service active"
else
  ok "no hourly trim outside a Mac" is "$(systemctl show winfer-trim.timer -P ActiveState)" inactive
fi
ok "it starts again after a kernel panic" is "$(cat /proc/sys/kernel/panic)" 10
ok "winfer-os tells what went wrong" bash -c 'winfer-os | jq -e ".oomKills >= 0 and (.failedServices | type) == \"array\" and (.clockSynced | type) == \"boolean\""'
ok "git writes commits to the disk" is "$(agent 'git config core.fsync; git config core.fsyncMethod')" $'all\nbatch'
ok "git checks out files on all cores" is "$(agent 'git config checkout.workers')" 0
ok "commands over SSH find the user's programs" has "$(sshd -T -C "user=$USER_NAME,host=x,addr=192.0.2.1" | grep -i '^setenv')" "PATH=$AGENT_HOME/.local/bin:"
ok "but root's don't" fails grep -qi '^setenv.*/.local/bin' <<< "$(sshd -T -C user=root,host=x,addr=192.0.2.1)"

echo "--- text tools"
TOOLS="cat cut dir egrep fgrep find grep head ls nl sed sort tail uniq vdir wc"
ours() { for n in $TOOLS; do is "$(readlink -f "$(command -v "$n")")" /usr/bin/agent-tools || return 1; done; }
ok "they are WinferOS's own" ours
ok "and know GNU's options" is "$(printf 'b 2\na 10\n' | sort -k2,2nr | sed -E 's/(.) (.*)/\2\1/;w /dev/stderr' 2>/dev/null | grep -oP '\d+(?=a)')" 10
ok "Debian's updates leave them alone" bash -c 'DEBIAN_FRONTEND=noninteractive apt-get -qq -y install --reinstall coreutils findutils grep sed && dpkg --audit'
ok "and they're still there afterwards" ours
ok "without leftovers" is "$(find /usr/bin -name '*.new' -o -name '*.gnu' -o -name '*.dpkg-*')" ""

echo "--- agents' surroundings"
ok "a login shell has the settings" has "$(agent env)" PAGER=cat
ok "winferd's processes have them" bash -c "tr '\0' '\n' < /proc/$(runuser -u "$USER_NAME" -- env XDG_RUNTIME_DIR="$RUNTIME" systemctl --user show winferd -P MainPID)/environ | grep -qx PAGER=cat"
ok "a killed command doesn't stop winferd" is "$(runuser -u "$USER_NAME" -- env XDG_RUNTIME_DIR="$RUNTIME" systemctl --user show winferd -P OOMPolicy)" continue
ok "the guide is there" has "$(cat /etc/claude-code/CLAUDE.md)" "runs WinferOS"
ok "node is 24, not Debian's" has "$(agent 'node --version')" v24.
ok "pnpm comes in the version a project asks for" is "$(agent 'cd "$(mktemp -d)" && echo "{\"packageManager\":\"pnpm@10.33.0\"}" > package.json && pnpm --version' 2>/dev/null)" 10.33.0

ok "there's a python" has "$(agent 'python --version')" "Python 3"
ok "Perl explains its messages" perl -e 'use diagnostics;'
ok "the native type checker runs" has "$(agent "$LIB/typescript/lib/tsc --version")" "Version 7"

echo "--- context with the prompt"
ok "Claude Code's settings are valid" jq -e '(.hooks.UserPromptSubmit[0].hooks | length == 3) and .hooks.SessionStart[0].matcher == "compact"' /etc/claude-code/managed-settings.d/50-winfer-os.json
ok "so are Codex's" python3 -c 'import tomllib; tomllib.load(open("/etc/codex/requirements.toml", "rb"))["hooks"]["UserPromptSubmit"]'
dir="$(runuser -u "$USER_NAME" -- mktemp -d)"
agent "cd $dir && git init -q . && echo 'export const sayHello = () => 1' > greet.js && echo 'TOKEN=sayHello' | tee .env app.env >/dev/null && echo 'sayHello()' > use.js && echo unrelated > other.js && ln -s /etc/winfer-os.conf sayHello.md && git add -A && git -c user.name=t -c user.email=t@t commit -qm 1"
ask() { agent "echo '{\"prompt\":\"Make sayHello return 2 instead\",\"cwd\":\"$dir\",\"session_id\":\"$RANDOM\"}' | winfer-context --hook $1" | jq -r .hookSpecificOutput.additionalContext; }
out="$(ask "")"
ok "the file a prompt is about comes with it" has "$out" "export const sayHello"
ok "but no secrets" fails has "$out" "TOKEN="
ok "nor what a link leads to" fails has "$out" "USER_NAME="
ok "the first of three parts has it, too" has "$(ask 1/3)" "export const sayHello"
agent "cd $dir && mkdir -p src/build && for i in \$(seq 14); do for n in \$(seq 10); do echo 'sayHello(\"a line of some length, so that they do not all fit\")'; done > src/build/\$i.js; done"
ok "a list of places that's too long says so" has "$(ask "")" "NOT shown here"
rm -rf -- "$dir"

echo "--- commands on first use"
DEBIAN_FRONTEND=noninteractive apt-get -qq purge -y bc >/dev/null 2>&1
ok "a missing command installs itself and answers" is "$(agent 'echo 6*7 | bc' 2>/dev/null)" 42
ok "then it's Debian's own" is "$(agent 'command -v bc')" /usr/bin/bc
for what in CC CXX; do
  ok "what Python compiles with can be had ($what)" agent "command -v \$(python3 -c 'import sysconfig; print(sysconfig.get_config_var(\"$what\").split()[0])')"
done
ok "an unknown command stays unknown" bash -c "! runuser -u $USER_NAME -- bash -lc nosuchcommand 2>/dev/null"
if [ "$SUDO" = 1 ]; then ok "agents can become root" is "$(agent 'sudo -n id -u')" 0; else ok "it's no way to become root" fails agent 'sudo -n true'; fi
DEBIAN_FRONTEND=noninteractive apt-get -qq purge -y tree dos2unix >/dev/null 2>&1
log="$(mktemp)"
DEBIAN_FRONTEND=noninteractive apt-get -qq -y install tree >"$log" 2>&1 & first=$!
ok "two installs at once both work" bash -c 'DEBIAN_FRONTEND=noninteractive apt-get -qq -y install dos2unix'
# Waited for here: in ok's subshell it's no child, so `wait` failed there whenever the first one ended last.
code=0; wait "$first" || code=$?
ended() { [ "$1" = 0 ] || { echo "exit code $1: $(tail -n 5 "$2")"; return 1; }; }
ok "also the first one" ended "$code" "$log"
rm -f -- "$log"
# The locks that apt itself doesn't wait for: somebody else gets the package lists, or only downloads.
for lock in /var/cache/apt/archives/lock /var/lib/apt/lists/lock; do
  if [ "$lock" = /var/lib/apt/lists/lock ]; then
    # Getting the lists anew takes an emulated processor (arm64 in CI) almost three minutes.
    [ "$(systemd-detect-virt)" != qemu ] || { echo "skipped: winfer-install waits for $lock (this processor is emulated)"; continue; }
    # Lists of five days ago, so that it gets them.
    find /var/lib/apt/lists -maxdepth 1 -name '*_Packages*' -exec touch -d '5 days ago' {} +
  fi
  DEBIAN_FRONTEND=noninteractive apt-get -qq purge -y tree >/dev/null 2>&1
  held="$(mktemp)"
  python3 -I -c 'import fcntl, sys, time
f = open(sys.argv[1], "a"); fcntl.lockf(f, fcntl.LOCK_EX); print("held", flush=True); time.sleep(4)' "$lock" > "$held" & holder=$!
  for _ in $(seq 50); do grep -q held "$held" && break; sleep 0.1; done
  ok "winfer-install waits for $lock" agent 'winfer-install tree'
  wait "$holder"; rm -f -- "$held"
done
# The lists that hadn't changed still have that date: the next installs would get them again.
find /var/lib/apt/lists -maxdepth 1 -name '*_Packages*' -exec touch {} +
agent 'winfer-install rsync redis-server' >/dev/null 2>&1
ok "a service in a package stays off, also at the next boot" is "$(systemctl is-enabled redis-server.service 2>&1; systemctl is-active redis-server.service)" $'disabled\ninactive'
for name in "" - -o --help 'a b' ../x ./x.deb /tmp/x.deb bash=1 bash/sid 'ba*' 'ba.h' BASH; do
  ok "winfer-install refuses '$name'" fails agent "winfer-install '$name'"
done
ok "it removes nothing" bash -c "! runuser -u $USER_NAME -- winfer-install bash- jq- 2>/dev/null; command -v bash && command -v jq"
[ "$SUDO" = 1 ] || ok "it takes no settings from the environment" fails agent 'sudo -n APT_CONFIG=/tmp/x /usr/local/lib/winfer-os/install-packages bc'

echo "--- warm worktrees"
dir="$(runuser -u "$USER_NAME" -- mktemp -d -p "$AGENT_HOME")"
# web has a lock file of its own, which differs in the new worktree.
agent "cd $dir && git init -q app && cd app && git config user.email t@t && git config user.name t &&
  mkdir -p packages/a crate web && echo '{}' | tee package.json package-lock.json packages/a/package.json web/package-lock.json >/dev/null && echo 1 > crate/Cargo.lock &&
  printf 'node_modules/\ntarget\n' > .gitignore && git add -A && git commit -qm 1 &&
  mkdir -p node_modules/x packages/a/node_modules/y web/node_modules/z crate/target/debug && echo x > node_modules/x/f && echo y > packages/a/node_modules/y/f &&
  echo '{}' | tee node_modules/.package-lock.json web/node_modules/.package-lock.json >/dev/null && echo t > crate/target/debug/f && : > crate/target/CACHEDIR.TAG &&
  git worktree add -q ../same && git worktree add -q ../other && git worktree add -q ../late && echo 2 | tee ../other/package-lock.json ../same/web/package-lock.json >/dev/null"
if [ "$(findmnt -no FSTYPE /)" = xfs ]; then
  agent "cd $dir/same && $LIB/warm-worktree" >/dev/null
  ok "they get a sibling's packages" is "$(cat "$dir"/same/node_modules/x/f "$dir"/same/packages/a/node_modules/y/f 2>&1)" $'x\ny'
  ok "and its Rust build" is "$(cat "$dir/same/crate/target/debug/f" 2>&1)" t
  ok "and stay clean" is "$(agent "git -C $dir/same status --porcelain")" " M web/package-lock.json"
  ok "but nothing of a folder whose own lock file differs" fails test -e "$dir/same/web/node_modules"
  # As when a clone fails: a stand-in for cp that refuses every clone, so that the copies have to be made for real.
  agent "mkdir -p $dir/bin && printf '#!/bin/sh\\ncase \"\$*\" in *--reflink=always*) echo \"cp: failed to clone (stand-in)\" >&2; exit 1 ;; esac\\nexec /usr/bin/cp \"\$@\"\\n' > $dir/bin/cp && chmod +x $dir/bin/cp && cd $dir/app && git worktree add -q ../fallback"
  agent "cd $dir/fallback && PATH=$dir/bin:\$PATH $LIB/warm-worktree" >/dev/null
  ok "a clone that fails is copied for real" is "$(cat "$dir/fallback/node_modules/x/f" "$dir/fallback/packages/a/node_modules/y/f" 2>&1)" $'x\ny'
  ok "and the rest stays as it was" is "$(agent "git -C $dir/fallback status --porcelain")" ""
  # Taken away, so that a sibling with the same lock file doesn't warm the ones tested below.
  agent "cd $dir/app && git worktree remove --force ../fallback"
fi
# As after a pull that changed the lock file, with nothing installed since.
touch -d '+1 minute' "$dir/app/package-lock.json" "$dir/same/package-lock.json"
agent "cd $dir/late && $LIB/warm-worktree" >/dev/null
ok "and nothing older than the lock file" fails test -e "$dir/late/node_modules"
agent "cd $dir/other && $LIB/warm-worktree" >/dev/null
ok "but not with another lock file" fails test -e "$dir/other/node_modules"
rm -rf -- "$dir"

echo "--- warm Python worktrees"
# uv on demand, as an agent's first use would have it. A project with a lock file and its own package.
pdir="$(runuser -u "$USER_NAME" -- mktemp -d -p "$AGENT_HOME")"
agent "export UV_LINK_MODE=copy; uv --version >/dev/null && cd $pdir && git init -q py && cd py && git config user.email t@t && git config user.name t &&
  mkdir -p src/pkg && printf '[project]\nname = \"pkg\"\nversion = \"0.1.0+g1.2\"\nrequires-python = \">=3.10\"\ndependencies = [\"six\"]\n[build-system]\nrequires = [\"hatchling\"]\nbuild-backend = \"hatchling.build\"\n' > pyproject.toml &&
  echo 'X = 1' > src/pkg/__init__.py && printf '__pycache__/\n' > .gitignore && uv lock -q && git add -A && git commit -qm 1 && uv sync -q && echo SECRET > .env &&
  git worktree add -q ../same && git worktree add -q ../other && git worktree add -q ../nouv && echo 2 >> ../other/uv.lock && git -C ../other commit -qam 2 2>/dev/null" || echo 'the fixture failed'
agent "cd $pdir/same && $LIB/warm-worktree" >/dev/null
for _ in $(seq 1200); do test -e "$pdir/same/.venv" && break; sleep 0.1; done # CI emulates arm64, slowly
ok "a Python worktree gets its sibling's environment, built beside it" test -x "$pdir/same/.venv/bin/python"
ok "which imports its own code, not the sibling's" is "$(agent "cd $pdir/same && .venv/bin/python -c 'import pkg; print(pkg.__file__)'")" "$pdir/same/src/pkg/__init__.py"
ok "and its scripts and activation point to it" is "$(agent "grep -rlF $pdir/py/.venv $pdir/same/.venv/bin | wc -l")" 0
ok "no half environment is left" fails test -e "$pdir/same/.venv.warming"
ok "and nothing of the sibling's files, such as .env" fails test -e "$pdir/same/.env"
ok "git shows nothing for it" is "$(agent "git -C $pdir/same status --porcelain")" ""
agent "cd $pdir/other && $LIB/warm-worktree" >/dev/null; sleep 2
ok "another lock file, no environment" fails test -e "$pdir/other/.venv"
agent "cd $pdir/nouv && env HOME=$pdir/nohome PATH=/usr/bin:/bin $LIB/warm-worktree" >/dev/null; sleep 2
ok "without uv here, none, and nothing is installed" fails test -e "$pdir/nouv/.venv"
rm -rf -- "$pdir"

echo "--- warm Python builds: time limit, a stop, names with spaces, no lock file"
# An emulated processor (arm64 in CI) needs over ten minutes for these, and their timing means nothing there.
if [ "$(systemd-detect-virt)" = qemu ]; then echo "skipped: this processor is emulated"; else
# Scripts for the agent's shell, written here and run as the agent. Each prints what the tests compare.
qdir="$(runuser -u "$USER_NAME" -- mktemp -d -p "$AGENT_HOME")"
cat > "$qdir/fixture.sh" <<'EOF'
set -eu
export PATH="$HOME/.local/bin:$PATH" GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t UV_LINK_MODE=copy
cd "$1"
uv --version >/dev/null
# A small project, for the time limit and for a stop: a build of its worktrees takes a moment.
mkdir slow && cd slow && git init -q . && printf '.venv/\n' > .gitignore
printf '[project]\nname = "slow"\nversion = "0.1.0"\nrequires-python = ">=3.10"\ndependencies = ["six"]\n[build-system]\nrequires = ["setuptools>=64"]\nbuild-backend = "setuptools.build_meta"\n' > pyproject.toml
mkdir -p src/slow && echo 'X = 1' > src/slow/__init__.py
uv lock -q && git add -A && git commit -qm 1 && uv sync -q && git worktree add -q ../slow-new && git worktree add -q ../slow-term
cd "$1" && mkdir "my repo" && cd "my repo" && git init -q . && printf '.venv/\n' > .gitignore && mkdir -p "my lib/src/mylib"
printf '[project]\nname = "mylib"\nversion = "0.1.0"\nrequires-python = ">=3.10"\ndependencies = ["six"]\n[build-system]\nrequires = ["setuptools>=64"]\nbuild-backend = "setuptools.build_meta"\n' > "my lib/pyproject.toml"
echo 'NAME = 1' > "my lib/src/mylib/__init__.py"
(cd "my lib" && uv lock -q) && git add -A && git -c user.email=t@t -c user.name=t commit -qm 1 && (cd "my lib" && uv sync -q) && git worktree add -q -b sibone "../sib one" && git worktree add -q -b newone "../new one"
# No uv.lock: the sibling's venv was made by uv and pip-style requirements, not a lock.
cd "$1" && mkdir "plain repo" && cd "plain repo" && git init -q . && printf '.venv/\n' > .gitignore && mkdir "plain dir"
echo six > "plain dir/requirements.txt" && (cd "plain dir" && uv venv -q .venv && uv pip install -q --python .venv six) && git add -A && git -c user.email=t@t -c user.name=t commit -qm 1 && git worktree add -q -b plainnew "../plain new"
# A project whose build backend writes a marker when it runs: a new worktree must never run it.
cd "$1" && mkdir marked && cd marked && git init -q . && printf '.venv/\n_version.py\nlocal.py\n' > .gitignore && mkdir -p src/marked
printf '[project]\nname = "marked"\nversion = "0.1.0"\nrequires-python = ">=3.10"\ndependencies = ["six"]\n[build-system]\nrequires = ["setuptools>=64"]\nbuild-backend = "markbe"\nbackend-path = ["."]\n[tool.made]\nversion-file = "src/marked/_version.py"\n' > pyproject.toml
cat > markbe.py <<'P'
import os
from setuptools import build_meta as _m
def _mark():
    open(os.path.expanduser("~/warm-mark-ran"), "a").write("ran\n")
for _n in ["build_wheel", "build_editable", "build_sdist", "get_requires_for_build_wheel", "get_requires_for_build_editable", "get_requires_for_build_sdist", "prepare_metadata_for_build_wheel", "prepare_metadata_for_build_editable"]:
    def _f(*a, _n=_n, **k):
        _mark()
        return getattr(_m, _n)(*a, **k)
    globals()[_n] = _f
P
echo 'from ._version import V' > src/marked/__init__.py && echo 'V = 1' > src/marked/_version.py
uv lock -q && git add -A && git -c user.email=t@t -c user.name=t commit -qm 1 && uv sync -q && rm -f ~/warm-mark-ran && git worktree add -q -b markednew ../marked-new && git worktree add -q -b markedtwo ../marked-two
EOF
# What is running in a folder is counted by the working directory of each process, as the build runs in its folder.
cat > "$qdir/state.sh" <<'EOF'
d="$1"; cd /
n=$(for p in /proc/[0-9]*; do [ "$(readlink "$p/cwd" 2>/dev/null)" = "$d" ] && echo x; done | wc -l)
echo "$(test -e "$d/.venv.warming" && echo yes || echo no) $(test -e "$d/.venv" && echo yes || echo no) $([ "$n" -gt 0 ] && echo busy || echo idle)"
EOF
cat > "$qdir/term.sh" <<'EOF'
# Starts a build as warm-python --find does, and tells it to stop once it is under way: all of it ends, and leaves nothing.
pid="$(cd "$1/slow-term" && exec timeout 120 /usr/local/lib/winfer-os/warm-python "$1/slow" "" </dev/null >/dev/null 2>&1 & echo $!)"
i=0; while [ $i -lt 1000 ] && [ ! -e "$1/slow-term/.venv.warming" ]; do sleep 0.01; i=$((i + 1)); done
if [ -e "$1/slow-term/.venv.warming" ]; then echo started; else echo missed; fi
kill -TERM "$pid" 2>/dev/null
i=0; while [ $i -lt 300 ] && ! sh "$1/state.sh" "$1/slow-term" | grep -q 'idle$'; do sleep 0.1; i=$((i + 1)); done
sh "$1/state.sh" "$1/slow-term"
EOF
cat > "$qdir/build.sh" <<'EOF'
# $1: the repository, $2: the new worktree, $3: the folder with the environment. Runs the hook as winferd does, waits
# for the environment, and prints its imports and whether its packages are the sibling's.
cd "$2" || exit 1
sh /usr/local/lib/winfer-os/warm-worktree
i=0; while [ ! -e "$2/$3/.venv/bin/python" ] && [ $i -lt 1200 ]; do sleep 0.1; i=$((i+1)); done
[ -e "$2/$3/.venv/bin/python" ] || { echo "no environment"; exit 0; }
cd "$2/$3" && printf '%s ' "$(.venv/bin/python -c 'import mylib; print(mylib.__file__)' 2>/dev/null || echo importfailed)"
enc() { printf '%s' "$1" | sed 's/ /%20/g'; }
ours="$(uv pip freeze --python .venv | sed "s|$(enc "$2")|W|" | sort)"
theirs="$(uv pip freeze --python "$1/$3/.venv" | sed "s|$(enc "$1")|W|" | sort)"
[ "$ours" = "$theirs" ] && echo same || echo different
EOF
chown -R "$USER_NAME" "$qdir"
agent "sh '$qdir/fixture.sh' '$qdir'" >/dev/null 2>&1 || echo "the fixture failed"
agent "cd '$qdir/slow-new' && WARM_PYTHON_LIMIT=0.01 $LIB/warm-worktree" >/dev/null
sleep 4; j=0; while [ $j -lt 200 ] && [ "$(agent "sh '$qdir/state.sh' '$qdir/slow-new'")" != "no no idle" ]; do sleep 0.1; j=$((j + 1)); done
ok "after a time limit of 0.01 s: no build left, no .venv" is "$(agent "sh '$qdir/state.sh' '$qdir/slow-new'")" "no no idle"
term="$(agent "sh '$qdir/term.sh' '$qdir'")"
ok "a build is under way when it is told to stop" is "$(printf '%s\n' "$term" | head -n 1)" started
ok "told to stop: no half-made .venv.warming is left" is "$(printf '%s\n' "$term" | tail -n 1 | cut -d' ' -f1)" no
ok "and no process of it is running" is "$(printf '%s\n' "$term" | tail -n 1 | cut -d' ' -f3)" idle
ok "a folder with spaces in its name gets the sibling's environment, its own code" is "$(agent "sh '$qdir/build.sh' '$qdir/my repo' '$qdir/new one' 'my lib'")" "$qdir/new one/my lib/src/mylib/__init__.py same"
ok "no uv.lock, a sibling's venv made by uv: the same" is "$(agent "sh '$qdir/build.sh' '$qdir/plain repo' '$qdir/plain new' 'plain dir'")" "importfailed same"
# The new worktree's hook, then its environment: the marker, and the freeze against the sibling's.
cat > "$qdir/marked.sh" <<'EOF'
cd "$1/marked-new" && sh /usr/local/lib/winfer-os/warm-worktree
i=0; while [ ! -e .venv/bin/python ] && [ $i -lt 1200 ]; do sleep 0.1; i=$((i + 1)); done
echo "$([ -e ~/warm-mark-ran ] && echo ran || echo absent) $([ "$(uv pip freeze --python .venv | sed "s|$1/marked-new|W|")" = "$(uv pip freeze --python "$1/marked/.venv" | sed "s|$1/marked|W|")" ] && echo same || echo different) $(.venv/bin/python -c 'import marked; print(marked.V)')"
# Now the sibling has a file that no setting names: its package may need it, and it may be private.
echo 'KEY = 1' > "$1/marked/src/marked/local.py"; rm -rf "$1/marked-new"
cd "$1/marked-two" && sh /usr/local/lib/winfer-os/warm-python "$1/marked" ""
ls -A "$1/marked-two" "$1/marked-two/src/marked" | grep -e venv -e local -e _version || echo nothing
EOF
chown "$USER_NAME" "$qdir/marked.sh"
agent "sh '$qdir/marked.sh' '$qdir'" > "$qdir/marked.out"
ok "a build backend that writes a marker is never run, what it made is there, and the packages are the sibling's" is "$(head -n 1 "$qdir/marked.out")" "absent same 1"
ok "but with a file among the sources that no setting names, there's no environment" is "$(tail -n +2 "$qdir/marked.out")" nothing
cat > "$qdir/race.sh" <<'EOF'
# Ten rounds: a new worktree, the hook, and the agent's own uv sync at a random time within a second after it.
set -u
export PATH="$HOME/.local/bin:$PATH" UV_LINK_MODE=copy
q="$1"; bad=0; i=0
while [ $i -lt 10 ]; do
  i=$((i + 1))
  (cd "$q/slow" && git worktree add -q -b "race$i" "$q/race$i") || { bad=$((bad + 1)); continue; }
  (cd "$q/race$i" && sh /usr/local/lib/winfer-os/warm-worktree >/dev/null 2>&1)
  sleep "$(awk -v s="$i" 'BEGIN { srand(s * 31 + 7); printf "%.3f", rand() }')"
  (cd "$q/race$i" && uv sync -q >/dev/null 2>&1) || bad=$((bad + 1))
  j=0; while [ $j -lt 1200 ] && ps -u "$(id -u)" -o args | grep -q "[w]arm-python --find $q/race$i"; do sleep 0.1; j=$((j + 1)); done
  sleep 0.3
  [ "$(cd "$q/race$i" && .venv/bin/python -c 'import slow; print(slow.__file__)' 2>/dev/null)" = "$q/race$i/src/slow/__init__.py" ] || bad=$((bad + 1))
  [ ! -e "$q/race$i/.venv/.venv.warming" ] && [ ! -e "$q/race$i/.venv/.venv" ] && [ ! -e "$q/race$i/.venv.warming" ] || bad=$((bad + 1))
done
echo "race bad=$bad"
EOF
chown "$USER_NAME" "$qdir/race.sh"
agent "sh '$qdir/race.sh' '$qdir'" | tail -1 > "$qdir/race.out"
ok "the agent's own uv sync during a build: the environment is right in ten rounds" is "$(cat "$qdir/race.out")" "race bad=0"
rm -rf -- "$qdir"
fi

echo "--- updating WinferOS"
# It says it's newer than any, so that nothing is installed here.
version() { sed -i --follow-symlinks "s/^IMAGE_VERSION=.*/IMAGE_VERSION=$1/" /etc/os-release; }
real="$(. /etc/os-release && echo "$IMAGE_VERSION")"
version 999.0
ok "there's nothing to do on the newest" is "$(winfer-os update --json 2>/dev/null)" '{"ok":true,"updated":false,"version":"999.0"}'
ok "agents may ask for it" agent 'winfer-os update --channel stable --json'
ok "but only for that" fails agent 'winfer-os update --channel beta'
version "$real"

echo "--- settings"
before="$(cat /etc/winfer-os.conf; winfer-os | jq -r .name)"
started="$(runuser -u "$USER_NAME" -- env XDG_RUNTIME_DIR="$RUNTIME" systemctl --user show winferd -P MainPID)"
ok "setting it up again works" "$LIB/setup"
ok "and keeps what was chosen" is "$(cat /etc/winfer-os.conf; winfer-os | jq -r .name)" "$before"
ok "and doesn't end winferd's terminals" is "$(runuser -u "$USER_NAME" -- env XDG_RUNTIME_DIR="$RUNTIME" systemctl --user show winferd -P MainPID)" "$started"
channel="$(sed -n 's/^CHANNEL=//p' /etc/winfer-os.conf)"
ok "it says which channel it follows" is "$(winfer-os | jq -r .channel)" "$channel"
# (The newest on the Nebula channel can be a release.)
[ "$channel" = nebula ] || ok "and winferd is a release" fails grep -q -- - <<< "$(runuser -u "$USER_NAME" -- "$AGENT_HOME/.local/bin/winferd" --version)"
ok "there are no other channels" fails "$LIB/setup" --channel beta
# 2.0 wrote it like this, and knew no channels.
sed -i 's/^SUDO=.*/NOPASSWD=0/; /^CHANNEL=/d' /etc/winfer-os.conf
ok "an older machine is set up again" "$LIB/setup"
ok "and follows the stable channel" grep -qx CHANNEL=stable /etc/winfer-os.conf
ok "and keeps its agents from becoming root" fails agent 'sudo -n true'
"$LIB/setup" --channel "$channel" >/dev/null 2>&1
[ "$SUDO" = 0 ] || ok "until somebody allows it" bash -c "$LIB/setup --passwordless-sudo && runuser -u $USER_NAME -- sudo -n true"

[ "$failed" = 0 ] && echo "ALL OK"
exit "$failed"
