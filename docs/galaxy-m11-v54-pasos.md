# Galaxy M11 v54 — el bloqueo de Android 2.2, ahora app de Android 17

Fecha: 2026-12-23. Se instala igual que las anteriores y encima de ellas
(ver `galaxy-m11-v49-pasos.md`). Los datos se conservan.

## Qué cambia

**Pantalla de bloqueo.** La de la v53 se retira. Vuelve la de Android 2.2:
`LockScreen`, `SlidingTab` y `DigitalClock` de AOSP (Apache 2.0) con Material
Design, en `asteroid-apps/bloqueo`. Es una app de Android 17 (targetSdk 37) que también
se instala en un Android 17 corriente.

- Operador arriba a la derecha, reloj grande, fecha y línea de carga.
- Pestaña izquierda: arrastrar hacia la derecha desbloquea.
- Pestaña derecha: arrastrar hacia la izquierda quita o pone el sonido.
- Claro u oscuro con el botón de la luna de la cortina, como en la v53.
- Ninguna app puede ponerse encima mientras está bloqueado; lo que intente
  abrirse espera al desbloqueo.
- Si la app de bloqueo fallara, queda la que dibuja el sistema (v53).

**Animación de arranque.** Se ve siempre entera: con el escritorio ya listo,
acaba la entrada y el ciclo del aura en curso (unos 7 s como mínimo). Solo se
corta si el arranque falla, para enseñar el error.

**Texto.** Las apps de Android 17 que piden `sans-serif-medium` usan ya Roboto
Medium; antes salía la normal.

En el PC, F2 bloquea la ventana de `run.sh` (o `asteroid-ctl power`).
`asteroid-apps/bloqueo/build.sh` recompila la app.

## Comprobado

- La app, instalada en el emulador oficial de Android 17 y en ASTEROID: mismo
  aspecto en claro y en oscuro. Queda algo más abajo en ASTEROID (unos píxeles).
- 416 tests y `asteroid-check.sh`.
- Init ARM emulado: bloquear sobre la Calculadora de Android 2.0, arrastre
  corto (no abre), silencio y desbloqueo. La primera apertura tarda unos 4 s
  emulada, con la pantalla ya apagada; las siguientes, menos de 1 s.
- Instalación simulada encima de la v53: conserva los datos.
- La duración de la animación de arranque, solo con un test del cálculo.
- **No se ha probado en un móvil real.**

Zip: `asteroid-rust-galaxy-m11-v54.zip`, 230.164.688 bytes, sha256
`da2050b51a2a3058555d17dba82c6448063638cbbb68016e2ba42a790f355d4c`.
