# asteroid-rust en Galaxy M11 (SM-M115F)

## Kernel Samsung

Fuente: https://opensource.samsung.com/uploadSearch?searchValue=m115f
Paquetes publicados para SM-M115F (consultado 2026-12-18):

- `M115FXXU3BVD1` — SM-M115F_SEA_RR_Opensource.zip (Android 11)
- `M115FXXS5CWK3` — SM-M115F_SEA_12_Opensource.zip (Android 12, el último)
- `M115FXXU2AUC1` — SM-M115F_CIS_QQ_Opensource.zip (Android 10)

El M11 con v38 devolvió Linux 4.9.227-26538754 en
`/proc/sys/kernel/osrelease` (SDM450/Snapdragon 450, Cortex-A53,
Adreno 506, pantalla 720×1560). La ROM reutiliza el kernel Samsung.
El instalador modifica el boot y puede aplicar parches a su kernel.
Compilar el kernel desde aquí sería
posible (aarch64, defconfig de la plataforma msm8953/sdm450 del
paquete) pero innecesario y arriesgado sin el boot.img stock para
comparar. Drivers que usa este init: MDSS fbdev
(`/dev/graphics/fb0`) y táctil evdev (`/dev/input/event*`,
ABS_MT_POSITION_X/Y), ambos del kernel stock.

## Init Rust

`crates/galaxy-m11-init`: binario aarch64 musl estático
(`android2rust-init`, ~4,8 MB) que como PID 1 monta
/proc /sys /dev, abre fb0 y evdev, arranca el Launcher Froyo 2.2
desde `/android2rust/apps/` (bind desde `/cache/android2rust`,
sin cifrar; /data con FBE no se puede leer sin keymaster) y pinta
320×480 escalado bilineal a 720×1560 con barra blanca. Tacto =
clics, KEY_BACK = atrás. Nunca sale: error = página en pantalla
+ log en `/android2rust/init.log` y kmsg. Sin SQLite en este
build (sin compilador C cruzado): favoritos no persisten.

Compilar:
`RUSTFLAGS="-C linker=rust-lld" cargo build --release -p galaxy-m11-init --target aarch64-unknown-linux-musl`

## Paquete TWRP

`galaxy-m11-android2rust-twrp.zip` (16 MB): al flashearlo en TWRP

1. Copia previa del boot a `/sdcard/android2rust-backup-boot-<fecha>.img`
   (y copia fija `android2rust-backup-boot.img`). Sin copia, aborta.
2. Instala el sistema en `/cache/android2rust`. El v2 falló en
   el M11 de Raúl (2026-12-18) con «no pude montar cache» tras
   verificar la copia del boot; abortó sin escribir el boot.
   Causa probable: v2 solo probaba `/dev/block/by-name/cache`
   (y bootdevice) con `mount -t ext4` forzado, sin mirar si TWRP
   ya tenía cache montada ni probar auto/f2fs ni las rutas
   `platform/*/by-name`. El v3 prueba todo eso y, si cache sigue
   sin montar, instala en la SD externa
   (`/external_sd/android2rust`, montada de verdad: ahí cayó la
   copia del boot). El init busca el sistema en ambos sitios:
   cache por PARTNAME en sysfs (ext4/f2fs) y particiones de SD
   externa mmcblk1p*/sd* (vfat/exfat/ext4/f2fs). Si el sistema
   quedó en la SD, no sacarla: vive en ella.
3. Parchea solo el ramdisk: `/init` pasa a ser android2rust-init
   (original como `/init.stock`). Kernel intacto. El v3 falló en
   el M11 de Raúl (2026-12-18) porque el ramdisk nuevo
   (3665217 B) no cabía en el hueco original (1436454 B; boot v2,
   kernel 12662011 B, page 2048) y abortó sin tocar el boot, con
   el sistema ya instalado en `/cache/android2rust`. El v4
   reconstruye la imagen boot completa con
   `tools/galaxy-m11/repack-boot.sh`: desplaza second,
   recovery_dtbo y dtb (byte a byte), actualiza `ramdisk_size`
   y `recovery_dtbo_offset`, conserva el trailer
   SEANDROIDENFORCE, alinea a page y verifica que la imagen
   cabe en la partición boot (67108864 B en su M11; la imagen
   pasa de ~14 MB a ~16,4 MB). Si no cabe o la cabecera no
   encaja, aborta sin escribir. Repack probado en seco con
   imagen v2 sintética de los tamaños exactos de su M11
   (second/dtbo/dtb/trailer incluidos): secciones idénticas,
   offsets y cabecera verificados parseando la salida; también
   v0 y aborto por exceso de tamaño. Ojo: el parche de cabecera
   usa printf octal, el `\x` de v3 no lo interpreta dash/busybox
   de forma fiable.

Requisitos: bootloader desbloqueado (Raúl lo tiene), TWRP
instalado, vbmeta con verificación desactivada (si no, el boot
parcheado no arranca: flashear vbmeta desactivado antes).

## vbmeta desactivado

Primer intento (2026-12-18): cabecera AVB sin firmar,
algoritmo NONE. El bootloader Samsung lo rechazó en modo
download: `partition vbmeta / Reason CUSTOM vbmeta /VBMETA :
No sign info`, con OEM LOCK OFF. En Samsung el vbmeta custom
tiene que llevar firma, aunque sea de test.

Segundo intento, firmado con avbtool oficial AOSP
(`external/avb`, rama lineage-21.0, avbtool 1.3.0) y la clave
de test pública de AOSP `testkey_rsa4096.pem`:

```bash
python3 avbtool.py make_vbmeta_image --flags 3 \
  --algorithm SHA256_RSA4096 --key testkey_rsa4096.pem \
  --padding_size 4096 --output vbmeta.img
python3 avbtool.py verify_image --image vbmeta.img \
  --key testkey_rsa4096.pem
# vbmeta: Successfully verified SHA256_RSA4096 vbmeta struct
```

`info_image`: libavb 1.0, header 256 B, auth 576 B, aux
1088 B, clave pública sha1
`2597c218aae470a130f61162feaae70afd97f011`, algoritmo
SHA256_RSA4096, rollback 0, **flags 3** = hashtree
desactivado + verificación desactivada, sin descriptores,
tamaño 4096.

- `vbmeta-disabled-signed-m115f.img` — sha256
  `98960d1dd261dd41ef6be611dc3afa357fe08b5e475ce58f7f5329a264b25025`
- `vbmeta-disabled-signed-m115f-odin-AP.tar` (ustar con
  `vbmeta.img` en la raíz, para Odin) — sha256
  `f40553a21b48dbe08fb770a501cd59466ec107e0748ff6d6fb668390b5aa635e`

Aviso: sigue siendo un vbmeta sin descriptores, ahora
firmado con clave de test pública. Desactiva la verificación
de arranque y dm-verity, baja la seguridad del arranque, y el
Android stock puede no arrancar con él hasta restaurar el
vbmeta original (backup TWRP si lo incluía, o reflashear la
ROM oficial por Odin). Riesgo: que el bootloader Samsung
siga rechazándolo por no ser firma Samsung; con OEM LOCK OFF
lo habitual en estos modelos es que acepte vbmeta firmado con
clave de test. Si lo rechaza otra vez, alternativa: parchear
los flags del vbmeta stock de su firmware oficial (hace falta
su vbmeta.img stock) o usar el vbmeta desactivado de la
comunidad para M115F, verificando hash y origen.

## Pasos para Raúl

1. En TWRP: Backup completo (boot, system, data y vbmeta si
   TWRP lo expone) a la SD. Hecho por Raúl el 2026-12-18.
2. Vbmeta, una de dos vías:
   - Odin (vía Samsung habitual en el M115F): modo download
     (Vol+ y Vol- con USB), Odin > casilla **AP** >
     `vbmeta-disabled-signed-m115f-odin-AP.tar` > Start. Al terminar,
     entrar directo en TWRP (Vol+ + Power), sin arrancar el
     sistema stock entre medias.
   - TWRP: Install > Install Image >
     `vbmeta-disabled-signed-m115f.img` > partición **vbmeta**, solo
     si TWRP la expone en la lista. Si no aparece, vía Odin.
3. En TWRP: Install > `galaxy-m11-android2rust-twrp-v15.zip`
   (el v15, no el v1-v14). **Sin wipe cache**: el sistema vive en
   /cache o en la SD externa, un wipe cache se lo cargaría.
4. Reiniciar y pulsar Power en el aviso de bootloader.
   Esperado: vibra 3 veces nada más arrancar (primera señal del
   init), luego 1 (pantalla abierta y colores), 2 (sistema
   encontrado), 3 (Launcher) y escritorio
   Froyo con barra blanca, tacto funcionando.
5. Si se salta el vbmeta: el bootloader rechaza el boot
   parcheado y no arranca el sistema (error de verificación /
   vuelta a download o recovery). No se rompe nada: se flashea
   el vbmeta y se repite.
6. Si no arranca o pantalla negra: entrar en TWRP (Vol+ +
   Power), Advanced > File Manager, y leer primero las etapas
   (`/cache/android2rust/stage.txt` o
   `/external_sd/android2rust-stage.txt`: última línea = hasta
   dónde llegó) y luego el log completo
   (`/cache/android2rust/init.log` y
   `/external_sd/android2rust-init.log`). Si no hay ni etapas ni
   log nuevos, el init no corrió o no montó almacenamiento. El
   log dice cmdline, particiones, fb0/formato/stride, commit
   MDSS, backlight, dmesg de display y panic. Foto de eso y
   seguimos. Para volver:
   TWRP > Install > Install Image >
   `/external_sd/android2rust-backup-boot.img` en boot,
   restaurar también el vbmeta original del backup y reiniciar.
   Vuelta completa: ROM oficial por Odin (AP/BL/CP/CSC)
   restaura boot y vbmeta stock.

## Pantalla negra con v4 (2026-12-18) y v5

