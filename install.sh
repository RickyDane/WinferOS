#!/bin/sh
# Installs WinferOS, a machine of their own for coding agents: in a VM on this Mac, on a Debian 13
# server over SSH, or right here on Debian 13. winfer runs this for you: /os in a chat.
#
#   curl -fsSL https://github.com/RickyDane/WinferOS/releases/latest/download/install.sh | sh
#
# The Nebula channel, with what's new in WinferOS and winferd before the next release has it:
#
#   curl -fsSL https://github.com/RickyDane/WinferOS/releases/download/nebula/install.sh | sh
#
# In a terminal it asks what it needs. Agents and scripts pass options instead:
#
#   … | sh -s -- --yes --json --pair '<link>'
#
# Where (default: --vm on a Mac, --here on Debian 13):
#   --vm                   a VM on this Mac (made with Lima, which it installs if missing)
#   --host <[user@]host>   a Debian 13 server you reach over SSH, as root or with sudo
#   --here                 this Debian 13 machine (as root or with sudo)
# What:
#   --name <name>          the machine's name, also in winfer (default for a VM: winfer-os)
#   --pair <link>          pair it with winfer (Settings → WinferConnect; valid for 10 minutes);
#                          - reads the link from stdin
#   --agents <list>        claude, codex (default: claude,codex), or none
#   --cpus <n> --memory <GB> --disk <GB>
#                          the VM's size (default: all cores, a quarter of the memory but 2 to 8, 40;
#                          it only takes from the Mac what it uses)
#   --image <file|url>     start the VM from this disk image instead of the release's
#   --[no-]browser, --[no-]lan, --[no-]passwordless-sudo, --user <name>, --ssh-key <key|file>,
#   --winferd-version <tag>
#                          see README.md
# How:
#   --yes                  don't ask, take the defaults
#   --json                 the result as one line of JSON on stdout; all else goes to stderr
#   --dry-run              only say what it would do
#   --pair-only <link>     only pair a machine that's set up already
#   --status               what the VM (--name), --host or this machine is and whether it's ready, as JSON
#   --remove               delete the VM --name and everything in it (needs --yes, or asks)
#
# Running it again on the same machine is safe: it updates WinferOS. Options left out stay as they are.
# Exit codes: 0 done, 1 failed, 2 wrong options, 3 needs --yes (nobody to ask).
set -eu

RELEASE="${WINFER_OS_VERSION:-}"
REPO="RickyDane/WinferOS"
# The machine follows the channel this installer is from; one in a clone leaves it as it is.
case "$RELEASE" in "") CHANNEL="" ;; *-*) CHANNEL=nebula ;; *) CHANNEL=stable ;; esac
MODE="" HOST="" NAME="" PAIR="" AGENTS="" CPUS="" MEMORY="" DISK="" IMAGE=""
USER_NAME="" SSH_KEY="" WINFERD_VERSION="" SWITCHES=""
YES=0 JSON=0 DRY=0 ACTION=install SAID=0

say() { printf '%s\n' "$*" >&2; }
step() { say "${B}==>${R} $*"; }
json_text() { printf '%s' "$1" | tr '\n\t' '  ' | sed 's/\\/\\\\/g; s/"/\\"/g'; }
fail() { # <exit code> <message>
  say "error: $2"
  [ "$JSON" = 0 ] || printf '{"ok":false,"error":"%s"}\n' "$(json_text "$2")"
  SAID=1
  exit "$1"
}
die() { fail 1 "$*"; } # not inside $(…), which would swallow the JSON
C="" B="" D="" R=""
if [ -t 2 ]; then E="$(printf '\033')"; C="${E}[38;5;105m" B="${E}[1m" D="${E}[2m" R="${E}[0m"; fi

