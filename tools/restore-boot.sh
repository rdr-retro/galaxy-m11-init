#!/sbin/sh
# Restaurar el boot original desde TWRP (terminal o adb shell):
#   sh restore-boot.sh /sdcard/android2rust-backup-boot.img
IMG=${1:-/sdcard/android2rust-backup-boot.img}
BOOT=/dev/block/by-name/boot
[ -e "$BOOT" ] || BOOT=/dev/block/bootdevice/by-name/boot
[ -f "$IMG" ] || { echo "no existe $IMG"; exit 1; }
echo "Restaurando $IMG en $BOOT"
dd if="$IMG" of=$BOOT bs=4096 && sync && echo "OK, reinicia"