Raúl flasheó el v4 (vbmeta firmado ya aceptado, instalador
completo) y al arrancar: pantalla negra, sin logo ni error.
Causa probable: el init pintaba en la memoria del framebuffer
MDSS pero nunca hacía commit de pantalla
(`MSMFB_DISPLAY_COMMIT`): en panel command-mode eso no presenta
nada. Agravantes: sin unblank/backlight por sysfs, log solo en
`/android2rust/init.log` (inexistente si el sistema no se
encontraba), sin espera a dispositivos, sin alimentar watchdog
y sin pintar nada si `render_gui` devolvía None.

El v5 (init recompilado, instalador v4 con mejoras) añade:
commit MDSS + FBIOPAN tras cada frame, unblank y backlight a
máximo por sysfs, patrón de colores 3 s antes del Launcher,
log persistente con fsync en cache y SD externa desde el
primer instante (montadas aunque no haya sistema), espera a
cache/fb0 hasta 10 s, SELinux a permisivo si viene enforcing,
vibración de señal de vida, watchdog alimentado, latido y
página de diagnóstico si no hay content view. El instalador
aparta el log anterior como `android2rust-init-v4.log`, borra
`/init` antes de copiar (por si era symlink) y verifica el
boot leyéndolo de vuelta. Zip v5 sha256
`a8c6f01082b3b0dcc7f97e33227f8a9e4336273693ac5cd810590b723491a55e`,
init sha256
`2cbdc440ce3da9891a63e2001e9f84d203294b8bb2d9f2bb813288c7b66e85dc`.
Sin probar en hardware: el patrón y el log separan fallo de
display de fallo de arranque en el siguiente intento.

## El v5 no se pudo instalar sobre el v4 y v6 (2026-12-18)

Raúl flasheó el v5 y el instalador abortó sin escribir el boot:
«ramdisk no es cpio.gz» (ramdisk=3665230, el tamaño del ramdisk
ya parcheado por v4, no el stock de 1436454). Causa: el
instalador exigía extraer el ramdisk existente como si fuera el
stock gzip para conservar sus archivos, y esa extracción falló
sobre el boot ya parcheado. El teléfono quedó intacto, con el
boot v4 y el sistema v5 ya copiado en `/cache/android2rust`.

El v6 hace el instalador idempotente: la extracción del ramdisk
actual es opcional y solo sirve para detectar el marcador
`android2rust-version` de v3/v4/v5 y conservar `/init.stock` si
sale; si falla, no aborta. El ramdisk nuevo se construye desde
cero con lista explícita (`./init`, `./android2rust-version` y
`./init.stock` si se rescató), porque `android2rust-init` no usa
ningún archivo del ramdisk stock. Se verifica que el ramdisk
generado descomprime y lista `init` antes de tocar el boot, y se
mantienen copia previa verificada, repack completo y verificación
leyendo de vuelta. Vale sobre boot stock, sobre v4/v5 y sobre sí
mismo. Probado en seco con imágenes boot v2 sintéticas de ramdisk
stock, ya parcheado y corrupto: en los tres casos ramdisk v6 +
repack verificados, kernel/dtbo/dtb/trailer intactos. Mismo init
que v5. Zip v6 sha256
`6e6bf0c7ab9afb0ba6a19ac205e23e374785280776baffdddf024028e4966d8f`.

## Riesgos y qué falta

- No probado en hardware: primera vez que este init corre en un
  M11 real. Puede fallar fbdev (si el kernel solo expone DRM),
  el rango táctil, o el tamaño del ramdisk.
- Sin boot.img stock aquí no se pudo verificar cabecera/ramdisk
  del M115F de Raúl; el instalador lo comprueba en el teléfono y
  aborta sin escribir si no encaja.
- Sin red, sonido, sensores ni telefonía: es el sistema gráfico
  con las apps del corpus, sobre el kernel Samsung.
- Restauración siempre posible con la copia del boot o firmware
  stock por Odin (modo download).

## El v6 escribió el boot, verificación falsa y v7 (2026-12-18)

Raúl flasheó el v6: repack OK (17197072 bytes), escribió el boot
parcheado y la verificación de relectura falló («el boot leído no
coincide»), sin restaurar automáticamente la copia. Reinició y
pantalla negra igual que v4. Causa probable de la verificación:
la imagen acaba en trailer SEANDROIDENFORCE de 16 bytes, su
tamaño no es múltiplo de 4096, el instalador releía bloques de
4096 de más y comparaba con `cmp -n`, opción que el BusyBox/
Toybox de TWRP puede no soportar. Falso negativo: el boot v6
probablemente quedó bien escrito y el fallo sigue siendo de
arranque/display, sin log leído todavía.

El v7 ataca las dos cosas:

- Instalador: relectura de exactamente los bytes generados
  (bloques completos + resto), `sync` y drop_caches, comparación
  SHA-256 de generado contra releído (o cmp de archivos del
  mismo tamaño exacto si TWRP no tiene sha256sum). Si de verdad
  no coincide, restaura la copia previa automáticamente. Logs y
  etapas del intento anterior se preservan en la SD con fecha
  antes de borrar el sistema. Ramdisk con entradas sin `./`
  (`init`, `android2rust-version`, `init.stock`, `dev/console`,
  `dev/null`, `dev/kmsg`) y comprobación ELF del init.
- Init recompilado: log temprano en memoria volcado al log
  persistente al montar cache/SD (antes cmdline/montajes se
  perdían), marcadores de etapa en
  `/cache/android2rust/stage.txt` y
  `/external_sd/android2rust-stage.txt`, vibraciones por etapa
  (1 init vivo, 2 framebuffer, 3 Launcher, larga error), LED,
  banner en consola, diagnóstico al log (cmdline, /proc/fb,
  /sys/class/graphics, /dev/dri, backlight/leds, montajes y
  dmesg filtrado de display), fb con fallback de stride/smem y
  log de fix/var completos, primer commit MDSS registrado con
  errno, patrón de 6 s con colores sólidos por segundo, commit
  repetido y backlight reencendido cada segundo.

Probado en seco: init aarch64 musl estático compilado, ramdisk
newc simulado con init 0100755 y nodos dev, repack sobre boot v2
sintético de tamaños M11 y relectura exacta con SHA-256
coincidente sobre partición simulada con relleno. Sin probar en
hardware. Zip v7 (16632647 bytes) sha256
`eafacb00ba265141f53bf860cc8627aa5b01a38c1fbb724953aa91aae30e414e`,
init sha256
`2713eb31fb0c393fa83e3483faa7ca911ae10827f55641163d1e12d9e047678e`.

## El v7 instaló sin error pero el init nunca corrió, y v8 (2026-12-18)

Raúl flasheó el v7 sin error (tras liberar la SD de copias de
boot de 67 MB acumuladas), reinició y se quedó en el logo
normal, sin stage.txt ni log en cache ni SD. Es decir: el init
nunca corrió o no pudo escribir nada. El ELF es aarch64 musl
estático correcto y el ramdisk newc gzip con init 0755 en raíz
se verificó en el instalador, así que el fallo está antes de
ejecutar /init o en su primer instante.

Causa probable principal: system-as-root legacy. El M11 salió
con Android 10; en esos dispositivos el kernel recibe
`skip_initramfs` y **ignora el ramdisk del boot**, montando
system como raíz. Nuestro /init nunca se ejecuta y el Android
stock (vbmeta desactivado vacío, data formateada por Raúl)
se cuelga en el logo. Es el caso que Magisk resuelve con
hexpatch del kernel `skip_initramfs -> want_initramfs`, más
parches Samsung defex/PROCA/RKP que pueden bloquear un init
no firmado. Agravantes en v4-v7: ramdisk construido desde
cero (sin fstab/prop.default stock), id SHA-1 de cabecera sin
actualizar y primera vibración tras montar almacenamiento
(espera de hasta 10 s a cache), así que ni la señal de vida
separaba «no corre» de «corre y se bloquea».

El v8 ataca todo eso:

- Helper nuevo `tools/galaxy-m11/bootpatch.rs` (Rust std,
  aarch64 musl estático en el zip): diagnóstico de cabecera,
  cmdline, formatos y presencia de skip_initramfs/defex/
  PROCA/RKP en kernel/dtb; hexpatch estilo Magisk en kernel
  crudo, dtb, recovery_dtbo y cmdline/extra_cmdline;
  `androidboot.selinux=permissive` añadido a la cmdline;
  repack completo desplazando secciones, actualizando
  kernel_size/ramdisk_size/recovery_dtbo_offset y el id
  SHA-1 como mkbootimg, trailer SEANDROIDENFORCE conservado.
- Si el kernel es gzip y skip_initramfs no se ve en crudo, el
  instalador lo descomprime, parchea y recomprime; si gzip
  avisa (datos tras el stream), no recomprime y lo deja crudo.
- Ramdisk sobre el stock completo si se encuentra (boot
  actual o copia más antigua de la SD, gzip/lz4/cpio según
  herramienta en TWRP), sustituyendo solo /init y conservando
  el original como /init.stock; si no, desde cero con puntos
  de montaje proc/sys/dev/cache/external_sd/android2rust/tmp.
- Diagnóstico en `/external_sd/android2rust-diag-v8.txt`
  (cmdline, formatos, parches aplicados, base del ramdisk).
- Instalador poda las copias de boot con fecha conservando la
  más antigua (stock): la SD se llenó con copias de 67 MB.
- Init: primera señal inconfundible antes de hilos y de
  montar almacenamiento: monta proc/sys/dev y vibra 3 veces.
  Si vibra, el init corre; si no, sigue sin ejecutarse y el
  diag de la SD dice si skip_initramfs estaba y se parcheó.

Probado en seco: bootpatch x86_64 sobre boot v2 sintético de
tamaños M11 con skip_initramfs en kernel/dtb/cmdline y
patrones defex/PROCA (parcheados, id SHA-1 verificado contra
hashlib, trailer y offsets correctos); kernel gzip sintético
descomprimido/parcheado/recomprimido; init y bootpatch
aarch64 musl estáticos compilados; sintaxis del instalador.
Sin cpio en esta máquina no se simuló el cpio del instalador
(en TWRP funcionó en v7). Sin probar en hardware. Zip v8
(17935886 bytes) sha256
`23df126952995dc9d0ca27b9341bbfc996f525b90866602d3e94bc794bddd4bc`,
init sha256
`da80d4babeae22ce69e13ede0b628dfd13d29b61bf277e4cc5263391d7cd4b4a`,
bootpatch sha256
`982cf306f0ffb2f241d1f4faaacb9002e43b8a0d324656a43e0933efcce33deb`.

