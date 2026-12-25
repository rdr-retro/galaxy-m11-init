# Galaxy M11 v57 — medida en el móvil

Fecha: 2026-12-24. Se instala encima de las anteriores; datos y apps se
conservan.

## Lo que se midió en el M11 con la v56, por USB

| | v56 |
|---|---|
| Inicio y cajón, deslizando | 20 imágenes/s, 43–47 ms cada una |
| Ajustes, deslizando | 18 imágenes/s, 52 ms |
| Aviso del cargador | 2,7 imágenes/s, 130 ms |
| Quieto, con Archivos en segundo plano | 23 repintados inútiles por segundo |

El procesador ya estaba al máximo (`performance`, 1,8 GHz) antes de la v56:
no era la causa de la lentitud, y la v56 lo cambió a `schedutil`.

## Qué cambia

- **Aviso del cargador**: el fondo se desenfoca una vez, no en cada imagen, y
  lo de debajo no se dibuja mientras lo tapa. Un toque lo quita.
- **Segundo plano**: lo que hace una app que no se ve ya no repinta la
  pantalla, y sus tareas en bucle van espaciadas.
- **Dibujo**: sin mezclas sobre lienzo vacío; las operaciones de pantalla
  completa se reparten entre los ocho núcleos.
- **Procesador**: `performance` con la pantalla encendida, `schedutil` apagada.
- **Ajustes → Accesibilidad** ya no se cierra.
- **Wi-Fi, primera parte** (`wifi.rs`): enciende el chip con el controlador y
  el firmware del teléfono. Todavía no se conecta a redes. Si cuelga el
  arranque, el siguiente se lo salta. El icono de Wi-Fi ya no sale sin conexión.

## Sin comprobar en el móvil

Todo lo anterior: se mide por USB al instalarla.

Zip: `asteroid-rust-galaxy-m11-v57.zip`, 221.889.423 bytes, sha256
`b52731007b8cdcbc064109d4f7a712ff5d171c77228fb82e43cd69e7a5f80a5f`.
