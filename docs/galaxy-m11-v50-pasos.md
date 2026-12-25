# Galaxy M11 v50 — WhatsApp abre en el móvil

Fecha: 2026-12-22. Se instala igual que la v49 y encima de ella (ver
`galaxy-m11-v49-pasos.md`).

## Qué fallaba

La v49 arrancó en un M11 real. Al abrir WhatsApp salía «Launcher arrancó
pero no hay content view». El registro del móvil dio la causa: el kernel no
tiene devtmpfs y el init no creaba `/dev/urandom`; el cifrado entraba en
pánico y el escritorio se perdía.

## Qué cambia

- El init crea `null`, `zero`, `full`, `random`, `urandom`, `tty`, `ptmx`,
  `fd` y `shm` en `/dev`. El azar se pide directamente al núcleo.
- Un fallo interno al abrir una app vuelve al escritorio en vez de dejarlo
  vacío.
- Una app puede tardar hasta 180 s en abrirse (60 s sin responder después).
  Antes se cortaba a los 8 s.

## Comprobado

Init ARM emulado con el mismo `/dev` que el móvil: WhatsApp abre y llega al
QR (2 de 2). Instalación simulada encima de la v49. La v50 no se ha probado
aún en el móvil.

## Límite importante: no hay WiFi

El registro del M11 no muestra ninguna red. Sin red, WhatsApp abre pero se
queda en el círculo verde: no puede pedir el QR. El driver
(`pronto_wlan.ko`) está en `/vendor` del móvil; falta cargarlo con su
firmware y conectarse a la red.

Zip: `asteroid-rust-galaxy-m11-v50.zip`, 145.301.123 bytes, sha256
`9b38fdd508d669adc9c63ad0da9a2bbc6f19e03c707c7d574e29026e57647952`.