## El v8 vibró pero se quedó en el logo, y v9 (2026-12-18)

Raúl flasheó el v8: al arrancar vibró 3 veces seguidas en el
logo Samsung y ahí se quedó, sin stage.txt ni init.log (solo
diag e install log del instalador). Es decir: el parche
`skip_initramfs` funcionó y el init corre por primera vez en
el M11, pero se atasca después de la primera señal y antes de
escribir nada persistente. Causa probable: en v8 todo el
almacenamiento se montaba en `early_mounts()` antes de abrir
pantalla, y el marcador/log solo se escribían al final; un
`mount` colgado (cache/SD sin responder), la espera a bloques
o el desmontaje de cache si no había sistema dejaban el logo
eterno sin pista. Agravantes: log temprano que se perdía si
aún no había destino montado, nodos de bloque fiados a
devtmpfs (que al montarse tapa los del ramdisk stock) y
watchdog sin alimentar si el hilo principal se atascaba.

El v9 reordena el arranque para que ninguna etapa pueda
colgarse sin dejar rastro:

- Pantalla antes que almacenamiento: montajes básicos
  proc/sys/dev, fb0 temprano (espera máxima 5 s), vibración 1
  y patrón de colores. Si ni colores se ven, es display.
- Almacenamiento en hilo con timeout global de 30 s por
  intento mientras se repinta el patrón; si vence o no hay
  sistema, página de error en pantalla, vibración larga y
  reintento cada 10 s. Nunca logo eterno.
- Cada `mount` de cache/SD va en un hijo fork con timeout de
  4 s: si el syscall se atasca se mata al hijo y el init
  sigue vivo.
- Cache y SD quedan montadas para log aunque ahí no esté el
  sistema (v8 desmontaba), y stage.txt/log temprano se
  vuelcan en cuanto algo monta, no al final.
- Nodos de bloque creados desde sysfs (major:minor de
  `/sys/class/block/*/dev`) si devtmpfs no los pobló;
  particiones por PARTNAME, SD mmcblk1p*/mmcblk1/sd*.
- Watchdog alimentado por hilo independiente, stdout y kmsg
  no bloqueantes, evdev abierto con O_NONBLOCK.
- Vibraciones: 3 init vivo, 1 pantalla+colores, 2 sistema
  encontrado, 3 Launcher, larga error/reintento.

Probado en seco: init aarch64 musl estático compilado
(sha256 `62f41ddf797cd7874d414868d27f2a61e87b0ecb3008ecb59abfb24f3c4c9706`),
instalador con sintaxis verificada, zip v9 integridad OK
(sha256 `e35b40a491f35b3d92b74440ebb018433456a4b5aa1f6927af38c4a27dec680d`).
Sin probar en hardware.

## El v9 vibró 3 y solo logo, y v10 (2026-12-18)

Raúl flasheó el v9: vibró 3 veces (init vivo) y se quedó en el
logo Samsung, sin vibración de pantalla, sin colores y sin
error pintado. Es decir, se atasca entre la primera señal y
abrir/pintar fb0: candidatos `basic_mounts` (selinux/devpts/
tmpfs), `console_banner` abriendo `/dev/tty0`, abrir watchdog,
`wake_display` escribiendo sysfs de backlight, `open` de fb0
sin O_NONBLOCK, `FBIOBLANK`/`FBIOPUT_VSCREENINFO` esperando al
panel DSI ft8165, mmap, pintar 720x1560 píxeles con
write_volatile uno a uno, o el commit MDSS esperando vsync.

El v10 ataca la pantalla paso a paso, sin poder colgarse:

- Almacenamiento acotado primero para log/stage persistente en
  cache/SD antes de tocar pantalla; marker con errno exacto.
- Sonda de pantalla en hijo fork con timeout de 20 s: espera
  uevent sysfs fb0 (5 s), nodo con major:minor real de
  `/sys/class/graphics/fb0/dev`, open O_NONBLOCK, FBIOGET con
  errno, sin FBIOPUT si el modo ya tiene offset 0, mmap,
  wake/backlight y commit. Si un paso se cuelga, se mata al
  hijo, vibración larga y reintento; el último marker dice
  dónde.
- Vibraciones: 3 init, 1 montajes básicos, 2 log listo,
  4 nodo fb0 existe, 5 open+ioctl+mmap ok, 6 colores+commit
  ok, 2 sistema encontrado, 3 Launcher, larga error en el
  paso siguiente a la última cuenta.
- Colores con relleno rápido por filas, sin write_volatile
  píxel a píxel; console_banner y watchdog después de colores;
  montajes selinux/devpts/tmpfs con timeout en hijo fork.

Probado en seco: init aarch64 musl estático compilado
(sha256 `be5ead77edcf3bf3d44b67992448b0bb0fbd604e8cf94b8804b67140ee468e92`),
instalador con sintaxis verificada, zip v10 integridad OK
(17951010 bytes, sha256
`6c7c0a968f97e206f210de2aaf7d64ba879b5c4cf62ba7c66364b084df5e55a2`).
Sin probar en hardware.

## El v10 pintó colores y error propio, y v11 (2026-12-18)

Raúl flasheó el v10: vibró mucho, mostró colores y pintó la
pantalla de error propia del init: excepción no capturada
`ClassCastException: Landroid/app/Application; no es
Lcom/android/launcher2/LauncherApplication;` en
`Launcher.onCreate`. Es decir: pantalla, init, sistema y
Launcher arrancan en el M11; falla solo instanciar la
Application. Causa: la ruta de dispositivo instanciaba la
subclase del manifiesto pero no registraba el runtime del
paquete en la VM ni `set_application_handle`, así que
`getApplication()` creaba una `android.app.Application`
genérica y el cast de `Launcher.onCreate` moría. En host
(`apk-run`) sí se registraba, por eso allí dibuja.

El v11 iguala la ruta de dispositivo con host: registra el
runtime completo de cada paquete (Application del manifiesto,
actividades, servicios, DEX y recursos) para Launcher y resto
de apps, `set_application_handle` antes de
`Application.onCreate` y `push_root_activity` del Launcher.

Verificado en host: `apk-run launcher2.apk` instancia
`Lcom/android/launcher2/LauncherApplication;`,
`Application.onCreate` ok, Launcher dibuja escritorio Froyo
320×480. Tests vm/apk/galaxy-m11-init en verde; workspace solo
falla el flaky conocido `executor_restart_service` de init en
paralelo. Init aarch64 musl estático compilado (sha256
`1fe5baf3ffbd1d57c3fdd950f2b5a64c1cc419ca3f86e9b48607f5645a6f91c5`),
zip v11 integridad OK (17956936 bytes, sha256
`d16f1c87310ca7236ca9fd18e7467bd6b022ccf355907f597554f50d76508aa7`).
Sin probar en hardware todavía.

## v12 aceleración (2026-12-18)

El v11 arrancó en hardware (escritorio Froyo real) pero a ~2 fps.
Causa medida en código: `blit` hacía bilineal en float con
`put_pixel()` sobre los 720×1560 píxeles (1,12 M, bandas negras
incluidas) en cada frame, escribiendo uno a uno en memoria
write-combining del MDSS, y el bucle repintaba aunque el frame
fuera idéntico. Bench en host x86 del mismo algoritmo:
38,8 ms/frame viejo frente a 7,7 ms/frame nuevo (5×); en el
Cortex-A53 con WC la ganancia esperada es mayor, pero el fps
real en el M11 queda por medir con el contador del log.

v12: blit solo viewport 720×1080, bilineal en punto fijo con
mapa X precalculado, escritura u32 directa por filas, bandas
negras una vez, dirty-rect entre frames (reloj/icono = blit
pequeño), frames idénticos no se presentan, bucle a 16 ms y
log `fps v12:` cada 5 s con presentados/s, saltados, render
medio y blit medio.

Aceleración GPU real (Adreno 506): investigada y no viable
desde este init. Los blobs EGL/GLES de vendor son bionic y
exigen linker Android + gralloc/HIDL; un binario musl estático
no puede cargarlos. Mesa freedreno exige DRM/msm
(`/dev/dri`), y el kernel Samsung expone MDSS fbdev + KGSL
(`/dev/kgsl-3d0`), no DRM. El init v12 incluye sonda que deja
en el log si abren kgsl/ion/dri y qué hay en vendor/egl, para
confirmarlo en el teléfono. Vía futura si se quiere GPU: motor
KGSL directo (ioctls + shaders Adreno) o arrancar el HAL de
Android, ambos proyectos grandes; el blit software optimizado
es la aceleración honesta de esta versión.

Zip v12 sha256
`387ea37a0aafb107387c6eff63a5581061e139233991f47dbad233d3fa40a8fe`.
Pasos: TWRP > Install > v12 > reiniciar > Power. Sin wipe cache.

## v13 pantalla completa y rendimiento (2026-12-18)

El v12 seguía lento en hardware y el escritorio 320×480 iba
escalado con bandas negras en el panel 720×1560. v13 renderiza
a resolución nativa 720×1560 con densidad 2.0 (320 dpi, lógico
360×780 dp): Launcher Froyo, barra blanca (25 dp = 50 px) y
hotseat a pantalla completa, sin bandas ni escalado, tacto 1:1.
Densidad coherente en inflación dp/sp, texto, iconos 48 dp,
DisplayMetrics/Configuration y drawables por bucket. Host por
defecto sigue 320×480 @1.0; apk-run gana `--size/--density`.

