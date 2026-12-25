# Galaxy M11 v87 — iconos propios y arreglo de llamadas

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

- **Coger y colgar.** En QMI voz, `0x20` marca, `0x21` cuelga y `0x22` coge. La v86 usaba `0x21` para coger
  y `0x20` para colgar.
- **Voz.** Dos fallos en `sound.rs`: el PCM de llamada solo admite trozos de 2048 a 4096 bytes (se pedían 320), y
  el DSP rechaza su cancelador de eco si no están cargadas las calibraciones del fabricante. Se pide sin él con
  `Voice Topology Disable`, en cada llamada. Los mandos de volumen y silencio van después de arrancar.
- **Iconos.** `asteroid-apps/iconos`: los originales y `genera.py`, que quita el blanco sin tocar el dibujo.
  `install::own_icon` los pone a las nueve apps del sistema de Android 17; las antiguas conservan el suyo.

## Comprobado

En el móvil, con un programa de prueba: `0x22` coge y `0x21` cuelga una llamada real, y la sesión de voz se abre
sin llamada. En el PC: los nueve iconos en el inicio y en el cajón.

## Falta

Confirmar la voz en los dos sentidos con una llamada real; puede haber eco. La figura de la llamada va a 51 fps.
Las nueve apps siguen siendo las de Android: escribir las nuestras.
