# Galaxy M11 v58 — la pantalla, bien enchufada

Fecha: 2026-12-24. Se instala encima de las anteriores; datos y apps se
conservan.

## Lo que se midió en el M11 con la v57, por USB

| | v56 | v57 |
|---|---|---|
| Cajón, deslizando | 20 imágenes/s | 34 imágenes/s |
| Páginas del inicio | 20 imágenes/s | 12–29 imágenes/s |
| Ajustes, deslizando | 18 imágenes/s | 13,5 imágenes/s |
| Quieto | 23 repintados/s | 0 |

Dos causas encontradas en el propio móvil:

- **La orden para enseñar cada imagen estaba mal formada** (`0x40a46d0e`): el
  núcleo la rechazaba en cada imagen, escribía un error en su registro y se
  usaba la orden de reserva.
- **Durante los primeros 27 s se cargaban las apps en el hilo que dibuja**, de
  0,4 a 4 s cada una. Si se enchufaba el cargador en ese rato, la animación
  iba a una imagen por segundo.

## Qué cambia

- **Pantalla**: orden correcta (`FBIOPAN_DISPLAY`) y dos imágenes alternas: se
  dibuja en la que no se ve. La copia se reparte entre los núcleos.
- **Carga de apps**: solo con la pantalla quieta y 1,5 s sin tocarla; la que se
  acaba de tocar, al momento. Las grandes, al final.
- **Dibujo**: los hilos que reparten el trabajo ya están creados (`pool.rs`).
- **Wi-Fi, segunda parte** (`station.rs`, `dhcp.rs`): wpa_supplicant 2.11
  propio, busca redes. Falta la pantalla para elegir una.
- **Medir por USB**: `asteroid-ctl profile 5000` dice qué código gasta el
  procesador y `asteroid-ctl charging` repite la animación de carga.

## Sin comprobar en el móvil

Todo lo anterior: se mide por USB al instalarla.

Zip: `asteroid-rust-galaxy-m11-v58.zip`, 221.573.133 bytes, sha256
`3227308e86eaa05e4e7a09c731bc443a1714327bc103b4140920eef2aa2352dd`.
