# Descarga y descomprime antes los dos paquetes en W.
# wpa_supplicant 2.11 estático para el M11 (BSD) con libnl 3.11 (LGPL-2.1)
set -e
W=~/.cache/wa/rom/wpa; cd $W; export TMPDIR=~/.cache/wa/build
if [ ! -f out/lib/libnl-genl-3.a ]; then
  (cd libnl-3.11.0 && CC=$HOME/.cache/wa/zcc AR=$HOME/.cache/wa/zar RANLIB="$HOME/.cache/wa/zig/ziglang/zig ranlib" CFLAGS="-Os -ffunction-sections -fdata-sections" PATH=$W/nada:$PATH ./configure --host=aarch64-linux-musl --prefix=$W/out --enable-static --disable-shared --disable-cli --disable-debug > cfg.log 2>&1 && make -j2 lib/libnl-3.la lib/libnl-genl-3.la > make.log 2>&1)
  # Solo hacen falta estas dos; flex y bison son para las demás.
  mkdir -p out/lib out/include; cp libnl-3.11.0/lib/.libs/libnl-3.a libnl-3.11.0/lib/.libs/libnl-genl-3.a out/lib/; cp -r libnl-3.11.0/include out/include/libnl3
fi
cd wpa_supplicant-2.11/wpa_supplicant
cat > .config <<'C'
CONFIG_DRIVER_NL80211=y
CONFIG_LIBNL32=y
CONFIG_CTRL_IFACE=y
CONFIG_BACKEND=file
CONFIG_TLS=internal
CONFIG_INTERNAL_LIBTOMMATH=y
CONFIG_INTERNAL_LIBTOMMATH_FAST=y
CONFIG_NO_CONFIG_BLOBS=y
CONFIG_IEEE80211W=y
CONFIG_IEEE80211R=y
CONFIG_IEEE80211AC=y
CONFIG_ELOOP=eloop
CONFIG_L2_PACKET=linux
C
make -j2 CC=$HOME/.cache/wa/zcc EXTRA_CFLAGS="-Os -ffunction-sections -fdata-sections -I$W/out/include/libnl3" LDFLAGS="-static -Wl,--gc-sections -L$W/out/lib -s" LIBS="-L$W/out/lib -lnl-genl-3 -lnl-3 -lm -lpthread" V=1 wpa_supplicant > $W/wpa.log 2>&1
cp wpa_supplicant $W/out/; file $W/out/wpa_supplicant; ls -l $W/out/wpa_supplicant