for arg in "$@"; do [ "$arg" != --json ] || JSON=1; done
while [ $# -gt 0 ]; do
  case "$1" in
    --host | --name | --pair | --pair-only | --agents | --cpus | --memory | --disk | --image | --user | --ssh-key | --winferd-version)
      [ $# -ge 2 ] || fail 2 "$1 needs a value" ;;
  esac
  case "$1" in
    --vm) MODE=vm; shift ;;
    --here) MODE=here; shift ;;
    --host) MODE=host; HOST="$2"; shift 2 ;;
    --name) NAME="$2"; shift 2 ;;
    --pair) PAIR="$2"; shift 2 ;;
    --pair-only) ACTION=pair; PAIR="$2"; [ -n "$PAIR" ] || fail 2 "$1 needs a link"; shift 2 ;;
    --agents) AGENTS="$2"; shift 2 ;;
    --cpus) CPUS="$2"; shift 2 ;;
    --memory) MEMORY="$2"; shift 2 ;;
    --disk) DISK="$2"; shift 2 ;;
    --image) IMAGE="$2"; shift 2 ;;
    --user) USER_NAME="$2"; shift 2 ;;
    --ssh-key) SSH_KEY="$2"; shift 2 ;;
    --winferd-version) WINFERD_VERSION="$2"; shift 2 ;;
    --browser | --no-browser | --lan | --no-lan | --passwordless-sudo | --no-passwordless-sudo) SWITCHES="$SWITCHES $1"; shift ;;
    --yes | -y) YES=1; shift ;;
    --json) shift ;;
    --dry-run) DRY=1; shift ;;
    --status) ACTION=status; shift ;;
    --remove) ACTION=remove; shift ;;
    --help | -h) say "Options: https://github.com/$REPO#options"; exit 0 ;;
    *) fail 2 "unknown option: $1" ;;
  esac
done
for n in "$CPUS" "$MEMORY" "$DISK"; do
  case "$n" in *[!0-9]*) fail 2 "--cpus, --memory and --disk take whole numbers" ;; esac
done
[ -z "$DISK" ] || [ "$DISK" -ge 32 ] || fail 2 "--disk takes 32 or more; the VM only takes up what it uses"
name_ok() { case "$1" in "" | -* | *[!A-Za-z0-9-]*) return 1 ;; esac; [ "${#1}" -le 40 ]; }
[ -z "$NAME" ] || name_ok "$NAME" || fail 2 "--name takes letters, digits and dashes, up to 40"
case "$HOST" in -*) fail 2 "not a host: $HOST" ;; esac
case "$AGENTS" in "" | none | claude | codex | claude,codex | codex,claude) ;; *) fail 2 "--agents takes claude, codex, claude,codex or none" ;; esac
case "$USER_NAME" in
  root) fail 2 "agents don't run as root: pass another --user" ;;
  [!a-z_]* | *[!a-z0-9_-]*) fail 2 "not a user name: $USER_NAME" ;;
esac
# Checked here, so that a private key passed by mistake goes nowhere.
KEY='^(ssh-|ecdsa-|sk-)[^ ]* +AAAA'
if [ -n "$SSH_KEY" ]; then
  [ ! -f "$SSH_KEY" ] || SSH_KEY="$(cat "$SSH_KEY")"
  case "$SSH_KEY" in *"PRIVATE KEY"*) fail 2 "--ssh-key wants the public key (the .pub file)" ;; esac
  printf '%s\n' "$SSH_KEY" | grep -Eq "$KEY" || fail 2 "--ssh-key is neither a public key nor a file with one"
fi
if [ "$PAIR" = - ]; then
  [ -f "$0" ] || fail 2 "the installer itself comes from stdin here: pass the link as an argument"
  IFS= read -r PAIR || [ -n "$PAIR" ] || fail 2 "no pair link on stdin"
fi

if [ -z "$MODE" ]; then
  case "$(uname -s)" in
    Darwin) MODE=vm ;;
    Linux) MODE=here ;;
    *) fail 2 "run this on macOS or Debian 13, or pass --host" ;;
  esac
fi
[ "$MODE" != here ] || [ "$(uname -s)" = Linux ] || fail 2 "--here is for Debian 13; on a Mac use --vm"
if [ "$MODE" = vm ]; then
  [ "$(uname -s)" = Darwin ] || fail 2 "--vm is for macOS; on Debian 13 use --here, for a server --host"
  [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 13 ] || die "the VM needs macOS 13 or newer"
  NAMED="$NAME"
  : "${NAME:=winfer-os}"