Cuello real: render completo cada 16 ms aunque nada cambiara,
más decodificar wallpaper e iconos de estado en cada frame.
v13: `render_gui_if_needed` con huella del árbol+SystemUI+
minuto (quieto = sin render), caché de wallpaper e iconos de
barra, blit nativo memcpy por filas del dirty-rect, commit solo
si cambió, log `fps v13:` cada 5 s. Bench host release con
Launcher real: render 720×1560 252,9 → 25,9 ms/frame; loop
quieto 0,21 ms/vuelta con 0 dibujados de 1000. Captura host
720×1560 verificada visualmente; tests workspace en verde salvo
flaky conocido de init en paralelo (26/26 en serie).

Zip v13 (17970470 bytes) sha256
`efc41e1b03c8c49149972286230d5a9db0cb55bd0b1e450a3a0c7c2ce9628927`.
Init aarch64 musl estático sha256
`5e658378b07eb4e92d2941fef0cd9bcf102493afd035d3ba53bb5f20a4bf1058`.
Pasos: TWRP > Install > v13 > reiniciar > Power. Sin wipe cache.
Sin probar en hardware: falta línea `fps v13` del log de Raúl.

## v14 fluido, táctil preciso, sin colores (2026-12-18)

El v13 quedó confirmado en hardware por Raúl: escritorio a
pantalla completa 720×1560. Para el v14 pidió fluidez, táctil
preciso y eliminar el test de colores.

Arranque directo: fuera el patrón rojo/verde/azul/blanco, los
colores sólidos antes del Launcher, la sonda de pantalla en
hijo fork, la sonda GPU en el arranque y todas las vibraciones
y el LED de diagnóstico. Logo Samsung → escritorio Froyo. La
página de error solo aparece si algo falla (sin sistema, sin
framebuffer o excepción al arrancar), y el diagnóstico pesado
(dmesg) solo se vuelca en ese caso.

Fluidez:

- El bucle ya no duerme con un sleep fijo de 16 ms: duerme en
  `poll()` sobre los evdev del táctil, así el dedo despierta el
  bucle al instante y un toque no espera al siguiente frame.
  Tras presentar un frame se acota el ritmo a ~16 ms (60 fps)
  sin bloquear la entrada; quieto, poll largo y coste ~0.
- Log sin fsync en el camino caliente: antes cada clic hacía
  fsync a flash en hasta 4 archivos y releía `/proc/mounts` 4
  veces. Ahora los clics/scroll solo van a stdout/kmsg, el log
  normal añade sin fsync (montajes cacheados en una máscara) y
  solo los errores hacen fsync.
- Commit MDSS sin FBIOPAN redundante por frame (queda de
  reserva si el commit falla); blit de frame completo en un
  solo memcpy cuando el stride es el ancho exacto; dirty-rect
  con primer/último píxel distinto por fila.
- `opt-level = 3` para `galaxy-m11-init`, `asteroid-vm` y
  `asteroid-apk` en release (antes el perfil global era
  `opt-level = "z"`, pensado para tamaño, y el render pagaba
  el precio en el Cortex-A53).

Táctil:

- Coordenadas del paquete SYN completo: antes el down se
  publicaba al llegar el TRACKING_ID, antes que la posición del
  mismo paquete, así que el clic caía en la coordenada anterior
  del dedo. Ahora down/up/move se publican al cerrar el
  paquete, con la posición final.
- Mapeo con min/max reales del panel y redondeo: en el M11
  (0..719 / 0..1559 sobre 720×1560) es identidad exacta 1:1,
  con acotado a los bordes. Tests unitarios del mapeo y del
  dirty-rect en el crate.
- Multitouch por slots (ABS_MT_SLOT/TRACKING_ID): el segundo
  dedo ya no corrompe la posición del primero; si el principal
  se levanta y otro sigue, se promueve sin clic ni salto.
- Scroll por arrastre: pasar el umbral de 12 dp convierte el
  toque en scroll incremental de la lista/vista bajo el dedo
  (`scroll_at`), con inercia al soltar según la velocidad de
  los últimos 100 ms. La cortina sigue saliendo al arrastrar
  desde la barra de estado. Clic al soltar en el punto de
  suelta, no en el de bajada.
- Solo se sondean los evdev que de verdad son táctil o teclas
  (EVIOCGBIT), no los 16 `event*`. KEY_HOME va a inicio y
  KEY_MENU abre el menú de opciones (antes inicio se ignoraba
  y menú no existía).

Verificado en host: tests del crate en verde (mapeo 1:1 y
dirty-rect), init aarch64 musl estático compilado (6108696
bytes, sha256
`72054f3eceb78de2b31e24dd8fe972e4b58d7d766a949853fa0192cf9f8becf0`).
Zip v14 (18621590 bytes, integridad `unzip -t` OK, único
cambio frente al v13: `system/android2rust-init`) sha256
`4f242cc3d78bdff57908d58bb3d8895b0572c7baa1508655aca6f45935a9bcc1`.
Pasos: TWRP > Install > v14 > reiniciar > Power. Sin wipe
cache. Esperado: sin colores ni vibraciones, escritorio
directo; en el log, línea `fps v14:` cada 5 s con presentados,
eventos táctiles y tiempos medios de render/blit/commit.
Sin probar en hardware todavía: falta esa línea del log de
Raúl y su sensación de scroll/clic.

## v15 barra de navegación (2026-12-18)

Raúl pidió barra de navegación blanca inferior con botones
negros atrás/inicio/recientes estilo la foto de su M11: flecha
curva, casa y rectángulos solapados.

Dónde vive: componente SystemUI de la VM, no un APK de sistema.
El port no tiene proceso SystemUI ni infraestructura de APKs de
sistema (sin PackageManager de sistema, sin ventana de sistema
separada), así que un APK no encaja; la barra vive junto a la de
estado y la cortina en `crates/vm/src/gui.rs`
(`draw_nav_bar`/`nav_hit`/`draw_recents`) y la activa el init
con `vm.set_nav_bar(true)`. Iconos dibujados por código propio
(trazos), sin assets de Samsung copiados.

Comportamiento:

- Blanca, 48dp (96px en el M11), tres zonas iguales:
  atrás izquierda, inicio centro, recientes derecha.
- No tapa la app: el contenido se maqueta encima de la barra
  (reserva su altura, como la barra de estado arriba). Menú de
  opciones, teclado y diálogos también quedan encima; el toast
  sube. Un arrastre que empieza en la barra no hace scroll.
- Atrás = `press_back` (cierra recientes/diálogo/menú/teclado o
  la actividad, en la raíz no hace nada). Inicio = `press_home`
  (vuelta al Launcher). Funcionan también sobre diálogo, menú,
  teclado, cortina y panel de recientes: la barra manda.
- Recientes abre un panel sobre la barra con las actividades
  que el usuario abrió de verdad (icono y nombre reales del
  paquete, la de primer plano marcada); tocar una vuelve a
  ella: si sigue en la pila se desapila hasta ella, si inicio/
  atrás ya la destruyó se relanza por la vía normal de
  startActivity. Límite honesto: el port tiene una sola pila de
  actividades, no tareas retenidas como Android moderno; una
  app relanzada desde recientes arranca de cero, no restaura su
  estado anterior. Sin apps abiertas, el panel dice «Sin apps
  recientes». Atrás o tocar fuera cierra el panel.
- En host, `apk-run --nav` activa la barra y `--recents` abre el
  panel, para capturas sin teléfono.

Verificado en host 720×1560 densidad 2 con el Launcher Froyo
real y apps reales del zip (Calculator/Music/Settings/Browser):
capturas `galaxy-m11-v15-barra-navegacion-720x1560.png` y
`galaxy-m11-v15-recientes-720x1560.png` revisadas visualmente
(hotseat encima de la barra, iconos negros sobre blanco, panel
de recientes con Calculator). Secuencia por clics en las
coordenadas de la barra: abrir Calculator → inicio (vuelta al
Launcher) → recientes (1 app) → tocar Calculator (relanzada) →
atrás (cerrada, vuelta al Launcher). Tests: gui 34/34 (nuevo
test de barra: geometría, contenido reservado, píxeles y
clics), galaxy-m11-init 2/2. Init aarch64 musl estático
compilado (6123856 bytes, sha256
`74f3a46d503a35666660643e8f4d8e981a6a60b79a73bcdced10a9d155d66158`).
Zip v15 (18631304 bytes, integridad `unzip -t` OK; frente al
v14 solo cambian `system/android2rust-init` y el instalador,
que ahora se anuncia y marca v15) sha256
`ada8a29f4df607dcaf25c9d08195651b406286921fbd459a7d89498e9951c2a6`.
Pasos: TWRP > Install > v15 > reiniciar > Power. Sin wipe
cache. Esperado: escritorio directo con barra blanca abajo; en
el log, línea `fps v15:` cada 5 s. Sin probar en hardware
todavía: falta que Raúl la toque en el M11.

## v16 flecha atrás sin círculo (2026-12-18)

Raúl pidió quitar el círculo de la flecha hacia atrás de la
barra de navegación blanca: ahora es una flecha recta negra
apuntando a la izquierda, sin arco. Solo cambia ese dibujo en
`draw_nav_bar` (crates/vm/src/gui.rs); resto igual que v15.
Captura host 720x1560 del Launcher Froyo real con `--nav`:
`galaxy-m11-v16-barra-navegacion-720x1560.png`, recorte de la
barra revisado visualmente (flecha recta, casa y recientes
negros sobre blanco). Init aarch64 musl estático recompilado.
Zip v16 (18645926 bytes, integridad `unzip -t` OK; frente al
v15 solo cambian `system/android2rust-init` y el instalador,
que ahora se anuncia y marca v16) sha256
`279b82272a66608403430bc1547b7357f92dfa54935cd367f4924e2f3b7521dc`.
Pasos: TWRP > Install > v16 > reiniciar > Power. Sin wipe
cache. Sin probar en hardware todavía.

## v17 apps correctas desde all-apps + barra fiable (2026-12-18)

Raúl probó v16 en el M11: en el Launcher tocaba cualquier app
y solo abría el navegador; la flecha atrás no iba atrás y el
botón casa no hacía nada.

