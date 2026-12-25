# Galaxy M11 v70 — estabilidad

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

## La GPU se caía al bloquear con la cámara

- El controlador Adreno se cae poco después de `eglDestroyImage` con los búferes
  de la cámara, sea cual sea el orden y aunque se espere. Lo repite
  `tools/galaxy-m11/gpu/caida.h` (compilar `motor.c` con `-DCAIDA`).
- No llamarlo evita la caída, pero pierde unos 14 MB en cada apertura. Ahora el motor de
  cámara guarda sus búferes por tamaño y el de dibujo los reconoce por su `serie`.
- 100 aperturas en el teléfono: sin caídas y con la memoria estable.
- Si el motor de dibujo se cae, se levanta otro (hasta 5 veces en 10 minutos) y
  pide a la cámara sus búferes con `C_HOLA`. Antes pintaba la CPU hasta reiniciar.

## Apps que no se ven

- Android congela las apps guardadas a los 10 s y cierra antes las menos
  importantes. Aquí comparten intérprete, así que no se paran: tras trabajar
  un rato descansan 15 veces más (`background.rs`), y despiertan si otra las usa.
- Con más de 500.000 objetos vivos solo se guarda una app en vez de tres.
- Los turnos de los hilos se miran más a menudo: algunos duraban segundos.
- «lento: …» en el registro dice quién ha parado el sistema más de 400 ms.

## Otros

- `WeakHashMap(int)` y `Hashtable(int)` tomaban el tamaño por un objeto. El
  Calendario no abría por eso.

## Prueba con el sensor

`caida.h` con `-DSENSOR` abre y cierra la cámara de verdad con los motores nuevos.
En el teléfono: 14 aperturas, 1.877 fotogramas con imagen, sin caídas. El sensor es de
un solo programa: antes hay que cerrar `camara-motor`.