fi
case "$(uname -m)" in arm64 | aarch64) ARCH=arm64 LIMA_ARCH=aarch64 ;; *) ARCH=amd64 LIMA_ARCH=x86_64 ;; esac
TOOLS="$HOME/.local/share/winfer-os"
PATH="$PATH:/opt/homebrew/bin:/usr/local/bin:$TOOLS/lima/bin"
tmp="$(mktemp -d)"
ended() { # <exit code>
  rm -rf "$tmp"
  [ "$1" = 0 ] || [ "$SAID" = 1 ] || [ "$JSON" = 0 ] || printf '{"ok":false,"error":"the installer stopped (exit code %s)"}\n' "$1"
}
trap 'ended $?' EXIT

# A person at a terminal gets asked; the script itself may come in through stdin.
TERMINAL=0 ASK=0
if [ -t 2 ] && (: < /dev/tty) 2>/dev/null; then TERMINAL=1; fi
[ "$TERMINAL$YES$JSON" != 100 ] || ASK=1
ask() { # <question> <default>
  printf '%s %s ' "$1" "${2:+${D}[$2]$R}" >&2
  IFS= read -r answer < /dev/tty || answer=""
  [ -n "$answer" ] || answer="$2"
}
sure() { # <question>: yes, or stop
  [ "$YES" = 0 ] || return 0
  [ "$ASK" = 1 ] || fail 3 "nothing done yet: pass --yes to go ahead"
  ask "$1" "y/N"
  case "$answer" in y | Y | yes) ;; *) say "Nothing changed."; exit 0 ;; esac
}
planned() { # <what>: with --dry-run, that's all
  [ "$DRY" = 1 ] || return 0
  [ "$JSON" = 0 ] || printf '{"ok":true,"dryRun":true,"plan":"%s"}\n' "$(json_text "$1")"
  exit 0
}

vm_exists() { command -v limactl >/dev/null 2>&1 && limactl list -q 2>/dev/null | grep -qxF "$NAME"; }
vm_status() { limactl list -f '{{.Status}}' "$NAME" 2>/dev/null; }
# Only a VM this script made: its settings begin with this line.
MARK="# WinferOS, made by its installer"
vm_ours() { limactl list -f '{{.Dir}}' "$NAME" 2>/dev/null | { read -r dir && grep -q "^$MARK" "$dir/lima.yaml"; }; }
in_vm() { limactl shell --workdir / "$NAME" "$@"; }

