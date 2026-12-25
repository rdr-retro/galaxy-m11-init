# Galaxy M11 v64 — menú de apagado nuevo y Wi-Fi más fiable

Fecha: 2026-12-24. Se instala encima de la [v63](galaxy-m11-v63-pasos.md).

- **Menú de apagado** (`gui/power_menu.rs`): tarjetas redondeadas junto al
  botón, iconos de Material (Apache 2.0) y desenfoque gaussiano de lo que haya
  debajo. Sigue el tema claro u oscuro.
- **Seguro de encendido** (`trial.rs`): Wi-Fi y sonido se saltan solo tras dos
  intentos seguidos a medias (la GPU, tras uno). Apagar o reiniciar desde el
  menú no cuenta, y «Usar Wi-Fi» lo enciende aunque se haya saltado.

Medido en el teléfono con la v63 (GPU dibujando el sistema): preparar una imagen
cuesta 4 ms en el escritorio, 5 ms en el cajón y 12-18 ms en Ajustes; con la CPU
eran 23, 55 y 27 ms.

Pendiente: parón al registrar WhatsApp y los servicios al arrancar, la tienda se
cuelga al abrirla, 3D de 64 bits, y quitar el banco de pruebas por USB.
