# Galaxy M11 v83 — bordes lisos en los iconos y en la animación de arranque

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

## Iconos con dientes de sierra

El launcher recorta en círculo (`clipPath`) los iconos que llenan su cuadro. El recorte solo se suavizaba
si lo pedía el pincel, y el de un `BitmapDrawable` no lo pide. `ClipRegion::is_curved`: en las apps modernas
un recorte con forma se mide con 4x4 muestras por píxel, como hace la GPU de Android. Las apps antiguas
conservan el corte duro. Prueba: `crates/vm/tests/curved_clip.rs`.

## Animación de arranque pixelada

Los fotogramas eran de 540x540, se estiraban a 648 repitiendo píxeles y tenían 64 colores. Ahora se dibujan
desde el SVG a 648x648, la medida exacta en el panel, y a todo color (1,6 MB). En una pantalla de otra
medida `boot_logo` mezcla los píxeles vecinos.