# Text for a shell on the other side.
quote() { printf "'%s' " "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }
# Runs a shell script on --host, as whoever logs in, whatever their own shell is. With keys only, as
# that's all the server takes afterwards.
# shellcheck disable=SC2029
on_host() {
  if [ "$TERMINAL" = 1 ]; then batch=no; else batch=yes; fi
  ssh -o ConnectTimeout=15 -o BatchMode="$batch" -o PasswordAuthentication=no -o KbdInteractiveAuthentication=no "$HOST" "sh -c $(quote "$1")"
}
# Runs a shell script as root on the machine; this script's stdin goes to it.
as_root() {
  case "$MODE" in
    vm) in_vm sudo sh -c "$1" ;;
    host) on_host "if [ \"\$(id -u)\" = 0 ]; then exec sh -c $(quote "$1"); else exec sudo -n sh -c $(quote "$1"); fi" ;;
    here) if [ "$(id -u)" = 0 ]; then sh -c "$1"; else sudo sh -c "$1"; fi ;;
  esac
}
status() { as_root "winfer-os" < /dev/null; }
reachable() { # or stop, saying why
  case "$MODE" in
    vm)
      vm_exists || die "there is no VM named $NAME"
      [ "$(vm_status)" = Running ] || die "the VM $NAME is stopped: limactl start $NAME" ;;
    host)
      ! as_root true < /dev/null > /dev/null 2> "$tmp/ssh" || return 0
      why="$(tr -d '\r' < "$tmp/ssh" | sed '/^ *$/d' | tail -n 1)"
      if grep -q "IDENTIFICATION HAS CHANGED" "$tmp/ssh"; then
        why="its host key isn't the one this machine knows: if that's right, take the old one out with: ssh-keygen -R ${HOST#*@}"
      else
        case "$why" in
          # Not accepted by itself: whoever answers there gets the pair link.
          *"Host key verification failed"*) why="this machine doesn't know its host key yet: log in once with 'ssh $HOST' and accept the key" ;;
          *"Permission denied"*) why="it takes no SSH key of yours, and password logins end with the installation: get a key in first, e.g. with 'ssh-copy-id $HOST'" ;;
          *sudo*) why="sudo asks for a password there: log in as root, or run the installer on the server" ;;
        esac
      fi
      die "can't work on $HOST: ${why:-no answer over SSH}" ;;
  esac
}
# A command of winferd's, as its user, from the settings that setup left there. Its argument comes through
# stdin: a pair link in a command line could be read by anybody on this machine, and stays in sudo's log.
winferd() { # <command>
  as_root "IFS= read -r x || x=; . /etc/winfer-os.conf; h=\$(getent passwd \"\$USER_NAME\" | cut -d: -f6); cd /
    exec runuser -u \"\$USER_NAME\" -- env HOME=\"\$h\" \"\$h/.local/bin/winferd\" $1 \${x:+\"\$x\"} < /dev/null"
}
pair_once() {
  rm -f "$tmp/paired"
  # Shown as it comes: winfer may be asking whether the code in it is the same.
  { printf '%s\n' "$PAIR" | winferd pair 2>&1 && : > "$tmp/paired"; } | tee "$tmp/pair" >&2
  [ -e "$tmp/paired" ]
}
pair() {
  ! pair_once || return 0
  other="$(sed -n 's/.*Already paired with \(.*\)\.$/\1/p' "$tmp/pair" | head -n 1)"
  [ -n "$other" ] || return 1
  # That winfer just made the link, so it's running. If it isn't connected, it has forgotten this machine.
  case "$(winferd status < /dev/null | grep -F "  $other (")" in *offline*) ;; *) return 0 ;; esac
  printf '%s\n' "$other" | winferd unpair >&2 && pair_once
}

# The public keys that whoever runs this logs in with on --host or --here.
login_keys() {
  if [ "$MODE" = host ]; then
    # A connection that breaks off isn't a server without keys.
    for try in 1 2 3; do
      code=0
      on_host 'cat .ssh/authorized_keys' < /dev/null > "$tmp/keys" 2>/dev/null || code=$?
      [ "$code" = 255 ] || break
      [ "$try" = 3 ] || sleep 3
    done
    [ "$code" != 255 ] || return 1
    grep -E "$KEY" "$tmp/keys" || true
  else
    grep -E "$KEY" "$(getent passwd "${SUDO_USER:-$(id -un)}" | cut -d: -f6)/.ssh/authorized_keys" 2>/dev/null || true
  fi
}
# There's no password login afterwards, so before anything changes: whose key may log in as the agents' user?
need_key() {
  [ -z "$SSH_KEY" ] || return 0
  ! as_root "u=$(quote "$USER_NAME"); [ -n \"\$u\" ] || u=\$(. /etc/winfer-os.conf && echo \"\$USER_NAME\") || u=agent
    grep -Eq '^[^#]*(ssh-|ecdsa-|sk-)[^ ]* +AAAA' \"\$(getent passwd \"\$u\" | cut -d: -f6)/.ssh/authorized_keys\"" < /dev/null 2>/dev/null || return 0
  SSH_KEY="$(login_keys)" || die "lost the SSH connection to $HOST before anything changed: try again"
  if [ -z "$SSH_KEY" ] && [ "$ASK" = 1 ]; then ask "Your public SSH key, to log in with from now on?" ""; SSH_KEY="$answer"; fi
  printf '%s\n' "$SSH_KEY" | grep -Eq "$KEY" || fail 2 "nothing changed yet: pass --ssh-key with your public key, as password logins end with the installation"
}

# --- Everything but installing ---

