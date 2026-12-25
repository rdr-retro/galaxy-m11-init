# Galaxy M11 v53 — pantalla de bloqueo con el aspecto de Android 17

> Sustituida por la v54, que recupera las pestañas de Android 2.2.

Fecha: 2026-12-23. Se instala igual que las anteriores y encima de ellas
(ver `galaxy-m11-v49-pasos.md`). Los datos se conservan.

## Qué cambia

La pantalla de bloqueo de Android 2.2 (pestañas deslizantes) se sustituye por
otra dibujada por ASTEROID (`crates/vm/src/gui/keyguard.rs`):

- Sin notificaciones: horas sobre minutos en grande, fecha y candado.
- Con notificaciones: reloj pequeño arriba y tarjetas; tocar una desbloquea y
  la abre. Si no caben todas, un círculo «+N».
- Deslizar hacia arriba desbloquea; soltar antes la devuelve a su sitio. Un
  toque enseña «Desliza hacia arriba para abrir».
- Tema claro u oscuro con el botón de la luna de la cortina. Se guarda en
  `data/system/tema-bloqueo` y vale para todo el equipo. Empieza en claro.
  Solo cambia el bloqueo, no las apps ni la cortina.
- Ya no hay pestaña de silencio: se usa «No molestar» en la cortina.

En el PC, F2 bloquea la ventana de `run.sh` (o `asteroid-ctl power`).

## Comprobado

- Comparada con un Android 17 a 720x1560 y densidad 2: mismas posiciones y
  tamaños. Diferencia a propósito: aquí el tema claro también aclara el fondo
  y oscurece el reloj; en Android solo cambian las tarjetas.
- 413 tests. En el PC, probada sobre el escritorio, la Calculadora de
  Android 2.0 y WhatsApp.
- Init ARM emulado: arranca y abre apps; el bloqueo en sí solo se ha visto en
  el PC. Instalación simulada encima de la v52.
- **No se ha probado en un móvil real.**

Zip: `asteroid-rust-galaxy-m11-v53.zip`, 229.923.362 bytes, sha256
`bac4366df6581b377773d94684ce765f3ddbcb80657b230ebe090b0a62c92fd1`.
