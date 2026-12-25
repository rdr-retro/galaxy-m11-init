# Galaxy M11 v72 — las fotos se abren y se pasan con el dedo

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

- **Vistas movidas, encogidas, giradas y medio transparentes**: escala, giro, posición
  y alfa se guardaban y no se pintaban. La foto abierta ya sale entera y centrada
  (`Turn` en `gui.rs`), y el dedo cae donde se ve la vista (`finger`).
- **Arrastres dentro de las apps** (`app_drag` en `touch17.rs`): antes solo les llegaba
  el toque. Ahora reciben apoyar, mover y levantar con el reparto de Android
  (`onInterceptTouchEvent`, `OnTouchListener`, `onTouchEvent`, `CANCEL` al que lo
  pierde y `requestDisallowInterceptTouchEvent`). De lado se ofrece siempre a la
  app; en vertical, solo si no hay una lista que rodar.
- **`GestureDetector`** de verdad (`gestures17.rs`): toque, doble toque, pulsación
  larga, arrastre y lanzamiento. `Scroller.fling` frena solo desde la velocidad del dedo.
- **Fotos grandes**: pintarlas con una matriz se reparte entre los 8 núcleos y ya no
  copia antes la foto. En el PC, de 230 ms a menos de 60.
- Prueba en seco: orden nueva `deslizar X0 Y0 X1 Y1`.
