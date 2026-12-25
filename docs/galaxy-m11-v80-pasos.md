# Galaxy M11 v80 — barra de brillo fluida

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

En la v79 la barra iba a unos 8 fotogramas por segundo. Medido en el teléfono: cada escritura en
`lcd-backlight` espera al refresco (17 ms), y se hacía una por movimiento del dedo en el hilo que
dibuja.

- `brightness17.rs`: la luz la cambia un hilo propio («luz»), solo con el último nivel pedido.
  Apagar y encender el panel pasan por el mismo sitio, para que nadie la encienda después.
- `QsState::bar`: la barra se dibuja donde está el dedo. Antes salía del nivel, y con el brillo
  bajo un solo escalón de luz eran 35 píxeles.
- Con la barra cogida no se cargan apps en el hilo que dibuja.