case "$ACTION" in
  status)
    reachable
    code=0
    out="$(status 2> "$tmp/status")" || code=$?
    [ -n "$out" ] || die "WinferOS isn't there: $(tail -n 1 "$tmp/status")"
    printf '%s\n' "$out"
    SAID=1
    exit "$code" ;;
  pair)
    planned "pair ${HOST:-${NAME:-this machine}} with winfer"
    reachable
    pair || die "pairing failed: is the link older than 10 minutes, or used already?"
    [ "$JSON" = 0 ] || printf '{"ok":true,"status":%s}\n' "$(status)"
    exit 0 ;;
  remove)
    [ "$MODE" = vm ] || fail 2 "--remove deletes VMs only"
    vm_exists || die "there is no VM named $NAME"
    vm_ours || die "$NAME wasn't made by this installer; delete it with: limactl delete $NAME"
    planned "delete the VM $NAME and everything in it"
    sure "Delete the VM $NAME and everything in it? This can't be undone."
    limactl delete -f "$NAME" >&2
    [ "$JSON" = 0 ] || printf '{"ok":true,"removed":"%s"}\n' "$NAME"
    exit 0 ;;
esac

# --- What to do ---

say ""
say "  ${C}╭────╮╭─────╮$R"
say "  ${C}│    ││▂▅▃▇▄│$R   ${B}WinferOS$R"
say "  ${C}│ ❯_ │╰─────╯$R   A machine of their own for your coding agents"
say "  ${C}│    │╭─────╮$R"
say "  ${C}╰────╯╰─ ━━ ╯$R"
say ""

exists=0
case "$MODE" in
  vm)
    # Without a name: past VMs that aren't ours. A person gets offered one that's free.
    if [ -z "$NAMED" ]; then
      n=2
      while vm_exists && { [ "$ASK" = 1 ] || ! vm_ours; }; do NAME="winfer-os-$n"; n=$((n + 1)); done
    fi
    if vm_exists; then
      vm_ours || die "a VM named $NAME exists and wasn't made by this installer: take another name (--name)"
      exists=1
    fi
    if [ "$ASK" = 1 ] && [ "$exists" = 0 ]; then
      ask "Name of the machine?" "$NAME"
      name_ok "$answer" || fail 2 "a name takes letters, digits and dashes, up to 40"
      NAME="$answer"
      ! vm_exists || die "a VM named $NAME exists already: pass --name $NAME to set it up again"
    fi
    : "${CPUS:=$(sysctl -n hw.logicalcpu)}" "${DISK:=40}"
    if [ -z "$MEMORY" ]; then
      MEMORY=$(($(sysctl -n hw.memsize) / 4294967296))
      [ "$MEMORY" -ge 2 ] || MEMORY=2
      [ "$MEMORY" -le 8 ] || MEMORY=8
    fi
    if [ "$exists" = 1 ]; then what="update the VM $NAME"; else what="make the VM $NAME ($CPUS CPUs, $MEMORY GB memory, up to $DISK GB disk)"; fi ;;
  host) what="set up $HOST" ;;
  here) what="set up this machine" ;;
esac
if [ "$ASK" = 1 ] && [ -z "$PAIR" ]; then
  say "To use it from winfer, make a pair link there: Settings → WinferConnect."
  ask "Pair link? (Enter to do it later)" ""
  PAIR="$answer"
fi

say "This will $what:"
if [ "$MODE" = vm ] && ! command -v limactl >/dev/null 2>&1; then say "  - install Lima, which runs the VM"; fi
say "  - Debian 13 with winferd, Node 24, Python and search tools; the rest on first use"
[ "$CHANNEL" != nebula ] || say "  - WinferOS and winferd from the Nebula channel, built from the newest changes"
say "  - agents: ${AGENTS:-claude,codex, unless you chose others before}"
say "  - SSH with keys only (password login is turned off), a firewall, daily updates"
[ "$MODE" != here ] || [ -n "$(login_keys)" ] || say "  - you have no SSH key on this machine yourself, so you won't be able to log in to it over SSH as $(id -un)"
[ -z "$PAIR" ] || say "  - pair it with winfer"
planned "$what"
sure "Go ahead?"
started="$(date +%s)"

# --- Files of the release ---

