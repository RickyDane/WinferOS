#!/bin/bash
# Starts a raw image in QEMU as a server at Vultr would: on a larger disk, with Vultr's name in the hardware and a
# stand-in for its metadata service. Checks what seed-vultr makes of it. On Linux, with the packages test/image.sh needs
# and python3:
#
#   test/vultr.sh out/winfer-os-amd64.raw
set -euo pipefail
image="$(realpath "$1")"
work="$(mktemp -d)"
pids=()
cleanup() {
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  rm -rf "$work"
}
trap cleanup EXIT
fail() { echo "FAILED  $*"; tail -n 40 "$work/console" 2>/dev/null; exit 1; }
ok() { echo "ok      $*"; }

for k in key other host; do ssh-keygen -q -t ed25519 -N "" -C "$k" -f "$work/$k"; done
uuid=6f1c2a0e-3b7d-4e55-9a10-2d4c8e7f1b93 serial=41234567 # what the server's hardware shows
metadata() { # <instance id> <host key file, or nothing> [the older number]
  { echo "#cloud-config"; [ -z "$2" ] || { echo "ssh_keys:"; echo "  ed25519_private: |"; sed 's/^/    /' "$2"; }; } > "$work/user-data"
  jq -n --arg id "$1" --arg old "${3:-1}" --rawfile key "$work/key.pub" --rawfile other "$work/other.pub" --rawfile user "$work/user-data" \
    '{hostname: "agents-1", "instance-v2-id": $id, instanceid: $old, interfaces: [], "public-keys": ($key + $other), region: {regioncode: "FRA"}, "user-data": $user, "vendor-data": []}' > "$work/v1.json"
}
metadata "$uuid" "$work/host"
free() { python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
port="$(free)"
# QEMU starts this for each connection to the service.
cat > "$work/service" <<EOF
#!/bin/bash
[ ! -e "$work/down" ] || sleep 60
while IFS= read -r line && [ "\${line%\$'\r'}" != "" ]; do :; done
printf 'HTTP/1.1 200 OK\r\nContent-Length: %s\r\nConnection: close\r\n\r\n' "\$(stat -c %s "$work/v1.json")"
cat "$work/v1.json"
EOF
chmod +x "$work/service"
# While this file exists the service is silent (requests stall), as it is in an outage.
touch "$work/down"

case "$image" in
  *arm64*)
    machine=(qemu-system-aarch64 -machine virt) native=aarch64
    firmware=/usr/share/AAVMF/AAVMF_CODE.fd vars=/usr/share/AAVMF/AAVMF_VARS.fd ;;
  *)
    machine=(qemu-system-x86_64 -machine q35) native=x86_64
    firmware=/usr/share/OVMF/OVMF_CODE_4M.fd vars=/usr/share/OVMF/OVMF_VARS_4M.fd ;;
esac
if [ "$(uname -m)" = "$native" ] && [ -w /dev/kvm ]; then accel=(-accel kvm -cpu host); else accel=(-accel "tcg,thread=multi" -cpu max); fi
# No virtio console: Vultr has none, and Linux has to start without the one Lima's VMs have.
cp "$vars" "$work/vars.fd"
cp --sparse=always "$image" "$work/disk.raw"
truncate -s 25G "$work/disk.raw"
"${machine[@]}" "${accel[@]}" -smp 4 -m 2048 -display none -monitor "${MONITOR:-none}" -smbios type=1,manufacturer=Vultr,product=VC2,serial=$serial -uuid "$uuid" \
  -drive "if=pflash,format=raw,readonly=on,file=$firmware" -drive "if=pflash,format=raw,file=$work/vars.fd" \
  -drive "if=virtio,format=raw,file=$work/disk.raw" -device virtio-net-pci,netdev=n0 \
  -netdev "user,id=n0,net=169.254.169.0/24,hostfwd=tcp:127.0.0.1:$port-:22,guestfwd=tcp:169.254.169.254:80-cmd:$work/service" \
  -device virtio-rng-pci -serial "file:$work/console" &
qemu=$!
pids+=("$qemu")
answers() { [ -n "$(ssh-keyscan -T 2 -p "$port" 127.0.0.1 2>/dev/null)" ]; }
# A first start waits for the service (as it always did): while it is silent, SSH doesn't answer, and it does once
# the service has answered.
sleep 30
! answers || fail "SSH answered before the metadata service did"
rm -f "$work/down"
ok "SSH waits for the metadata service at a first start"

echo "[127.0.0.1]:$port $(cut -d' ' -f1,2 "$work/host.pub")" > "$work/known"
# Only the host key that was passed along counts.
on() { local key="$1"; shift; ssh -i "$work/$key" -p "$port" -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile="$work/known" -o BatchMode=yes -o LogLevel=ERROR -o ConnectTimeout=10 root@127.0.0.1 "$@" < /dev/null; }
started="$(date +%s)"
until on key true 2>"$work/ssh"; do
  kill -0 "$qemu" 2>/dev/null || fail "QEMU stopped"
  [ $(($(date +%s) - started)) -lt "${WAIT:-600}" ] || fail "no login after ${WAIT:-600} s: $(tail -n 1 "$work/ssh")"
  sleep 2
