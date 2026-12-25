# Galaxy M11 v49 — sistema completo en el almacenamiento interno

Fecha: 2026-12-22. La v48 repartía el sistema entre cache y `/sdcard`
porque el init no veía la v47. `/sdcard` es `/data/media/0` y Android lo
cifra por carpetas (FBE): es la causa probable, sin confirmar con un log.
La v49 usa `/data/android2rust`, una carpeta nueva en la raíz de userdata,
que no hereda ese cifrado.

## Qué cambia

- **Todo el sistema en `/data/android2rust`** (unos 240 MB). El archivo
  `completo` se escribe al final: sin él, el init no usa esa carpeta.
- **Rescate en `/cache/android2rust`**: escritorio, Market 2, Ajustes y
  Navegador. Arranca de ahí si no se puede leer `/data`.
- **WhatsApp** dentro de la ROM (arm64), con sus librerías nativas.
- **Memoria**: los DEX se leen del APK cuando hacen falta. En el PC, el
  escritorio con WhatsApp instalada pasa de 1.770 MB a unos 170-280 MB.
  Además hay zram (la mitad de la RAM, lz4).
- **Librerías nativas**: el init es estático y no tiene `dlsym`; ahora
  lleva su propia tabla de funciones de C (`native/musl.rs`). Sin ella
  ninguna app con librerías `.so` funcionaba en el móvil.
- **Hilos**: si un hilo está inicializando una clase, los demás esperan a
  que termine. Antes podían leer sus campos a null y WhatsApp perdía
  tareas; en un procesador lento pasaba más.
- **Bloqueos**: `Thread.interrupt()` abortaba al hilo en cualquier punto y
  dejaba candados cogidos para siempre: WhatsApp se congelaba en 3 de cada
  8 arranques emulados. Ahora solo despierta esperas, como en Android; tras
  el cambio, 10 de 10. Si el hilo principal espera más de 10 s, el registro
  dice qué hilo tiene cada candado.
- **Varias apps abiertas**: al volver al perfil Android 17 se dañaba
  `BoringLayout` y Peek no abría después de ES Explorador. Además, el hilo
  que frena al principal recibe la mitad de los turnos: WhatsApp abierta
  tras Peek pasó de unos 3 minutos en blanco a mostrar su bienvenida.
- **Hora local**: el reloj iba en UTC. Se usa la zona que tenía puesta
  Android y, si no se puede leer, la peninsular (con cambio de verano).
- Los avisos de error pertenecen a su app y ya no tapan a las demás.
- ES Explorador vuelve a abrirse. Bootanimation final de 139 fotogramas.

## Apps

Escritorio, Ajustes, Market 2, Navegador, WhatsApp, Cámara, Música,
Correo, Calculadora, Despertador, ES Explorador, Peek, Holo Counter,
Regla de tres, visor HTML e instalador de paquetes.

Fuera de esta versión: Contactos y Mensajes (se cierran al abrir) y
`calculator2`, `gallery`, `notpipe` y `torch` de la v48 (sus APK no están
en este PC).

## Límites conocidos

- Peek abre pero solo pinta su fondo; el contenido aún no sale.
- ES Explorador abre; en la prueba emulada la zona de archivos sale negra.
- El Navegador no tiene motor web. La cámara no está probada en el móvil.
- El código QR de WhatsApp sale (4 de 4 en la última tanda emulada), pero
  la vinculación con un teléfono real no está comprobada.
- Todo se ha probado con el init ARM emulado en un PC y con una instalación
  simulada sobre copias del boot real. En el M11 no se ha probado.

## Instalar

1. Batería por encima del 50 %.
2. Copia el zip al móvil (o a la SD) y entra en TWRP.
3. Mount: marca Data y Cache. No hace falta ningún wipe.
4. Install → el zip v49 → desliza. Tarda unos minutos.
5. Reinicia y pulsa Power en el aviso.

El instalador guarda antes el boot en la memoria interna, comprueba cada
archivo con sha256 y no toca el boot si algo falla. No borra fotos ni
datos.

Para volver atrás: TWRP → Install → Install Image →
`android2rust-backup-boot-….img` → Boot.

Si no arranca, hacen falta `android2rust-init.log` y
`android2rust-stage.txt` (en la memoria interna, `/data/android2rust` o
`/cache/android2rust`).

Zip: `asteroid-rust-galaxy-m11-v49.zip`, 145.296.422 bytes, sha256
`1633e8d71ab5fd2d472b4a6d14962a5a461b8b81642c73241b75537db72a1df7`.
