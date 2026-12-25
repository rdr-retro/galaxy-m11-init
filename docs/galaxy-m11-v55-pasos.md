# Galaxy M11 v55 — launcher de Android 17, sin apps de Android 2.0

Fecha: 2026-12-23. Se instala igual que las anteriores y encima de ellas
(ver `galaxy-m11-v49-pasos.md`). Los datos y las apps instaladas se conservan.

## Qué cambia

**Launcher.** Nuevo, propio, en `asteroid-apps/inicio`: una app de Android 17
(targetSdk 37) que sustituye al Launcher de Android 2.0.

- Fecha, páginas de iconos, fila fija abajo y buscador.
- Deslizar hacia arriba: todas las apps, con búsqueda (sin importar tildes).
- Mantener pulsado un icono: menú para añadirlo, quitarlo o, si la instaló el
  usuario, desinstalar la app. Mantener y arrastrar: moverlo, también entre
  páginas o a «Quitar».
- Claro u oscuro con el botón de la luna de la cortina, como el bloqueo.
- Nombres de las apps en español. Iconos redondos; los antiguos, sobre un plato.
- Inicio y Atrás cierran el cajón.
- Si se toca una app antes de que acabe de cargar al arrancar, se abre sola en
  cuanto está lista.

**Fuera del sistema**, de Android 2.0: Launcher, Reloj, Navegador, Calculadora,
Cámara, Correo, Visor HTML, Música y Ajustes. Quedan las de Android 17.

**La compatibilidad con Android 2.x sigue.** Cualquier APK de Android 2.0 se
instala y funciona, aislado en su versión. Por eso se queda el instalador de
paquetes de Android 2.0 (no tiene icono): es el que instala y desinstala.

Sin sustituta en Android 17 por ahora: calculadora, correo y reproductor de
música con icono. La cámara de 17 no funciona (no hay cámara conectada) y el
navegador de 17 no tiene motor web.

**Rescate.** En la partición cache quedan launcher, Market, instalador y
explorador de archivos. Ajustes 17 (88 MB) no cabe ahí.

**Para todas las apps de Android 17:** `postInvalidateOnAnimation()` llamado
al dibujar pide otro fotograma; antes la animación se paraba.

En el PC, `./run.sh` abre este escritorio y `./run.sh eclair` el antiguo con
sus apps de Android 2.0. `asteroid-apps/inicio/build.sh` recompila el launcher.

## Comprobado

- 417 tests y `asteroid-check.sh`.
- 81 APK, foto a foto contra la v54: iguales salvo la hora de los relojes, el
  progreso de WhatsApp y Camera2 17, que ahora enseña su aviso de que no hay
  cámara.
- Init ARM emulado: arranque, cajón, buscador, abrir apps, bloqueo.
- Instalación simulada encima de la v54 con la Calculadora de Android 2.0
  instalada por el usuario: datos conservados y la calculadora funciona.
- **No se ha probado en un móvil real.** La fluidez en el M11, tampoco.

Zip: `asteroid-rust-galaxy-m11-v55.zip`, 219.913.027 bytes, sha256
`e5f695905b2f3eb98ed7be3db00c97bd811be9ecf666e83b2ee86471e1e668b0`.