done
ok "root's key and the host key that was passed along, after $(($(date +%s) - started)) s"
[ "$(on key hostname)" = agents-1 ] || fail "the host name"
ok "the host name"
[ "$(on key "df --output=size -BG / | tail -n 1 | tr -dc 0-9")" -ge 23 ] || fail "the disk didn't grow: $(on key df -h /)"
ok "the whole disk is there"
on key 'curl -fsS -m 60 -o /dev/null https://deb.debian.org/' || fail "no network"
ok "network and names"
failed="$(on key 'systemctl list-units --failed --no-legend --plain')"
[ -z "$failed" ] || fail "failed units: $failed"
ok "no failed units"

on key "sed -i '/ other\$/d' /root/.ssh/authorized_keys; systemctl restart winfer-seed-vultr"
! on other true 2>/dev/null || fail "a key that was taken out came back"
ok "a key that was taken out stays out"
# The same disk in another server, without a host key for it.
metadata second ""
on key "systemctl restart winfer-seed-vultr"
# The server's key changed, and sshd is reloaded for it at once (the fast path): sshd shows the new key while the old
# one is still pinned here. Wait until it shows a key that isn't the old one; the old one must then be refused under
# strict checking; and the new one must be the server's own key, and let the owner in.
old="$(cut -d' ' -f2 "$work/host.pub")"
started="$SECONDS"
until shown="$(ssh-keyscan -T 2 -t ed25519 -p "$port" 127.0.0.1 2>/dev/null | cut -d' ' -f3)" && [ -n "$shown" ] && [ "$shown" != "$old" ]; do
  [ $((SECONDS - started)) -lt 120 ] || fail "sshd still shows the old host key after a copy"
  sleep 2
done
! on key true 2>/dev/null || fail "the old host key was still accepted after the copy"
echo "[127.0.0.1]:$port ssh-ed25519 $shown" > "$work/known"
[ "$(cut -d' ' -f2 <<< "$(on key 'cat /etc/ssh/ssh_host_ed25519_key.pub')")" = "$shown" ] || fail "the key sshd shows isn't the server's own"
on key true || fail "no login at the copy"
ok "a copy gets a host key of its own, and sshd shows it"
# A key that the owner added by hand survives a restart while the service is silent: nothing is moved or removed
# before the service has said which server this is. (The hardware shows another id than the
# one it was set up with last, as in a copy, so it waits for the service.)
ssh-keygen -q -t ed25519 -N "" -C hand -f "$work/hand"
on key "printf '%s\n' '$(cat "$work/hand.pub")' >> /root/.ssh/authorized_keys"
touch "$work/down"
on key 'systemctl reboot' < /dev/null || true
sleep 60
! answers || fail "SSH answered while the service was silent after a restart"
rm -f "$work/down"
# The service answers with the same instance id, so sshd starts after the seed, which takes a moment.
started="$(date +%s)"
until on hand true 2>"$work/ssh"; do
  [ $(($(date +%s) - started)) -lt "${WAIT:-600}" ] || fail "no login with the key added by hand after ${WAIT:-600} s: $(tail -n 1 "$work/ssh")"
  sleep 2
done
on key true || fail "the owner's key is gone"
ok "a key added by hand survives a restart with the service silent"
ok "a copy waits for the service, as its hardware shows another id"
# A server whose hardware shows its id, as the UUID or as the older number in the serial, needs nothing from the service.
for shown in uuid serial; do
  if [ "$shown" = uuid ]; then metadata "$uuid" "$work/host"; else metadata third "$work/host" "$serial"; fi
  # At a start sshd comes after the new host key; here it runs already.
  on key "systemctl restart winfer-seed-vultr; systemctl restart ssh"
  echo "[127.0.0.1]:$port $(cut -d' ' -f1,2 "$work/host.pub")" > "$work/known"
  started="$SECONDS"
  until on key true 2>/dev/null; do [ $((SECONDS - started)) -lt 60 ] || fail "no login with the host key passed along ($shown)"; sleep 1; done
  boot="$(on key 'cat /proc/sys/kernel/random/boot_id')"
  touch "$work/down"
  on key 'systemctl reboot' < /dev/null || true
  until now="$(on key 'cat /proc/sys/kernel/random/boot_id' 2>/dev/null)" && [ "$now" != "$boot" ]; do
    [ $((SECONDS - started)) -lt 180 ] || fail "no login while the service is silent, though the hardware shows the id ($shown)"
    sleep 1
  done
  rm -f "$work/down"
  ok "with the service silent, the owner logs in after a restart: the hardware shows the id ($shown)"
done
