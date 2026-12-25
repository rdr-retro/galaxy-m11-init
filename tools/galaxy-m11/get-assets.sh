#!/bin/bash
# Baja de AOSP (android-2.2_r1, Apache-2.0) los iconos, las fuentes y el fondo
# que hacen falta para compilar y que no se guardan en el repositorio.
# Uso: get-assets.sh      (necesita curl y, para el fondo, python3 con Pillow o ImageMagick)
set -euo pipefail
base=https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-2.2_r1
cd "$(dirname "$0")/../../crates/vm/assets"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
get() { # ruta sha256 destino
    [ -f "$3" ] && echo "$2  $3" | sha256sum -c --status && return
    curl -sSfL --retry 4 --retry-delay 2 "$base/$1?format=TEXT" | base64 -d > "$tmp/f"
    echo "$2  $tmp/f" | sha256sum -c --status || { echo "$1 no es el archivo esperado" >&2; exit 1; }
    mkdir -p "$(dirname "$3")"; mv "$tmp/f" "$3"; echo "$3"
}
while read -r sha file; do
    case $file in
        fonts/*) get "data/$file" "$sha" "$file";;
        *) get "core/res/res/drawable-mdpi/${file#*/}" "$sha" "$file";;
    esac
done <<'LISTA'
b631b677af5aa7316297a8b56a1fe3bb1da706737f8c9785d5a5fc94faae1ea9 fonts/DroidSans-Bold.ttf
089bdaac95caeed25a8392a6f0606328d009473119f1c7465b642d5cebe5320c fonts/DroidSansMono.ttf
4e2371bc0e4cf6983342e150412f140da79d674c9be0b56458401f581072ecd3 fonts/DroidSans.ttf
028bdba907d15b3ef2fb169c40b13584794e2fe29ca227bafc1f4b0a3fb3ed86 fonts/NotoSansSymbols-Subset.ttf
31caafb309ac3076d3eb23a4ed8b7bcc6f656def70bdb48dafe58109e0aaa673 fonts/NotoSerif-Italic-Subset.ttf
893d6fa2dad3afe41cd3bebd0b70ef18b68dd7caf6f1d6bac34d74c5a89a6d8d fonts/NotoSerif-Regular-Subset.ttf
ee919e801c47feeacab21929779c4aa95c9ec8b6081c15e6d2de68cf71d8be9d fonts/Roboto-Bold.ttf
0b24b31c199e6f4d604052bacfb88d12c7fee3b2ed023a463694e814ae86132f fonts/Roboto-Medium.ttf
f277b26669737527c5e2f8f42b96cfce166ae78ff32e0e75494911c2ade39298 fonts/Roboto-Regular.ttf
4d8545a6572807e672624bc7cea60a0093ca8036f41970e92e35b86cf94fe94d fonts/Storopia.ttf
8a85e5b8a65bb7b1d4f5d22373624901cacbec44611f09a43fbaafd24ff0259a statusbar/stat_sys_battery_0.png
e114865ee8e30ebd0bcc9703d51b7b4034241d43bcacabc33d35492c4fd7199a statusbar/stat_sys_battery_100.png
3a86fe4d34edae399d1b12545f36216e1f9af09d9265f1fc44a19c4c74e0da14 statusbar/stat_sys_battery_10.png
41a13bc6e02e26523790489cb2e41748d2c9616818ce40d6fc98ae799a1cb7f0 statusbar/stat_sys_battery_20.png
93eaf82cd845fe56c7558f9af8fc728c8c809883bc9eb0a9ab9fcf79f7a19ca8 statusbar/stat_sys_battery_40.png
e323e8fecc675060ba3b85a1e43661af0979f9d88d7f66e9a23c6746c2f232de statusbar/stat_sys_battery_60.png
8f9f84c1ed8d2b11165d84b1facbe2f3714921438816e00e1ba20c23816c8ab3 statusbar/stat_sys_battery_80.png
1d62f718417f60c8db9e383c2d0c9df849ccf026857e5d059c69c94d7766a696 statusbar/stat_sys_battery_charge_anim0.png
8a115a28ca24eb0432885b877ff8b3672203c5651fea9e0cf5350c3dfba3aba2 statusbar/stat_sys_battery_charge_anim1.png
36cfa082353d4baa68f6415a4b4116d69c9c2ce9af6c937795a1d137b96286ef statusbar/stat_sys_battery_charge_anim2.png
351a7fed95be9a3984bff7860cc465d6ca1b9a6a95a52b7a0e6829ca13a4db58 statusbar/stat_sys_battery_charge_anim3.png
557dab0026d2b901f1e6ea8e5f40d13fae889554f3ff0d0adc601aa696bd9c71 statusbar/stat_sys_battery_charge_anim4.png
abe6457073325f87748ffc6c6c29aedee3b4446c82a792a74dfb0a7374ae96f2 statusbar/stat_sys_battery_charge_anim5.png
18a5e5c8cec6ed5b308208897ea2e61db376ec5603de07da5938a1acf047b4d2 statusbar/stat_sys_battery_unknown.png
39a12c30c599e0390d25fea66cb9c90e165cab17a49fc75ec68901a4e0be94a8 statusbar/stat_sys_signal_0.png
1aaf3ffec2bd28cb04703952b60eb14c1cf8f5915c5c96a22e094f201d33dfd7 statusbar/stat_sys_signal_1.png
b606f2d4130ff831440a7c508282a59109ad484ff98e3f3c1b1839eee569027e statusbar/stat_sys_signal_2.png
5569ea44aad19427286aff873042510e4349fe8409edefd645c3becd56d8b373 statusbar/stat_sys_signal_3.png
7d60516ab473866c918a10aa5adef688f5aac8c72cdcf2d32445bea5e4383f04 statusbar/stat_sys_signal_4.png
14099221dabfcc668d77f2966a64ff29c5cba69c4f2d2091172e7175a7c42444 statusbar/stat_sys_wifi_signal_0.png
0c1d46f2a83b917565e8d7f04dc89417fa8b5cefa82ce4971c6b3d2b5765aa48 statusbar/stat_sys_wifi_signal_1.png
b92b19834689b853d60abac7a5de83e5b76d366733998d758ff16a874085f90d statusbar/stat_sys_wifi_signal_2.png
e3fd456d34e90753fcc8dfbbbd763b4b6a6c292d72a6fe65e30d1b8eaea00011 statusbar/stat_sys_wifi_signal_3.png
a283e126e47b91e87edb13245ab72c048648c40dc2430d6e44945ca78915c747 statusbar/stat_sys_wifi_signal_4.png
LISTA
if [ ! -f wallpaper/default_wallpaper.png ]; then
    get core/res/res/drawable/default_wallpaper.jpg \
        3b3265853c84d5844f6f11c840374d0bfff4d9e23212c04572e884542e9fad53 "$tmp/fondo.jpg"
    mkdir -p wallpaper
    python3 -c 'import sys; from PIL import Image; Image.open(sys.argv[1]).convert("RGB").save(sys.argv[2])' \
        "$tmp/fondo.jpg" wallpaper/default_wallpaper.png 2>/dev/null ||
        convert "$tmp/fondo.jpg" "PNG24:wallpaper/default_wallpaper.png"
fi
echo "recursos listos"
