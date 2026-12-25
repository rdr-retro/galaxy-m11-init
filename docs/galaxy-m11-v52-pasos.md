# Galaxy M11 v52 — rendimiento

Fecha: 2026-12-23. Se instala igual que las anteriores y encima de ellas
(ver `galaxy-m11-v49-pasos.md`). Los datos se conservan.

## Qué cambia

- **Intérprete nuevo.** El código de las apps se decodifica una sola vez; las
  llamadas, campos y textos ya resueltos se recuerdan, y los objetos guardan
  sus campos en posiciones fijas en vez de buscarlos por nombre.
- **Abrir apps.** Los DEX se descomprimen y analizan en paralelo, y los que
  venían comprimidos se guardan ya listos en `data/system/codigo`.
- **Dibujo.** Rellenos por tramos y mezclas de color más cortas.
- **Memoria.** Gestor de reservas mimalloc en lugar del de musl.
- **Cuelgue corregido.** Al repartir turnos entre hilos Java y nativos, el
  turno podía ir a un hilo que ya no lo recogía (2 de unas 2.200 aperturas de
  WhatsApp). Con el arreglo: 700 aperturas, ningún cuelgue.

## Medido en el PC

Segundos hasta el primer dibujo, segunda apertura:

| App | v51 | v52 |
|---|---|---|
| WhatsApp | 11,7 | 1,2 |
| Ajustes 17 | 0,76 | 0,29 |
| Contactos 17 | 0,81 | 0,25 |
| Reloj 17 | 0,58 | 0,30 |
| Calendario 17 | 0,66 | 0,16 |
| Teléfono 17 | 0,19 | 0,12 |
| Calculadora 2.0 | 0,79 | 0,26 |
| Fotograma del cajón | 2,7 ms | 1,1 ms |

El emulador oficial de Android 17, en el mismo PC, tarda 1,3-1,9 s en abrir
apps equivalentes (WhatsApp: 1,9 s). Es orientativo: corre en una máquina
virtual y sus apps de sistema son otras compilaciones.

En cálculo puro el Android oficial sigue muy por delante: compila el código al
vuelo (JIT) y ASTEROID lo interpreta. Frente a su intérprete, sin JIT, estamos
a la par: ganamos en bucles, textos y mapas, y perdemos en excepciones.

## Comprobado

- 411 tests; 81 apps se ven igual que en la v51 salvo la hora, las
  animaciones y Cámara 17, que ahora enseña su aviso de error.
- Init ARM emulado, con el PC ocupado: escritorio en 6,8 s la primera vez y
  3,5 s la segunda (v51: 9,3 s la primera); WhatsApp en 5-8 s (v51: 37 s).
  Emulado, WhatsApp usa más memoria que en la v51 (940 MB frente a 729 MB);
  en el PC, menos (850 MB frente a 930 MB).
- Instalación simulada encima de la v51.
- La v52 **no se ha probado en un móvil real**, y sigue sin haber WiFi.

Zip: `asteroid-rust-galaxy-m11-v52.zip`, 229.993.713 bytes, sha256
`291d05a3308490c46294285319b155dd20ba3358ef1a624d99e4696648ea40b6`.