if [ -n "$RELEASE" ]; then base="https://github.com/$REPO/releases/download/$RELEASE"; else base="https://github.com/$REPO/releases/latest/download"; fi
base="${WINFER_OS_BASE_URL:-$base}"
# In a clone of the repository, the files beside this script. Never those of whatever folder a piped or
# published installer happens to run in: they're run as root.
here=""
if [ -z "$RELEASE${WINFER_OS_BASE_URL:-}" ] && [ -f "$0" ] && [ "$(basename "$0")" = install.sh ]; then
  here="$(cd "$(dirname "$0")" && pwd)"
  [ -f "$here/os/base.sh" ] || here=""
fi
sha256() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }
# Gives up on a download that stalls or moves under 1 KB/s for 30 s, and tries again up to 3 times.
curl_net() { curl -fsSL --connect-timeout 20 --speed-time 30 --speed-limit 1000 --retry 3 "$@"; }
# A connection that breaks is tried again, twice; an HTTP error (curl's 22, with -f) is not: it wouldn't change.
fetch() {
  for try in 1 2 3; do
    rc=0; curl_net "$1" -o "$2" || rc=$?
    [ "$rc" = 0 ] && return 0
    case "$rc" in 18 | 56) sleep 2 ;; *) break ;; esac
  done
  die "couldn't download $1"
}
published() { fetch "$base/$1.sha256" "$tmp/$1.sha256"; digest="$(cut -d' ' -f1 "$tmp/$1.sha256")"; } # sets digest

# Puts WinferOS on a Debian that runs already, or a newer one over an older.
put_os() {
  if [ -n "$here" ]; then
    # Without macOS's file attributes, which Linux's tar complains about.
    if [ "$(uname -s)" = Darwin ]; then COPYFILE_DISABLE=1 tar --no-xattrs -C "$here" -czf "$tmp/winfer-os.tar.gz" os; else tar -C "$here" -czf "$tmp/winfer-os.tar.gz" os; fi
  else
    step "Downloading WinferOS"
    published winfer-os.tar.gz
    fetch "$base/winfer-os.tar.gz" "$tmp/winfer-os.tar.gz"
    [ "$(sha256 "$tmp/winfer-os.tar.gz")" = "$digest" ] || die "checksum mismatch: not installing"
  fi
  # shellcheck disable=SC2016
  as_root 'set -e; d=$(mktemp -d); trap "rm -rf $d" EXIT; tar -xzf - --no-same-owner -C "$d"; sh "$d/os/base.sh"' < "$tmp/winfer-os.tar.gz" >&2 ||
    die "putting WinferOS on it failed; it's safe to run this again"
}

# --- Install ---

if [ "$MODE" = vm ]; then
  if ! command -v limactl >/dev/null 2>&1; then
    step "Installing Lima"
    if command -v brew >/dev/null 2>&1; then
      HOMEBREW_NO_AUTO_UPDATE=1 brew install --quiet lima >&2 || die "Homebrew couldn't install Lima"
    else
      lima=https://github.com/lima-vm/lima/releases
      tag="$(curl_net -I -o /dev/null -w '%{url_effective}' "$lima/latest" | sed 's|.*/v||')"
      file="lima-$tag-Darwin-$(uname -m).tar.gz"
      fetch "$lima/download/v$tag/$file" "$tmp/$file"
      fetch "$lima/download/v$tag/SHA256SUMS" "$tmp/lima.sums"
      [ "$(sha256 "$tmp/$file")" = "$(awk -v f="$file" '$2 == f || $2 == "*" f { print $1 }' "$tmp/lima.sums")" ] || die "Lima's checksum doesn't match"
      mkdir -p "$TOOLS/lima"
      tar -xzf "$tmp/$file" -C "$TOOLS/lima"
    fi
  fi
  if [ "$exists" = 0 ]; then
    image="winfer-os-$ARCH.qcow2"
    digest=""
    if [ -z "$IMAGE" ]; then
      IMAGE="$base/$image"
      published "$image"
    fi
    # Nothing of the Mac in the VM, and nothing of Lima's: no shared folders, forwarded ports or guest
    # agent ("plain"). The address of its own is one the Mac reaches it by.
    cat > "$tmp/lima.yaml" <<EOF
