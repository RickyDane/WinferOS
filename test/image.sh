#!/bin/bash
# Starts an image in QEMU with a disk like the one Lima attaches, sets the machine up and runs
# test/machine.sh in it. On Linux, for an image of either architecture (without KVM it takes minutes):
#
#   apt-get install qemu-system-x86 ovmf (amd64) or qemu-system-arm qemu-efi-aarch64 (arm64), xorriso openssh-client
#   test/image.sh out/winfer-os-amd64.qcow2
set -euo pipefail
image="$(realpath "$1")"
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
qemu=""
cleanup() {
  [ -z "$qemu" ] || kill "$qemu" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT
fail() { echo "FAILED  $*"; tail -n 40 "$work/console" 2>/dev/null; exit 1; }

mac=52:54:00:12:34:56 port=$((20000 + RANDOM % 10000))
ssh-keygen -q -t ed25519 -N "" -f "$work/key"
mkdir "$work/cidata"
printf 'LIMA_CIDATA_%s\n' NAME=image-test USER=admin UID=1500 HOME=/home/admin.guest > "$work/cidata/lima.env"
printf 'ssh_authorized_keys:\n  - "%s"\n' "$(cat "$work/key.pub")" > "$work/cidata/user-data"
cat > "$work/cidata/network-config" <<EOF
ethernets:
  eth0:
    match:
      macaddress: '$mac'
    dhcp4-overrides:
      route-metric: 200
EOF
printf '#!/bin/sh\n: > /run/lima-boot-done\n' > "$work/cidata/boot.sh"
xorriso -as mkisofs -quiet -R -V cidata -o "$work/cidata.iso" "$work/cidata" 2>/dev/null

case "$image" in
  *arm64*)
    machine=(qemu-system-aarch64 -machine virt) native=aarch64
    firmware=/usr/share/AAVMF/AAVMF_CODE.fd vars=/usr/share/AAVMF/AAVMF_VARS.fd ;;
  *)
    machine=(qemu-system-x86_64 -machine q35) native=x86_64
    firmware=/usr/share/OVMF/OVMF_CODE_4M.fd vars=/usr/share/OVMF/OVMF_VARS_4M.fd ;;
esac
if [ "$(uname -m)" = "$native" ] && [ -w /dev/kvm ]; then accel=(-accel kvm -cpu host); else accel=(-accel "tcg,thread=multi" -cpu max); fi
cp "$vars" "$work/vars.fd"
"${machine[@]}" "${accel[@]}" -smp 4 -m 3072 -display none -monitor none \
  -drive "if=pflash,format=raw,readonly=on,file=$firmware" -drive "if=pflash,format=raw,file=$work/vars.fd" \
  -drive "if=virtio,format=qcow2,file=$image,snapshot=on" -drive "if=virtio,format=raw,readonly=on,file=$work/cidata.iso" \
  -device "virtio-net-pci,netdev=n0,mac=$mac" -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:$port-:22" \
  -device virtio-rng-pci -device virtio-serial -chardev "file,id=c0,path=$work/console" -device virtconsole,chardev=c0 -serial null &
qemu=$!

on() { ssh -i "$work/key" -p "$port" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=10 -o ServerAliveInterval=15 admin@127.0.0.1 "$@"; }
started="$(date +%s)"
until on true < /dev/null 2>/dev/null; do
  kill -0 "$qemu" 2>/dev/null || fail "QEMU stopped"
  [ $(($(date +%s) - started)) -lt 600 ] || fail "no answer over SSH after 10 minutes"
  sleep 2
done
echo "SSH after $(($(date +%s) - started)) s"
on 'test -e /run/lima-boot-done && test "$(hostname)" = image-test' < /dev/null || fail "the seed service didn't finish"
# A Nebula build with the winferd it will have.
on "case \$(. /etc/os-release; echo \$IMAGE_VERSION) in *-*) c=nebula ;; *) c=stable ;; esac; sudo /usr/local/lib/winfer-os/setup --channel \$c --name image-test --agents none --ssh-key '$(cat "$work/key.pub")'" < /dev/null || fail "setup"
on sudo bash -s < "$here/machine.sh"
# A start without the disk that Lima attaches (a QEMU/KVM host, say) answers over SSH too. Only that it answers is
# checked here: without the disk there's no user to log in as.
kill "$qemu" 2>/dev/null || true
cp "$vars" "$work/vars2.fd"
port=$((20000 + RANDOM % 10000))
"${machine[@]}" "${accel[@]}" -smp 4 -m 3072 -display none -monitor none \
  -drive "if=pflash,format=raw,readonly=on,file=$firmware" -drive "if=pflash,format=raw,file=$work/vars2.fd" \
  -drive "if=virtio,format=qcow2,file=$image,snapshot=on" \
  -device "virtio-net-pci,netdev=n0,mac=$mac" -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:$port-:22" \
  -device virtio-rng-pci -serial null &
qemu=$!
started="$(date +%s)"
until [ -n "$(ssh-keyscan -T 2 -p "$port" 127.0.0.1 2>/dev/null)" ]; do
  kill -0 "$qemu" 2>/dev/null || fail "QEMU stopped without the cidata disk"
  [ $(($(date +%s) - started)) -lt 600 ] || fail "no answer over SSH without the cidata disk after 10 minutes"
  sleep 2
done
echo "SSH without the cidata disk after $(($(date +%s) - started)) s"
