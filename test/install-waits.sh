#!/bin/sh
# What winfer-install makes of apt's locks and of a bad connection, together: its own apt_get and apt_retry, with a stand-in
# for apt-get and a clock that only moves when one of them waits. So minutes of waiting take no time, and need no machine.
set -eu
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export work
mkdir "$work/bin"
# A download of $SIZE seconds. $LOCKS: <from>-<until>:<path> ..., when somebody else holds a lock. $DEAD: <from>-<until> ...,
# when nothing comes through, which apt notices after 10 s. $SAYS: its answer in place of all that.
cat > "$work/bin/apt-get" <<'STUB'
#!/bin/sh
t="$(cat "$work/clock")"
echo x >> "$work/tries"
case "$SAYS" in ?*) echo "${SAYS#*:}"; exit "${SAYS%%:*}" ;; esac
for l in $LOCKS; do
  span="${l%%:*}"
  if [ "$t" -ge "${span%-*}" ] && [ "$t" -lt "${span#*-}" ]; then
    echo "E: Could not get lock ${l#*:}. It is held by process 1 (apt-get)"; exit 100
  fi
done
have="$(cat "$work/have")"
while [ "$have" -lt "$SIZE" ]; do
  for d in $DEAD; do
    if [ "$t" -ge "${d%-*}" ] && [ "$t" -lt "${d#*-}" ]; then
      echo $((t + 10)) > "$work/clock"
      echo "E: Failed to fetch http://deb.debian.org/x.deb  Connection timed out"; exit 100
    fi
  done
  have=$((have + 1)) t=$((t + 1))
  echo "$have" > "$work/have"; echo "$t" > "$work/clock"
done
STUB
chmod +x "$work/bin/apt-get"
PATH="$work/bin:$PATH"
sed -n '/^# Seconds on the uptime clock/,/^gone() {/p' os/rootfs/usr/local/lib/winfer-os/install-packages | sed '$d' > "$work/functions"
grep -q '^apt_retry() {' "$work/functions" || { echo "FAILED  apt_retry isn't where this test looks for it"; exit 1; }
# shellcheck disable=SC1091
. "$work/functions"
seconds() { cat "$work/clock"; }
sleep() { echo $(($(cat "$work/clock") + $1)) > "$work/clock"; }
progress() { cat "$work/have"; }
WAITED="$work/waited"

world() { # <seconds of download> <locks> <dead> [<answer>]: a new one, at second 0
  export SIZE="$1" LOCKS="$2" DEAD="$3" SAYS="${4:-}"
  echo 0 > "$work/clock"; echo 0 > "$work/have"; echo 0 > "$WAITED"; : > "$work/tries"
}
run() { rc=0; out="$(apt_retry install)" || rc=$?; }
check() { # <what> <exit code> <from second> <to second> <network|lock|other>: how and when it ended
  t="$(cat "$work/clock")" why=other
  case "$out" in *"Could not get lock"*) why=lock ;; esac
  if offline "$out"; then why=network; fi
  if [ "$rc" = "$2" ] && [ "$t" -ge "$3" ] && [ "$t" -le "$4" ] && [ "$why" = "$5" ]; then echo "ok      $1 ($t s)"
  else echo "FAILED  $1: exit $rc after $t s ($why), not $2 after $3 to $4 s ($5): $out"; exit 1; fi
}
lists=/var/lib/apt/lists/lock downloads=/var/cache/apt/archives/lock dpkg=/var/lib/dpkg/lock-frontend

world 5 "" ""; run; check "a good connection: one try" 0 5 5 other
world 5 "" 0-9999; run; check "no network from the start: given up on after 40 s" 100 40 60 network
world 50 "" 20-9999; run; check "gone in the middle: after 240 s without progress" 100 260 290 network
world 50 "" 20-170; run; check "gone for 150 s in the middle: goes on" 0 190 220 other
world 310 "" 300-315; run; check "a reset after a long slow download: goes on" 0 320 340 other
world 5 "0-60:$lists" ""; run; check "a lock for 60 s is waited for" 0 65 70 other
world 5 "0-60:$lists" 0-9999; run; check "then no network: the 40 s start after the lock" 100 100 120 network
world 5 "0-250:$dpkg" 250-265; run; check "dpkg's lock for 250 s and then 15 s without network: goes on" 0 270 295 other
world 50 "30-200:$downloads" 20-30; run; check "a lock between two tries of a download" 0 225 240 other
world 5 "0-9999:$downloads" ""; run; check "a lock that's never given back: apt's message after 5 minutes" 100 300 305 lock
world 5 "0-200:$lists 200-400:$downloads" ""; run; check "the 5 minutes are for all locks together" 100 300 305 lock
run; check "and aren't given again to the next step of the same install" 100 300 305 lock
world 5 "0-250:$dpkg 262-400:$lists" 250-262; run; check "nor to the next try after a bad connection" 100 310 325 lock
world 5 "" "" "0:Setting up x ... Could not get lock /var/lib/dpkg/lock"; run; check "an install that worked isn't done again for what it printed" 0 0 0 lock
[ "$(wc -l < "$work/tries")" -eq 1 ] || { echo "FAILED  it ran $(wc -l < "$work/tries") times"; exit 1; }
world 5 "" "" "100:E: Failed to fetch http://deb.debian.org/x.deb  404  Not Found"; run; check "a 404 isn't tried again" 100 0 0 other
