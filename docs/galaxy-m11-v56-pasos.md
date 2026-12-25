# Galaxy M11 v56 — fluidez

Fecha: 2026-12-24. Se instala igual que las anteriores y encima de ellas
(ver `galaxy-m11-v49-pasos.md`). Los datos y las apps instaladas se conservan.

## Qué cambia

**Dibujo por tramos.** Los rellenos, recortes e imágenes se calculaban con
hasta 16 muestras por píxel, una a una. Ahora cada fila se resuelve por tramos
y el interior se pinta de una vez. Mismo resultado píxel a píxel.

Media por fotograma en el PC a 720x1280, deslizando:

| | v55 y siguientes | v56 |
|---|---|---|
| Inicio y cajón | 15,8 ms | 4,2 ms |
| Ajustes | 18,3 ms | 5,7 ms |

**Procesador** (`galaxy-m11-init/src/cpu.rs`). Nadie ajustaba su velocidad.
Al arrancar se encienden los núcleos y se elige el gobernador; al tocar la
pantalla se pide la velocidad máxima durante 1,5 s. El límite por temperatura
sigue siendo del núcleo. Los valores que había quedan en el registro.

**Launcher.** Los iconos se guardan a las dos medidas que usa.

**También nuevo desde la v55.** Batería, Wi-Fi y señal iguales en todo el
sistema, reloj del bloqueo en Storopia, aviso al conectar el cargador, y
Ajustes de Android 17 corregido.

## Comprobado

- Init ARM emulado: arranque, cajón, buscador, abrir apps y bloqueo.
- Instalación simulada encima de la v55: datos conservados.
- **Sin medir en un móvil real.** Se hará por USB con `asteroid-ctl perf`.

Zip: `asteroid-rust-galaxy-m11-v56.zip`, 221.871.374 bytes, sha256
`42440931f73926caf7a42a9457b82156a0782f124f368985b91969eb18f0c789`.
