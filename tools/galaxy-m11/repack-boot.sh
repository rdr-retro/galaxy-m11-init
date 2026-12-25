#!/bin/sh
# Reconstruye una imagen boot Android v0/v1/v2 con un ramdisk nuevo
# de cualquier tamaño, desplazando las secciones siguientes
# (second, recovery_dtbo, dtb) y el trailer SEANDROIDENFORCE si
# existe. Kernel y demás secciones se conservan byte a byte; solo
# cambian en la cabecera ramdisk_size (offset 16) y, si hay
# recovery_dtbo, su offset (offset 1636, u64). Alineación a page.
#
# Uso: repack-boot.sh <boot.img> <ramdisk-nuevo.gz> <salida.img> <tamaño-partición>
# Aborta sin crear salida válida si no cabe en la partición.
set -eu
IN=$1
RD_NEW=$2
OUT=$3
PART_SIZE=$4

fail() { echo "ERROR repack: $1" >&2; exit 1; }

MAGIC=$(dd if="$IN" bs=8 count=1 2>/dev/null)
[ "$MAGIC" = "ANDROID!" ] || fail "sin cabecera ANDROID! ($MAGIC)"
u32() { od -An -tu4 -j "$1" -N 4 "$IN" | tr -d ' \n'; }

KERNEL_SIZE=$(u32 8)
RAMDISK_SIZE=$(u32 16)
SECOND_SIZE=$(u32 24)
PAGE=$(u32 36)
HEADER_VER=$(u32 40)
[ "$HEADER_VER" -le 2 ] || fail "cabecera boot v$HEADER_VER no soportada"
[ "$PAGE" -gt 0 ] || PAGE=2048
# page debe ser potencia de dos razonable para que los offsets
# de sección sean múltiplos suyos.
case "$PAGE" in 512|1024|2048|4096|8192|16384) ;; *) fail "page_size raro: $PAGE";; esac

RECOVERY_DTBO_SIZE=0
RECOVERY_DTBO_OFF=0
DTB_SIZE=0
if [ "$HEADER_VER" -ge 1 ]; then
  RECOVERY_DTBO_SIZE=$(u32 1632)
  RD_OFF_LO=$(u32 1636)
  RD_OFF_HI=$(u32 1640)
  RECOVERY_DTBO_OFF=$((RD_OFF_LO + RD_OFF_HI * 4294967296))
fi
if [ "$HEADER_VER" -ge 2 ]; then
  DTB_SIZE=$(u32 1648)
fi

align() { echo $(( ($1 + PAGE - 1) / PAGE * PAGE )); }
KERNEL_OFF=$PAGE
RAMDISK_OFF=$((KERNEL_OFF + $(align "$KERNEL_SIZE")))
SECOND_OFF=$((RAMDISK_OFF + $(align "$RAMDISK_SIZE")))
RECOVERY_DTBO_CALC_OFF=$((SECOND_OFF + $(align "$SECOND_SIZE")))
DTB_OFF=$((RECOVERY_DTBO_CALC_OFF + $(align "$RECOVERY_DTBO_SIZE")))
IMAGE_END=$((DTB_OFF + $(align "$DTB_SIZE")))

IN_SIZE=$(stat -c %s "$IN")
[ "$IMAGE_END" -le "$IN_SIZE" ] || fail "secciones ($IMAGE_END) más allá del boot leído ($IN_SIZE)"
if [ "$RECOVERY_DTBO_SIZE" -gt 0 ] && [ "$RECOVERY_DTBO_OFF" -ne "$RECOVERY_DTBO_CALC_OFF" ]; then
  fail "recovery_dtbo_offset de cabecera ($RECOVERY_DTBO_OFF) no coincide con el calculado ($RECOVERY_DTBO_CALC_OFF); no me fío, aborto"
fi

NEW_SIZE=$(stat -c %s "$RD_NEW")
NEW_ALIGN=$(align "$NEW_SIZE")
DELTA=$((NEW_ALIGN - $(align "$RAMDISK_SIZE")))
NEW_END=$((IMAGE_END + DELTA))

# Trailer Samsung SEANDROIDENFORCE justo tras la última sección:
# se conserva tras las secciones desplazadas.
TRAILER=0
if [ $((IMAGE_END + 16)) -le "$IN_SIZE" ]; then
  T=$(dd if="$IN" bs=1 skip="$IMAGE_END" count=16 2>/dev/null)
  [ "$T" = "SEANDROIDENFORCE" ] && TRAILER=16
fi

echo "boot v$HEADER_VER page=$PAGE kernel=$KERNEL_SIZE ramdisk=$RAMDISK_SIZE->$NEW_SIZE second=$SECOND_SIZE recovery_dtbo=$RECOVERY_DTBO_SIZE dtb=$DTB_SIZE"
echo "imagen $IMAGE_END -> $NEW_END (+$DELTA, trailer=$TRAILER), partición=$PART_SIZE"
[ $((NEW_END + TRAILER)) -le "$PART_SIZE" ] || fail "imagen nueva ($((NEW_END + TRAILER))) no cabe en la partición boot ($PART_SIZE)"

rm -f "$OUT"
# Cabecera + kernel tal cual, hasta el inicio del ramdisk.
dd if="$IN" of="$OUT" bs="$PAGE" count=$((RAMDISK_OFF / PAGE)) 2>/dev/null
# Ramdisk nuevo + relleno a page.
cat "$RD_NEW" >> "$OUT"
PAD=$((NEW_ALIGN - NEW_SIZE))
[ "$PAD" -eq 0 ] || dd if=/dev/zero bs=1 count="$PAD" >> "$OUT" 2>/dev/null
# Resto de secciones (second/dtbo/dtb) desplazadas, byte a byte.
REST_OFF=$SECOND_OFF
REST_LEN=$((IMAGE_END - REST_OFF))
if [ "$REST_LEN" -gt 0 ]; then
  dd if="$IN" bs="$PAGE" skip=$((REST_OFF / PAGE)) count=$((REST_LEN / PAGE)) >> "$OUT" 2>/dev/null
fi
[ "$TRAILER" -eq 0 ] || dd if="$IN" bs=1 skip="$IMAGE_END" count=16 >> "$OUT" 2>/dev/null

# Parche de cabecera: ramdisk_size y recovery_dtbo_offset.
put_u32() { # offset valor; octal: printf de dash/busybox no
  # interpreta \x en el formato de forma fiable (v3 lo usaba).
  printf "\\$(printf '%03o' $(($2 & 255)))\\$(printf '%03o' $((($2 >> 8) & 255)))\\$(printf '%03o' $((($2 >> 16) & 255)))\\$(printf '%03o' $((($2 >> 24) & 255)))" \
    | dd of="$OUT" bs=1 seek="$1" conv=notrunc 2>/dev/null
}
put_u32 16 "$NEW_SIZE"
if [ "$RECOVERY_DTBO_SIZE" -gt 0 ]; then
  NEW_DTBO_OFF=$((RECOVERY_DTBO_OFF + DELTA))
  put_u32 1636 $((NEW_DTBO_OFF & 4294967295))
  put_u32 1640 $((NEW_DTBO_OFF / 4294967296))
fi

OUT_SIZE=$(stat -c %s "$OUT")
[ "$OUT_SIZE" -eq $((NEW_END + TRAILER)) ] || fail "salida de $OUT_SIZE bytes, esperaba $((NEW_END + TRAILER))"
echo "repack OK: $OUT_SIZE bytes"
