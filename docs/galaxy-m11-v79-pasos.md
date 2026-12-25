# Galaxy M11 v79 — brillo regulable

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

La barra de la cortina buscaba la luz en `/sys/class/backlight`; en el M11 está en
`/sys/class/leds/lcd-backlight`. Solo oscurecía la imagen, no se podía arrastrar, no se guardaba y
al encender la pantalla volvía al máximo.

- `crates/vm/src/brightness17.rs`: nivel único (`Settings.System.screen_brightness`, 4–255) para la
  cortina, Ajustes y el encendido del panel (`light_panel`). En el escritorio no se toca la luz de
  la pantalla del PC: solo se oscurece la imagen.
- La barra va al cuadrado, porque el ojo distingue mejor los niveles bajos. El mínimo es 4.
- Ajustes: `Display.isInternal`, `Display.getBrightnessInfo`, avisos de `DisplayManager`,
  `startActivityAsUser` y `MathUtils`. «Brightness level» abre la cortina.
- No hay brillo automático: falta leer el sensor de luz.
