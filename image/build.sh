#!/bin/sh
# Builds WinferOS's disk image for VMs, as root on Debian 13 of the same architecture:
#
#   apt-get install mmdebstrap dosfstools xfsprogs fdisk qemu-utils binutils
#   tools/build.sh   (needs rustup)
#   sh image/build.sh <output folder>
#
# Makes winfer-os-<arm64|amd64>.qcow2 and a list of the packages in it. The arm64 one is for VMs on
# Apple's chips only: its kernel uses 16 KB memory pages, which not every ARM chip has.
set -eu
cd "$(dirname "$0")/.."
[ $# = 1 ] || { echo "usage: image/build.sh <output folder>" >&2; exit 2; }
mkdir -p "$1"
OUT="$(cd "$1" && pwd)"
ARCH="$(dpkg --print-architecture)"
case "$ARCH" in
  # Compilers and type checkers run about 15% faster with 16 KB pages than with 4 KB.
  arm64) KERNEL=linux-image-arm64-16k EFI=aa64 BOOT=BOOTAA64.EFI ;;
  amd64) KERNEL=linux-image-cloud-amd64 EFI=x64 BOOT=BOOTX64.EFI ;;
  *) echo "no image for $ARCH" >&2; exit 1 ;;
esac
[ -f "os/tools/$ARCH/agent-tools" ] || { echo "no os/tools/$ARCH/agent-tools: run tools/build.sh first" >&2; exit 1; }
# What the disk looks as large as; it takes only what's used. A larger one grows at the first start.
DISK="${WINFER_OS_DISK:-32G}"
ESP_MIB=512

work="$(mktemp -d /var/tmp/winfer-os.XXXXXX)"
root="$work/root"
esp_loop="" root_loop=""
cleanup() {
  for m in "$work/mnt" "$root/boot/efi" "$work/boot" "$work/esp" "$root/dev" "$root/sys" "$root/proc"; do ! mountpoint -q "$m" || umount -R "$m"; done
  for l in $esp_loop $root_loop; do losetup -d "$l"; done
  rm -rf "$work"
}
trap cleanup EXIT
step() { printf '==> %s\n' "$*" >&2; }