Causa raíz (reproducida en host 720x1560, sin tacto): no era el
mapeo táctil. El constructor nativo
`ComponentName(String,String)` nunca guardaba `mPackage`/
`mClass`: en el dispatch de framework el brazo genérico
`("<init>", _)` aparece antes que el brazo específico de
ComponentName y lo sombreaba, dejándolo muerto. Todo intent del
Launcher llegaba sin componente (MAIN/LAUNCHER implícito) y la
resolución elegía el primer paquete con launcher por orden
alfabético: `com.android.browser`. Por eso siempre el navegador,
tocaras lo que tocaras. Arreglo: el brazo genérico de `<init>`
ahora guarda los campos de `(String,String)` según la clase
(ComponentName: mPackage/mClass; Account: name/type).

Barra de navegación: en host atrás/casa/recientes ya funcionaban
con clics exactos en la barra. En el init, un toque que empieza
en la barra ahora hace clic donde cayó el dedo, no donde se
levanta (la deriva al soltar o una posición obsoleta del driver
al liberar no mueve el toque fuera de la barra), y cada clic se
registra en el log persistente con coordenadas de bajada, subida
y destino, para diagnosticar en hardware si algo sigue fallando.

Verificado en host 720x1560 densidad 2 con `--nav` y clics
reales: cajón -> Calculator (fila 1) abre Calculator, no Browser;
atrás en barra cierra Calculator y vuelve; cajón -> Music abre
Music; casa en barra vuelve al Launcher; recientes muestra 2
apps. Captura `galaxy-m11-v17-calculator-720x1560.png` revisada
visualmente. Tests asteroid-vm: todos pasan (gui 34/34 incluido).
Init aarch64 musl estático compilado (6125112 bytes, sha256
`b061cb7827ef27ac2fe1524236a1445534f8dcc5a3129c9a6f50a66af4b7578c`).
Zip v17 (18647640 bytes, integridad `unzip -t` OK; frente al
v16 solo cambian `system/android2rust-init` y el instalador,
que ahora se anuncia y marca v17) sha256
`1cb239e389babc2d8207a0d849d37001a5f563e33f6d5ac0a8ced000091aeb5b`.
Pasos: TWRP > Install > v17 > reiniciar > Power. Sin wipe
cache. Sin probar en hardware todavía: falta que Raúl la toque
en el M11 (abrir Calculator/Music desde el cajón, atrás y casa
desde la barra).

## v18 sin content view tras Music + bootanimation Froyo (2026-12-18)

Raúl probó v17 en el M11 y salió la pantalla de error
«Launcher arrancó pero no hay content view». Reproducido en host
720x1560: abrir Music y pulsar atrás. MusicBrowserActivity es un
trampolín: arranca ArtistAlbumBrowserActivity y se cierra a sí
misma con finish() mientras la otra ya está encima. Nuestro
finish() solo marcaba finishing y dejaba el registro muerto en
la pila; atrás caía en esa actividad sin setContentView y el
render devolvía NoContent para siempre. Arreglo: finish() en
actividad no-raíz y no-cima la destruye y la saca de la pila,
como Android real; y si el primer plano queda sin content view,
el render descarta la actividad muerta y restaura la anterior
en vez de error eterno. El init además pone el intent
MAIN/LAUNCHER con componente en la raíz, igual que apk-run.

Bootanimation original Android 2.2 pedida por Raúl: mask+shine
sin modificar de framework-res.apk de la imagen oficial
android-2.2_r03 (FRF91), Apache 2.0, NOTICE y sha256 en
crates/galaxy-m11-init/assets/. Hilo propio con su fd del fb
mientras boot() arranca el Launcher: logo 512x128 centrado sobre
negro en 720x1560, barrido shine 1,6 s a ~30 fps, parada con
join en cuanto el Launcher está listo, sin duración mínima.

Verificado en host 720x1560 densidad 2 con barra: cajón ->
Music -> atrás vuelve al Launcher (antes sin content view),
cajón de nuevo operativo, casa vuelve. Tests asteroid-vm en
verde. Init aarch64 musl estático 6140904 bytes sha256
8d468341e72335d4f5316e980f4d9160349d3fbef9c11af87a3ed17e16b0ead3.
Zip v18 18659230 bytes, unzip -t OK, sha256
f268b9516339d0abbf557ccdb91da1aa3077f5eb347036690964a7e99747a101.
Pasos: TWRP > Install > v18 > reiniciar > Power. Sin wipe
cache. Sin probar en hardware todavía.

## v19 Android Market 2 instalado (2026-12-19)

Raúl autorizó descargar market.apk de su repo
Android-Market-2-Engine e instalarlo. Market 2
(com.rdr.holo.market2, 1851011 bytes, sha256 ac55fc79...) entra
en el sistema: aparece en el cajón del Launcher Froyo con su
icono y abre su bienvenida en español (Classic/Modern/
Continuar) a 720x1560. Continuar entra en la pantalla
principal; hoy muestra error al cargar el catálogo porque la
descarga HTTPS de apps.txt aún no tiene TLS en el port
(declarado, sin fingir).

API añadida para que abra: Configuration copia/setTo/setLocale,
ScrollView.setFillViewport, ImageView.ScaleType y
TextView.BufferType, GradientDrawable+Orientation con color
sólido, TextView setMinWidth y familia, setText(0) limpia,
getString con %1$s posicional, vistas programáticas con nodo
detached antes de addView (setOrientation/setText previos ya
no se pierden) y, lo grande, valores estáticos codificados
del DEX (static_values): los R.string/R.id de APK modernos ya
no leen 0.

Zip v19 23963248 bytes, unzip -t OK, sha256
98e4ad0807aac6eb1844d37e8fbb346b6c7cc2203076a75b308a1326acdb805e.
Incluye market2.apk y esfileexplorer.apk en system/apps/.
Init aarch64 musl estático 6438496 bytes. Pasos: TWRP >
Install > v19 > reiniciar > Power. Sin wipe cache. Sin probar
en hardware todavía.

## v20 arreglo instalador bootpatch (2026-12-19)

El v19 falló en el M11 de Raúl (batería 75%): el zip no llevaba
`bootpatch` en la raíz y el instalador no lo detectó hasta
ejecutarlo (`/tmp/a2r/bootpatch: inaccessible or not found`).
Boot no tocado, sistema quedó en /cache/android2rust.

Arreglo: bootpatch aarch64 estático (5028144 bytes, el mismo del
v18) incluido en la raíz del zip y verificación temprana en el
instalador (existe, ejecutable y magic ELF) con error claro antes
de tocar el boot. Extracción simulando TWRP probada en local:
`unzip 'bootpatch'` + chmod 755 + magic OK; con el zip v19 la
nueva verificación caza la ausencia.

Zip v20 25248407 bytes, unzip -t OK, sha256
c38e0ff91e463430ad5d36dc7a7c85423b960c7526365f1134f101a3204e0ea3.
Pasos: TWRP > Install > v20 > reiniciar > Power. Sin wipe cache.
Sin probar en hardware todavía.

## v21 iconos/widgets en dispositivo + botón power (2026-12-19)

Raúl en hardware v20: sin iconos de apps en pantalla de inicio
ni en el cajón del Launcher, sin widgets y botón de apagado sin
bloquear pantalla.

Causa iconos/widgets (diferencia host/dispositivo): el init
compila asteroid-vm con default-features=false, sin SQLite
(no hay toolchain C aarch64-musl para la amalgamación de
rusqlite). El proveedor de favoritos devolvía cursor vacío SIN
columnas; el cargador de LauncherModel moría en
getColumnIndexOrThrow y no enlazaba ni workspace ni all-apps.
En host (con SQLite) todo se veía bien. Reproducido en host con
apk-run --no-default-features: escritorio vacío y cajón negro.

Arreglo: proveedor de favoritos en Rust puro para builds sin
SQLite, mismo esquema y misma siembra (widget Analog clock 2x2
+ accesos con icono real del APK), persistente en
data/launcher-favorites.txt, query/insert/update/delete reales
e iconos regenerados desde el APK al cargar. Verificado en la
ruta del dispositivo (sin SQLite, datos limpios, 720x1560
densidad 2, barra navegación): escritorio con widget e iconos,
cajón con 14 apps e iconos reales, segunda arranque persiste.

Botón power: KEY_POWER (116) vive en otro evdev (gpio-keys/
pmic) que el init ni abría. Ahora se abre, y power alterna:
encendido -> frame negro + backlight/panel apagados por sysfs;
apagado -> despierta a pantalla de bloqueo simple (hora/fecha,
toca para desbloquear, sin PIN fingido); bloqueo -> apagado.
Con pantalla apagada/bloqueada ningún toque llega a las apps y
no se renderiza; el reloj de bloqueo se repinta al minuto.

Init aarch64 musl estático 6486784 bytes, sha256
e394cb55238cc8cfda898e537ca01d3d6ffb1ac6f282dfb9db319fdeb58fcf27
(enlace con rust-lld). Zip v21 25271759 bytes, unzip -t OK,
sha256 20a4e80cfd70145ddcd35f8e298bb61c872b85268b43b54def54b98f44f6f3ff.
Pasos: TWRP > Install > v21 > reiniciar > Power. Sin wipe
cache. Sin probar en hardware todavía: falta el toque de Raúl
(iconos, widget, power bloquea/despierta).

## v22 apertura inmediata + multitarea (2026-12-19)

Raúl en hardware v21: todo se ve perfecto pero las apps tardan
mucho en abrir, se queda pillado segundos pensando.

Diagnóstico medido en host ruta dispositivo (release, sin
SQLite, 720x1560 densidad 2, barra navegación, A2_PROFILE):
boot Launcher+15 apps 9,6 s en el script apk-run; abrir ES
File Explorer: launch total 1154 ms (Application 191 ms,
onCreate 942 ms) + renders de 325 ms. Causas: resolución de
métodos sin caché caminando superclases con escaneo lineal por
invoke, rasterizado de glifos sin caché en cada frame,
re-render del árbol hasta 3 veces por frame y Home destruyendo
las actividades (reabrir = onCreate entero otra vez).