$MARK: https://github.com/$REPO
minimumLimaVersion: 2.0.0
vmType: vz
arch: $LIMA_ARCH
images:
- location: "$IMAGE"
  arch: $LIMA_ARCH${digest:+
  digest: "sha256:$digest"}
cpus: $CPUS
memory: ${MEMORY}GiB
disk: ${DISK}GiB
plain: true
mounts: []
containerd: {system: false, user: false}
networks:
- vzNAT: true
EOF
    step "Making the VM (downloads its disk the first time)"
    limactl start --tty=false --log-level=warn --name "$NAME" "$tmp/lima.yaml" >&2 ||
      die "couldn't start the VM; see: limactl list, and remove it with --remove"
  else
    if [ "$(vm_status)" != Running ]; then
      step "Starting the VM"
      limactl start --tty=false --log-level=warn "$NAME" >&2 || die "couldn't start the VM"
    fi
    step "Updating WinferOS"
    put_os
  fi
  [ -n "$SSH_KEY" ] || SSH_KEY="$(cat "$HOME/.lima/_config/user.pub")" || die "Lima's SSH key isn't there"
else
  reachable
  need_key
  step "Putting WinferOS on it"
  put_os
fi

setup="/usr/local/lib/winfer-os/setup$SWITCHES"
[ -z "$CHANNEL" ] || setup="$setup --channel $CHANNEL"
[ -z "$USER_NAME" ] || setup="$setup --user $(quote "$USER_NAME")"
[ -z "$AGENTS" ] || setup="$setup --agents $(quote "$AGENTS")"
[ -z "$SSH_KEY" ] || setup="$setup --ssh-key $(quote "$SSH_KEY")"
[ -z "$NAME" ] || setup="$setup --name $(quote "$NAME")"
[ -z "$WINFERD_VERSION" ] || setup="$setup --winferd-version $(quote "$WINFERD_VERSION")"
as_root "$setup" < /dev/null >&2 || die "the setup failed; it's safe to run this again"
# Not a reason to call the whole install failed: the link may have run out by now.
paired=1
if [ -n "$PAIR" ]; then
  step "Pairing"
  pair || { paired=0; say "Pairing failed. Make a new link and pass it with --pair-only."; }
fi

# --- Result ---

# More than once: a server may drop a connection, too.
tries=1
until result="$(status)"; do
  [ "$tries" -lt 4 ] || die "winferd isn't running"
  tries=$((tries + 1))
  sleep 2
done
case "$MODE" in
  vm) address="$(in_vm ip -4 route get 1.1.1.1 < /dev/null | sed -n 's/.* src \([^ ]*\).*/\1/p')"; key="-i ~/.lima/_config/user " ;;
  host) address="${HOST#*@}" key="" ;;
  here) address="$(hostname -I | cut -d' ' -f1)" key="" ;;
esac
login="ssh $key$(printf '%s' "$result" | sed 's/.*"user":"\([^"]*\)".*/\1/')@$address"
seconds=$(($(date +%s) - started))
if [ "$JSON" = 1 ]; then
  printf '{"ok":true,"kind":"%s","address":"%s","ssh":"%s","seconds":%s,"pairingFailed":%s,"status":%s}\n' \
    "$MODE" "$address" "$(json_text "$login")" "$seconds" "$([ "$paired" = 1 ] && echo false || echo true)" "$result"
  exit 0
fi
say ""
say "${B}WinferOS is ready.$R $D($seconds s)$R"
say "  Log in     $login"
[ "$MODE" != vm ] || say "  Stop       limactl stop $NAME   $D(start again: limactl start $NAME)$R"
[ -n "$PAIR" ] || say "  Pair       winfer → Settings → WinferConnect, then there: winferd pair '<link>'"
unsigned="$(printf '%s' "$result" | grep -oE '"[a-z]+":"not signed in"' | cut -d'"' -f2 | tr '\n' ' ')" || true
[ -z "$unsigned" ] || say "  Sign in    once, after logging in, with: $unsigned"