step "Debian"
# Without docs and the like from the first package on.
# shellcheck disable=SC2046
set -- $(sed -n 's/^\(path-[a-z]*=.*\)/--dpkgopt=\1/p' os/rootfs/etc/dpkg/dpkg.cfg.d/* image/rootfs/etc/dpkg/dpkg.cfg.d/*)
mmdebstrap --quiet --variant=apt --format=directory "$@" --aptopt='Acquire::Languages "none"' --aptopt='APT::Install-Recommends "false"' \
  --include=ca-certificates,init,udev,kmod,systemd-resolved,systemd-timesyncd,systemd-repart,initramfs-tools,zstd \
  trixie "$root" http://deb.debian.org/debian
printf '%s\n' "deb http://deb.debian.org/debian trixie main" "deb http://deb.debian.org/debian trixie-updates main" \
  "deb http://security.debian.org/debian-security trixie-security main" > "$root/etc/apt/sources.list"

mount --bind /proc "$root/proc"
mount --rbind /sys "$root/sys" && mount --make-rslave "$root/sys"
mount --rbind /dev "$root/dev" && mount --make-rslave "$root/dev"
in_root() { chroot "$root" env -i HOME=/root PATH=/usr/sbin:/usr/bin:/sbin:/bin LC_ALL=C.UTF-8 DEBIAN_FRONTEND=noninteractive SYSTEMD_RELAX_ESP_CHECKS=1 "$@"; }
cp /etc/resolv.conf "$root/etc/resolv.conf.build"
rm -f "$root/etc/resolv.conf" && mv "$root/etc/resolv.conf.build" "$root/etc/resolv.conf"
# Nothing starts while building.
printf '#!/bin/sh\nexit 101\n' > "$root/usr/sbin/policy-rc.d"
chmod 0755 "$root/usr/sbin/policy-rc.d"

cp -R --preserve=mode,links image/rootfs/. "$root/"
# The 16 KB kernel keeps no memory back against fragmentation: with it, programs get killed while memory is
# free (144 MB of reserve here). base.sh does the same for machines made before. 4 KB kernels keep the default.
[ "$ARCH" != arm64 ] || printf 'vm.watermark_boost_factor = 0\n' > "$root/etc/sysctl.d/61-winfer-os-16k.conf"
mkdir -p "$root/opt/build"
cp -R os/. "$root/opt/build/"
rm "$root/opt/build/rootfs/usr/sbin/policy-rc.d"
in_root sh /opt/build/base.sh --image
rm -rf "$root/opt/build"

step "Kernel and boot loader"
# Boot entries name files as seen from their file system's root, so it has to be one of its own already.
mkdir -p "$work/boot" "$root/boot/efi"
mount -t tmpfs boot "$work/boot"
mount --bind "$work/boot" "$root/boot/efi"
mkdir -p "$root/boot/efi/EFI/BOOT" "$root/boot/efi/EFI/systemd" "$root/boot/efi/loader"
in_root apt-get -qq install -y systemd-boot systemd-boot-efi "$KERNEL" >/dev/null
cp "$root/usr/lib/systemd/boot/efi/systemd-boot$EFI.efi" "$root/boot/efi/EFI/BOOT/$BOOT"
cp "$root/usr/lib/systemd/boot/efi/systemd-boot$EFI.efi" "$root/boot/efi/EFI/systemd/"
printf 'timeout 0\neditor no\n' > "$root/boot/efi/loader/loader.conf"
version="$(ls "$root/usr/lib/modules")"
# (etc/kernel/cmdline: Lima's VMs have hvc0. Where it's missing, as at Vultr, x86 doesn't start without tty0.)
# Later kernels register themselves (Debian's /etc/kernel/postinst.d/zz-systemd-boot).
in_root kernel-install add "$version" "/boot/vmlinuz-$version" "/boot/initrd.img-$version"
ls "$root"/boot/efi/loader/entries/*.conf >/dev/null || { echo "no boot entry was made" >&2; exit 1; }

step "Clean up"
in_root systemctl enable -q systemd-networkd systemd-resolved systemd-timesyncd winfer-seed winfer-seed-vultr
# No console to log in at, nobody to ask at the first start, and nothing that waits for every network. The
# kernel gets its randomness from the VM, and nothing else needs the boot partition at a start. The mounts
# are for tools nobody has here, and systemd waits a second after five mounts at once.
in_root systemctl mask -q getty@.service console-getty.service systemd-firstboot.service systemd-networkd-wait-online.service \
  systemd-boot-random-seed.service systemd-pstore.service systemd-network-generator.service dpkg-db-backup.timer \
  sys-fs-fuse-connections.mount sys-kernel-config.mount
in_root apt-get -qq update
in_root apt-get -qq -y upgrade >/dev/null
in_root dpkg-query -W -f '${Package} ${Version} ${Installed-Size}\n' > "$OUT/winfer-os-$ARCH.packages"
in_root apt-get clean
# A sixth of Node is names for debuggers.
strip "$root/usr/bin/node"
umount "$root/boot/efi" && umount -R "$root/dev" && umount -R "$root/sys" && umount "$root/proc"
# What has to be each machine's own, and what only the build needed.
rm -rf "$root"/etc/ssh/ssh_host_* "$root"/var/lib/apt/lists/* "$root"/var/cache/apt/*.bin "$root"/var/log/* "$root"/tmp/* "$root"/var/tmp/* \
  "$root"/var/lib/systemd/random-seed "$root"/var/lib/dbus/machine-id "$root"/root/.[!.]* "$root"/run/*
: > "$root/etc/machine-id"
# With this folder, which Debian's systemd brings, the logs are on the disk and survive a restart.
in_root install -d -m 2755 -g systemd-journal /var/log/journal
install -m 0755 os/rootfs/usr/sbin/policy-rc.d "$root/usr/sbin/policy-rc.d"
ln -sf ../run/systemd/resolve/stub-resolv.conf "$root/etc/resolv.conf"
echo winfer-os > "$root/etc/hostname"
# Tells systemd that the caches made from /usr are up to date, or the first start makes them all again.
printf 'Up to date with /usr as of the build.\n' | tee "$root/etc/.updated" > "$root/var/.updated"
touch -r "$root/usr" "$root/etc/.updated" "$root/var/.updated"

step "Disk"
raw="$work/disk.raw"
truncate -s "$DISK" "$raw"
# https://uapi-group.org/specifications/specs/discoverable_partitions_specification/
if [ "$ARCH" = arm64 ]; then type=B921B045-1DF0-41C3-AF44-4C6F280D3FAE; else type=4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709; fi
sfdisk -q "$raw" <<EOF
label: gpt
start=1MiB, size=${ESP_MIB}MiB, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name=esp
type=$type, name=root
EOF
# By offset instead of partition devices, which containers don't get.
offset() { sfdisk -J "$raw" | python3 -c "import json,sys; p = json.load(sys.stdin)['partitiontable']['partitions'][$1]; print(p['start'] * 512, p['size'] * 512)"; }
read -r start size <<EOF
$(offset 0)
EOF
esp_loop="$(losetup -f --show -o "$start" --sizelimit "$size" "$raw")"
read -r start size <<EOF
$(offset 1)
EOF
root_loop="$(losetup -f --show -o "$start" --sizelimit "$size" "$raw")"
mkfs.vfat -F 32 -n WINFERBOOT "$esp_loop" >/dev/null
# XFS: copies share their data (cp --reflink), and small synced writes, git's and npm's, take a third of ext4's time.
# Allocation groups of 8 GiB, or 1 GiB for the Vultr raw image (1.4 GB root). The first start grows the disk in
# whole groups, a last one of at least 511 MiB on any whole-GB disk from 32 GB up, so no group is left nearly full,
# where XFS won't clone (cp fails with "No space left on device"). Fewer, larger groups than mkfs's own choice (4 at
# 32 GB, 25 on a 25 GB raw disk). mkfs fails, rather than make a bad file system, if the disk is too small for the group size.
if [ -n "${WINFER_OS_RAW:-}" ]; then agsize=1g; else agsize=8g; fi
mkfs.xfs -q -L winfer-os -d agsize="$agsize" "$root_loop"
mkdir -p "$work/esp" "$work/mnt"
mount "$esp_loop" "$work/esp"
rm -f "$work/boot/loader/random-seed"
cp -R "$work/boot/." "$work/esp/"
umount "$work/boot"
mount "$root_loop" "$work/mnt"
# On arm64 programs are padded with zeros, which take no space this way.
cp -a --sparse=always "$root/." "$work/mnt/"
echo "$(du -sm "$work/mnt" | cut -f1) MB used, $(wc -l < "$OUT/winfer-os-$ARCH.packages") packages" >&2
umount "$work/mnt" "$work/esp"
losetup -d "$esp_loop" && esp_loop=""
losetup -d "$root_loop" && root_loop=""

if [ -n "${WINFER_OS_RAW:-}" ]; then
  # Vultr takes disks only as they are. With WINFER_OS_DISK=1900M it fits into a release, and any plan's disk.
  step "winfer-os-$ARCH.raw"
  cp --sparse=always "$raw" "$OUT/winfer-os-$ARCH.raw"
  exit 0
fi
step "winfer-os-$ARCH.qcow2"
# Lima reads this kind itself, so macOS needs no other program.
qemu-img convert -f raw -O qcow2 -c -o compression_type=zstd,cluster_size=2M -m 8 -W "$raw" "$OUT/winfer-os-$ARCH.qcow2"
(cd "$OUT" && sha256sum "winfer-os-$ARCH.qcow2" > "winfer-os-$ARCH.qcow2.sha256" && ls -l "winfer-os-$ARCH.qcow2" >&2)