Arreglo:
- Caché de métodos resueltos (clase,nombre,firma), invalidada
  al cargar DEX; env A2_LOG/A2_TRACE/A2_PROFILE leídos una vez;
  framework_log acotado.
- Caché de cobertura de texto y de medida por texto/tamaño/peso.
- Re-render solo si el fingerprint del árbol cambió tras
  onLayout/onDraw personalizados.
- Multitarea: Home aparca las actividades vivas
  (onPause/onStop, sin onDestroy); reabrir restaura sin
  onCreate (onRestart/onStart/onResume). Atrás sigue cerrando.
- Precarga en reposo: con el escritorio quieto el init crea la
  Application de una app por vuelta, nunca antes del primer
  frame ni con el dedo en pantalla.

Medido después, misma ruta: ES launch total 654 ms
(onCreate 574 ms), render ES 298 ms, renders Launcher ~65 ms;
reapertura de ES tras Home restaurada de multitarea sin
onCreate (captura galaxy-m11-v22-es-restaurada-720x1560.png).
Primera apertura en frío sigue costando el onCreate real de la
app; la precarga lo adelanta al reposo. Tests: asteroid-vm lib
4/4 y gui 38/38 en debug sin SQLite. Zip v22: ver abajo.

## v23 bootanimation de Raúl + scroll en Ajustes + TLS (2026-12-19)

Raúl pasó su bootanimation de Blender: 60 PNG
(`transparent/0001..0060.png`, 1867x305, logo «asteroid» con
barrido de brillo, fondo transparente) y pidió ponerla en
bucle al arrancar. También: en el M11 no podía deslizar
hacia arriba en Ajustes.

Scroll, causa reproducida en host 720x1560: Ajustes
(PreferenceActivity) es un ScrollView con la lista dentro.
El layout medía el hijo recortado a la altura de la
pantalla (child_size WRAP_CONTENT), así que
content_height == viewport y el desplazamiento máximo
era 0 (`ScrollView scroll 0 -> 0 (max 0)`). Arreglo en
gui.rs: ScrollView mide su hijo con altura no especificada
(contenido completo, como Android), HorizontalScrollView
igual en ancho (content_width nuevo), la gravedad ya no
pisa el offset de scroll, y scroll_at elige el contenedor
desplazable más profundo que aún puede moverse (un hijo al
final de su recorrido no se traga el arrastre). Verificado:
Settings scroll 0 -> 400 (max 571), captura
asteroid-rust-settings-v23-scroll-720x1560.png con
Accessibility/Dock/Date & time visibles; test nuevo
scrollview_content_taller_than_viewport_can_scroll; gui
39/39 y asteroid-apk en verde.

Bootanimation: fotogramas reescalados a 648x106 y
cuantizados a paleta 256 colores con alfa (430 KB total)
en crates/galaxy-m11-init/assets/bootanimation/, embebidos
en el init, bucle a 30 fps centrado sobre fondo blanco
(el logo es oscuro) mientras el Launcher arranca; para
sin duración mínima al estar listo el escritorio.
Sustituye a la Froyo mask+shine de v18. Vista previa:
galaxy-m11-v23-bootanimation-720x1560.png. Los PNG son
binarios: no suben por el conector, viven en el clon
local y embebidos en el init del zip.

TLS en el init: feature tls de asteroid-vm activada
(rustls + raíces Mozilla) compilando ring con clang
--target=aarch64-linux-musl (no hay aarch64-linux-musl-gcc
en la máquina). HTTPS real en el móvil para que Market 2
cargue catálogo e iconos en red directa; sin probar en
hardware todavía.

Init aarch64 musl estático 8246744 bytes, sha256
89edad95ca5ade2d4b58503c79c19beb2b9586b5b659d16ce3041eca04f18c69.
Zip v23 26271586 bytes, unzip -t OK, sha256
119c94f71162c8ffcd03764d063b601a1f5189a50611069aecf96e2210276871,
con bootpatch, Market 2 y ES verificados en el listado e
init dentro del zip con el mismo sha256. Pasos: TWRP >
Install > v23 > reiniciar > Power. Sin wipe cache, móvil
cargando. Sin probar en hardware: falta el toque de Raúl
(bootanimation, scroll en Ajustes, iconos de Market 2).

## v24 Market 2 estable + batería real (2026-12-19)

Raúl: en el M11 Market 2 no se mostraba como debía y se cerraba;
pidió batería real (carga y porcentaje) en el icono de la barra
sin cambiar nada gráfico.

Causas reproducidas en host ruta dispositivo (sin SQLite, TLS,
720x1560 densidad 2, barra navegación, datos persistentes):
- AsyncTask ejecutaba síncrono dentro del clic: catálogo + 30
  descargas de iconos congelaban la UI segundos (parecía cierre).
  Ahora execute() encola y poll_system_services corre una tarea
  por frame: pinta y el tacto entra entre tareas; errores de
  doInBackground/onPostExecute se registran, no matan la app.
- Al deslizar, las filas se repintaban sobre barra de estado y
  título: fondos sin recortar al viewport y, tras el onDraw de
  la cabecera curva, los hermanos se redibujaban con clip de
  pantalla completa y sin offset de scroll. Fondos/bordes ahora
  recortados; redibujo de hermanos con clip y offset de
  ancestros (draw_subtree_at_path); la vista personalizada se
  compone en su posición desplazada. Captura
  asteroid-rust-market2-v24-scroll-720x1560.png: lista deslizada
  700px, cabecera fija, nada sobre las barras. En el sandbox los
  iconos siguen en blanco (CA interceptora rechazada por la app);
  en red directa deben cargar.

Batería real: el init lee /sys/class/power_supply cada 2 s
(entrada type=Battery o `battery`, capacity 0..100, status
Charging; Full solo con online=1) y alimenta el estado de la
barra. Iconos Froyo originales sin tocar: porcentaje mapeado a
stat_sys_battery_0/10/20/40/60/80/100, animación
stat_sys_battery_charge_anim0..5 cargando, y
stat_sys_battery_unknown si no hay lectura. Log
«batería real: N% cargando» al cambiar. Test
bateria_real_desde_power_supply.

## v25 estabilidad: multitarea acotada (2026-12-19)

Raúl: v24 muy inestable en el M11 — cajón con el reloj que no
se quita, todo bugueado, Market 2 dejaba el teléfono pillado.
Sospecha suya: la multitarea. Reproducido en host ruta
dispositivo (sin SQLite, TLS, 720x1560 densidad 2, barra nav):

- Cajón: Workspace GONE pero `dispatch_custom_on_draw`/
  `dispatch_custom_layout` entraban en subárboles no visibles y
  pintaban reloj e iconos del escritorio sobre el cajón.
  Ahora se poda todo subárbol visibility!=0 y vistas fuera de
  pantalla. Captura galaxy-m11-v25-cajon-720x1560.png limpia.
- Market 2 pillado: Socket crudo sin SO_TIMEOUT (TLS propio
  BouncyCastle bloqueaba la UI sin límite), connect hasta 10 s,
  AsyncTasks de iconos seguidos sin ritmo, y seguían corriendo
  tras Home mutando la app aparcada. Ahora: read/write timeout
  5 s por defecto en Socket, connect acotado a 5 s, HTTP read
  10 s, AsyncTask máx. uno por 100 ms, Home descarta la cola
  (15-22 tareas descartadas en la secuencia de prueba).
- Precarga en reposo eliminada del init: ejecutaba
  Application.onCreate de apps no abiertas en segundo plano.
  Estabilidad manda; reabrir puede tardar un poco más.
- Multitarea acotada: máx. 3 tareas aparcadas (la más vieja se
  destruye), Home entrega onNewIntent HOME + closeAllApps/
  showWorkspace al Launcher (el cajón ya cierra al volver) y
  limpia pressed/selected atascados.
- Watchdog con latido real: solo se alimenta si el bucle
  principal iteró hace <15 s; panic en clic/render se captura,
  se registra y se recupera al Launcher. Vueltas >2 s se
  registran en el log.

Secuencia repetida verificada en host: cajón -> Market 2 ->
Continuar -> scroll 500 -> Home -> cajón -> Market 2
(restaurada aparcada, scroll 500->1000) -> Home, sin
excepciones. Tests vm+apk sin SQLite con TLS: 169 pasan,
0 fallos. Sin probar en hardware: falta el toque de Raúl.

## v26 barras UI más anchas (2026-12-19)

Raúl pidió la UI bar más ancha y sus elementos en proporción,
sin romper nada. Barra de estado 25dp -> 35dp (70px en M11)
con iconos Froyo, reloj y ticker escalados x1.4; barra de
navegación 48dp -> 64dp (128px) con botones atrás/inicio/
recientes escalados en proporción. El contenido se ajusta
entre ambas barras, sin tapar. Capturas
galaxy-m11-v26-barras-antes/despues-720x1560.png.

## v27 rendimiento Launcher (2026-12-20)

Raúl autorizó descargar/compilar la nueva versión de GitHub
para crear la ROM M11 y testearla. Commits Codex 713f0cb
(GL10 EGL/OpenGL solo Ubuntu x86_64 gnu, cfg fuera del M11)
y bdb8751 (menos coste de dibujo/memoria Launcher, ventana
60 Hz), aplicados conservando binarios locales.

Medido host ruta M11 (sin SQLite, TLS, 720x1560 densidad 2,
16 apps): frame Launcher 47,21 ms (antes 470 ms), RAM
236 MB (antes 276 MB), reposo 0,181 ms/vuelta sin dibujar.
Capturas galaxy-m11-v27-inicio/cajon-720x1560.png, cajón
limpio sin reloj. Init aarch64 musl estático 8295584 bytes
sha256 b126f429... Zip v27 26 MB sha256 584d3e81...,
unzip -t OK, bootpatch/Market 2/init verificados dentro.
Sin probar en hardware: falta el toque de Raúl. Sin wipe cache.

## v28 Launcher Android 2.0 Éclair (2026-12-20)

Raúl: la v27 llevaba launcher de Android 2.3 y usábamos el
de 2.0. Revisado: el APK de la v27 era Launcher2 versión
2.2 (API 8, sha256 8d1ae3ac...), no 2.3, pero no era el
Éclair 2.0 que usa Ubuntu por defecto. Corregido: v28 lleva
Launcher.apk original de Android 2.0 Éclair del SDK oficial
android-2.0_r01-linux (system.img YAFFS2, app/Launcher.apk,
versión 2.0 API 5, sha256 265efe6c...819e, el mismo que
documenta PORTING.md para Ubuntu). El init busca ahora
apps/launcher.apk y lo registra como antes; favoritos sin
SQLite siembran la página central de las 3 de Éclair.
Verificado host ruta M11 (sin SQLite, TLS, 720x1560
densidad 2, barra nav, 15 apps): escritorio con tirador
Éclair y cajón abren sin excepciones. Capturas
galaxy-m11-v28-inicio/cajon-720x1560.png. Init aarch64 musl
estático sha256 b076eea6... Zip v28 27 MB sha256
0081a64d..., unzip -t OK, launcher.apk/Market 2/bootpatch/
init verificados dentro; el APK es binario y no sube por
el conector, vive en el zip y en el corpus local. Sin
probar en hardware: falta el toque de Raúl. Sin wipe cache.

## v29 instalador: launcher.apk (2026-12-20)

Raúl flasheó la v28 y TWRP dio «ERROR: sistema incompleto
en /cache/android2rust, boot NO tocado». Causa: el
update-binary seguía comprobando apps/launcher2.apk,
renombrado a launcher.apk en la v28; el sistema sí se
copió entero. Reproducido simulando TWRP (bwrap, /sdcard y
/cache falsos, boot sintético v2): mismo error, exit 1.
Arreglo en el instalador del repo (que además quedó
actualizado de v26 a la línea v27/v28/v29): comprueba
apps/launcher.apk, apps/market2.apk, android2rust-init y
manifest.json, y el error nombra el archivo que falta.
Zip v29 = v28 con solo update-binary y manifest 0.1.0-v29
cambiados; mismo init (b076eea6...), launcher Éclair
(265efe6c...819e) y bootpatch aarch64. Verificado
simulando TWRP de principio a fin (bootpatch compilado
x86_64 solo para la simulación, el del zip es aarch64):
copia boot, sistema completo, ramdisk stock con /init
sustituido y android2rust-version=v29, parche
skip_initramfs->want_initramfs en kernel/dtb/cmdline,
boot escrito y releído con sha256 coincidente, exit 0.
Zip v29 27 MB sha256 0741d48e..., unzip -t OK. Captura
galaxy-m11-v29-inicio-720x1560.png (mismo sistema Éclair
de la v28; solo cambia el instalador). Sin probar en
hardware: falta el toque de Raúl. Sin wipe cache.

## v30 arrastre del cajón + bootanimation negra (2026-12-20)

Raúl en el M11: no podía arrastrar el tirador del cajón de
aplicaciones con el dedo (de toque sí subía) y la
bootanimation tenía el fondo blanco, debe ser negro.
Causa del arrastre: el init nunca llamaba a
`vm.drag_drawer`, solo hacía `scroll_at`; el gesto del
tirador caía en scroll y el cajón solo respondía al clic.
Arreglo en el init: si el dedo empieza en el handle del
SlidingDrawer y se mueve, el cajón sigue al dedo
(`drag_drawer` en cada Move, también al volver cerca del
origen) y al soltar se asienta abierto o cerrado según
dónde quedó, sin clic ni inercia; power/cambio de dedo
principal asientan el cajón antes de soltar el gesto.
Bootanimation: fondo y composición alfa sobre negro, logo
«asteroid» de Raúl sin recolorear (se ve oscuro con el
brillo barriendo, como en la captura).

Verificado host ruta M11 (sin SQLite, TLS, 720x1560
densidad 2, barra nav, Launcher Éclair 2.0 real del zip
v29 + 15 apps): arrastre 360,1395 -> 1000 sin soltar deja
el cajón a mitad siguiendo el dedo
(galaxy-m11-v30-arrastre-cajon-720x1560.png), soltar en
500 abre el cajón entero
(galaxy-m11-v30-cajon-abierto-720x1560.png) y arrastrar
hacia abajo desde abierto lo cierra, sin excepciones.
Captura bootanimation
galaxy-m11-v30-bootanimation-720x1560.png (fotograma 31
sobre negro, esquinas 0,0,0). Init aarch64 musl estático
8297464 bytes sha256 aedfc352..., compilado con clang
--target=aarch64-linux-musl para ring. Zip v30 27 MB
sha256 f8881f89..., unzip -t OK, init dentro con el mismo
sha256, launcher.apk/Market 2/bootpatch verificados en el
listado, manifest 0.1.0-v30. Sin probar en hardware:
falta el dedo de Raúl. Sin wipe cache.

## v31: hilo principal no saturado (2026-12-20)

Raúl: al iniciar se ve todo pero no puede interactuar hasta
pasados 40 s; Market 2 / ES paralizan todo, hasta la
animación de carga de la batería. Causas medidas en host ruta
M11 (sin SQLite, TLS, 720x1560 densidad 2):

- Arranque: se parseaban las 15 apps (DEX + recursos + iconos)
  y se cargaban sus clases en el hilo principal antes del
  primer frame interactivo. Host: Launcher solo 0,94 s,
  con las 15 instaladas 7,5 s.
- Market 2: su fondo es un shape degradado 96x96 (una fila de
  color por fila) estirado a pantalla completa dos veces por
  frame, muestreado por píxel: árbol 180 ms/frame en host.
- ES: nunca reposaba (50/50 vueltas dibujando, 47 ms/vuelta
  en host). Su RecyclerView re-añadía filas en cada onLayout
  forzado global y re-pedía layout: bucle infinito.
- Handler: todos los mensajes vencidos corrían dentro de un
  render, sin presupuesto.

Arreglos: arranque interactivo (Launcher primero, metadatos
sin DEX para escritorio/cajón/favoritos, parseo completo en
hilo de fondo y registro de un runtime por vuelta sin dedo
encima); blit rápido para tiras/degradados de filas o
columnas uniformes; onLayout forzado solo por vista que lo
pidió, onMeasure solo si cambia el tamaño, y guard de
convergencia para addView durante el propio onLayout;
presupuesto de mensajes Handler de 6 ms por frame (mínimo
uno, el resto a la siguiente vuelta).

Medido después (host, misma ruta): Market árbol
180 -> 1,8 ms/frame, arranque de la app 5,4 -> 1,3 s; ES
reposo 47 -> 1,9 ms/vuelta (49/50 sin cambio). Secuencia
cajón -> ES -> Home limpia. Sin probar en hardware todavía.

## v32: commits de Claude (2026-12-20)

Descargados de GitHub `apk-open` 094cd19 (4 commits sobre v31:
apk-audit y clases Éclair, GC con reutilización, instalador de
paquetes Android 2.0 y rasterizado por barrido, hilos Java
reales Thread/AsyncTask) y aplicados conservando binarios
locales. Host ruta M11 (sin SQLite, TLS, 720x1560 densidad 2):
inicio y secuencia cajón -> ES -> Home sin excepciones,
captura galaxy-m11-v32-inicio-720x1560.png. Init aarch64 musl
estático 8449368 bytes sha256 00064a9a..., compilado con clang
--target=aarch64-linux-musl para ring. Zip v32 27 MB sha256
35c9c8b5..., unzip -t OK, init dentro con el mismo sha256,
launcher.apk/Market 2/bootpatch verificados, manifest
0.1.0-v32. Sin probar en hardware: falta el dedo de Raúl.
Sin wipe cache.

## v33: recursos gráficos de Claude (2026-12-20)

Descargado de GitHub `apk-open` 01caa49 (14:53 CET, formas
vectoriales, nine-patch compilados y drawables por código) y
aplicado conservando binarios locales; código idéntico al
remoto. Pasos completos documentados en
`docs/galaxy-m11-v33-pasos.md`. Host ruta M11 (sin SQLite, TLS,
720x1560 densidad 2): inicio y secuencia cajón -> ES -> Home
sin excepciones, captura galaxy-m11-v33-inicio-720x1560.png.
Init aarch64 musl estático 8489024 bytes sha256 52b3c9f7....
Zip v33 27456770 bytes sha256 a5ae5a52..., unzip -t OK, init
dentro con el mismo sha256, launcher.apk/Market 2/bootpatch
verificados, manifest 0.1.0-v33. Suite de tests en release sin
terminar de compilar, no dada por verde. Sin probar en
hardware: falta el dedo de Raúl. Sin wipe cache.

## v34: puente USB ASTEROID (2026-12-20)

El init monta un gadget USB CDC-ACM (puerto serie «ASTEROID») al
arrancar. Con el cable conectado a Ubuntu, `asteroid-ctl` detecta el
móvil y lo maneja: capturas, toques por la misma cola que el dedo,
teclas, texto, abrir apps midiendo sus tiempos de carga, tiempos de
fotograma, memoria, CPU, log y errores. También contesta si el
bucle principal se cuelga o el arranque falla. Detalle y órdenes
en `docs/asteroid-bridge.md`; regla udev en
`tools/galaxy-m11/99-asteroid-bridge.rules`. Se apaga creando
`/cache/android2rust/puente-off`.

Además van en v34 el botón Menú clásico (KEYCODE_MENU) y los
recientes con Inicio mantenido.

Sin probar en hardware: si el kernel no ofrece la función ACM,
`init.log` dice «puente usb no disponible» con la lista de UDC y el
sistema sigue sin puente. Compilar el init como en v33
(`RUSTFLAGS="-C linker=rust-lld" cargo build --release -p galaxy-m11-init --target aarch64-unknown-linux-musl`).

### Empaquetado v34

`tools/galaxy-m11/make-rom.sh VERSIÓN INIT BOOTPATCH SALIDA.zip launcher.apk market2.apk [apks…]`
monta el zip con la estructura de siempre y `manifest.json` con sha256.
El init ya compila sin los PNG de la bootanimation (`build.rs`: si no
están los 60, arranca en negro hasta el escritorio). La HTTPS (`tls`,
por defecto) necesita compilador C para aarch64 por `ring`; sin él,
`--no-default-features` compila el init solo con Rust, pero sin HTTPS
(Market 2 no descarga).

## v35: menú de apagado, ANR y red sin conexión (2026-12-20)

Diagnóstico con el puente USB en el M11 real (v34): Ubuntu ve el
gadget (`1d6b:0104`, el kernel de Samsung reescribe los textos a
«SAMSUNG_Android», así que asteroid-ctl y la regla udev reconocen
los ids). Abrir Market 2 dejó el bucle principal parado más de 90 s
quemando CPU; el watchdog del kernel dejó de alimentarse y reinició
el móvil (`sec_debug.reset_reason=0x4`): ese era el «se atasca el
teléfono entero». En el PC, con la misma build, Market 2 abre en
84 ms; el M11 no tiene red (nadie levanta Wi-Fi) y la resolución DNS
no tenía plazo y corría en el hilo de la interfaz.

- Red: sin ninguna ruta que no sea `lo`, las conexiones fallan al
  instante («sin red»); DNS en hilo propio con plazo de 3 s.
- ANR: si el bucle lleva 8 s parado, la VM para el código de la app
  y se vuelve al Launcher (log «ANR: …»), en vez de reiniciar.
- `asteroid-ctl sample [ms]`: qué métodos Java ejecuta el hilo de la
  interfaz, contestado desde el hilo del puente (funciona colgado);
  también se adjunta a cada «hilo principal sin responder».
- Menú de apagado de Android 2 («Opciones del teléfono»): Power
  mantenido 0,7 s → Apagar / Reiniciar / Reiniciar en modo recovery.
  Power corto sigue bloqueando. `asteroid-ctl reboot recovery`
  reinicia en TWRP desde el PC.

Pendiente medido: con el móvil cargando, el icono animado de batería
repinta la pantalla entera cada segundo (40 ms por frame en el M11).

## v36: táctil desde el primer segundo (2026-12-20)

Medido con el puente en la v35: el bucle del sistema daba ~67
vueltas por segundo desde el primer frame, pero el log decía «0
eventos táctiles» en todas las ventanas de 5 s: el kernel no
entregaba toques. El táctil FocalTech (FT8165, integrado en el
panel) pide su firmware al arrancar; en Android lo sirve ueventd y
aquí nadie contestaba, así que el kernel esperaba su plazo (60 s)
antes de usar el firmware interno. El init arranca ahora un
cargador de firmware: sirve el archivo si está en
`/cache/android2rust/firmware/` (u otras rutas conocidas) y si no
contesta «no hay» al instante; además baja el plazo del kernel a
2 s. Cada petición queda en el log («firmware …»).
`asteroid-ctl dmesg` y `asteroid-ctl cat RUTA` leen el log del
kernel y `/proc`/`/sys` desde el PC para confirmarlo.

## v37: multitarea real en el móvil (2026-12-20)

Confirmado en la v36 con el puente: el táctil pedía
`focaltech_ts_fw_QC-INX.bin`, el init contestó en 0 ms y el driver
cargó su firmware interno en 0,2 s (antes, 60 s); toques desde el
primer frame. Market 2 abre en 0,44 s. Pero al pulsar Continuar el
sistema se quedaba 8 s parado hasta el ANR: el init del móvil nunca
llamaba a `vm.enable_threads()` (los hilos reales llegaron en
094cd19 y solo se activaron en `apk-run`), así que
`doInBackground` corría dentro del bucle de la interfaz. Ahora
Thread/AsyncTask van en hilos del sistema también en el M11, y el
tiempo libre del bucle (hasta 12 ms por vuelta) es para ellos.

## v39: Navegador y Cámara de Android 4.0 (AOSP) (2026-12-20)

- Se instalan el **Navegador** y la **Cámara** de Android 4.0.2 (AOSP,
  Apache 2.0) en lugar de los de Android 2.0 (mismo paquete). Las APK de la
  imagen del SDK vienen odexadas; se desodexaron con baksmali/smali contra
  el framework de ICS.
- Framework nuevo o completado para que arranquen: `ListPopupWindow`,
  `android.widget.Filter`, `android.webkit.URLUtil`, `WebSettings`
  completo (los `setX` se guardan y `getX` los devuelven), métodos extra
  de `WebView`, `AbsoluteLayout.LayoutParams`, `R$styleable` interno,
  `Handler.removeMessages(what, obj)`/`hasMessages` precisos, listeners de
  `Animator` (reciben inicio y fin), `StringBuffer.replace`.
- Expresiones regulares: el motor de la VM ahora tiene **grupos de captura**
  (`Matcher.group(n)`, `start(n)`, `end(n)`, `groupCount()`), con la misma
  prioridad que Java (cuantificadores perezosos incluidos).
- **Cámara**: en el M11 la app muestra el diálogo real de Android "Cannot
  connect to camera". El sensor (Qualcomm `msm_camera`) solo funciona con el
  demonio y las librerías propietarias del fabricante que van en la partición
  `super`; sin ellas el kernel no sondea los sensores. No hay cámara falsa.
- **Navegador**: abre con su barra de URL; el M11 aún no tiene Wi-Fi ni TLS
  en este sistema, así que no carga páginas todavía.

## v38: pantalla de bloqueo de Android 2.2 y multitarea (2026-12-20)

> La v53 sustituye esta pantalla de bloqueo por una con el aspecto de
> Android 17 (ver `galaxy-m11-v53-pasos.md`). La v54 la devuelve, con Material
> Design y como app de Android 17 (ver `galaxy-m11-v54-pasos.md`).

- Pantalla de bloqueo real de Froyo como componente de la VM
  (`gui/keyguard.rs`), con las imágenes originales de framework-res
  hdpi (`assets/lockscreen`, AOSP android-2.2_r1, Apache 2.0):
  fondo de pantalla con velo, «(Sin cobertura)», reloj grande, fecha
  («domingo 20 de diciembre»), «Cargando (N%)»/«Cargado», y el
  `SlidingTab`: la pestaña verde desbloquea al pasar 2/3 del ancho,
  la del altavoz alterna el modo silencio (AudioManager pasa a
  VIBRATE/NORMAL). Power mantenido saca el menú de apagado encima.
  En el PC: `asteroid-ctl power` bloquea; `swipe` mueve las pestañas.
- Multitarea medida en el M11 (v37): abrir una app desde otra apilaba
  una segunda instancia y Market/Calculadora fallaban; `launch` pasa
  ahora por Inicio como una persona. Al echar una app aparcada por el
  límite de 3 se perdían sus recursos y el siguiente arranque en frío
  no tenía layouts: vuelven al runtime del paquete. En el PC, 12
  cambios seguidos sin errores; reabrir una app viva, 31-76 ms.
- `AudioManager.getRingerMode` devolvía SILENT (0) por defecto; ahora
  NORMAL (2), como un teléfono recién encendido.

## v40 · Iconos ICS e inventario de cámara (2026-12-20)

**Estado real del M11 durante el diagnóstico**. El manifiesto de
`/cache/android2rust` y la línea `loop v38` confirman v38. El ZIP de v39
ya contenía las apps de ICS, aunque su instalador escribía v38 en el
ramdisk y en el registro final. Ninguna prueba de v40 se ha hecho en
TWRP ni en el teléfono.

- V40 conserva el Launcher de Éclair. Instala los mismos APK de Android
  4.0.2 de v39 como `browser.apk` y `camera.apk`. Usa los iconos xhdpi del
  APK a densidad 2. En Ubuntu a 720×1560 se compararon los píxeles opacos
  del cajón con los PNG originales. Coincidieron 5500/5500 del navegador y
  5633/5633 de la cámara. Browser muestra la URL. WebView aún no dibuja el
  contenido web y el hilo DataController registró `NoSuchElementException`.
- Se unificó el nombre de versión del instalador. La copia del sistema
  prepara los archivos en el mismo volumen antes de sustituirlos, lo que
  requiere espacio libre para otra copia del paquete descomprimido.
  Conserva `data`, `storage`, firmware y APK adicionales. Se comprobó esa
  fase en carpetas temporales para instalación limpia, actualización desde
  v38 y v39, reinstalación y carga incompleta. La fase de boot quedó fuera.
- Por USB en v38, sysfs identificó `super` en `mmcblk0p72`, 8593408 sectores
  de 512 bytes. Faltaba el nodo en /dev. El kernel expone device-mapper,
  ext4, hwbinder, `msm-config` y `msm_sensor_init`. Estos datos no prueban
  que se pueda capturar una imagen.
- En v40, [el puente](asteroid-bridge.md) admite `asteroid-ctl --target usb mountsuper`.
  La próxima prueba en hardware consiste en identificar la biblioteca de
  cámara, el proveedor y sus ABI. Después quedará integrar el servicio con
  la VM y verificar la vista previa y la captura. `Camera.open()` aún falla.

La [lista de /e/OS](https://community.e.foundation/t/device-support-project-treble/19645/)
apunta a ARM con Binder de 64 bits. Una [variante comunitaria de vendor](https://github.com/ifoodplayer/android_device_samsung_m11q/releases)
mezcla firmware del M115F y del A207F. No se incluyeron sus binarios.
La referencia para conectar la app al controlador es la
[arquitectura de cámara de AOSP](https://source.android.com/docs/core/camera).

## v41 · Sonda de cámara automática (2026-12-20)

- Al arrancar, un hilo de fondo (5 s, sin competir con el escritorio)
  ejecuta el inventario de solo lectura de `super` y guarda el
  informe en `/cache/android2rust/camera-probe.txt`: nodos
  binder/hwbinder/vndbinder/ion/video/media, HAL de cámara y versión
  VINTF, proveedor y ABI. No se ejecutan binarios del fabricante.
- `Camera.open()` aún falla: no hay frame real todavía. La v41 deja
  el inventario en hardware para decidir la mini-capa vendor.
- Pasos completos en `docs/galaxy-m11-v41-pasos.md`.
