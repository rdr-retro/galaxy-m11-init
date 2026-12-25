# Galaxy M11 v63 — la GPU arranca de verdad

Fecha: 2026-12-24. Se instala encima de la [v62](galaxy-m11-v62-pasos.md).

- **GPU:** en la v62 el registro de depuración de `rastro.c` salía por el mismo
  canal que las respuestas del motor, y el sistema lo descartaba y pintaba con
  la CPU. Ahora calla (salvo con `RASTRO`) y usa la salida de errores.
  `tools/galaxy-m11/gpu/vigila.c` prueba en el teléfono el motor exacto de la
  ROM: listo en 0,8 s y 60 fps en inicio, cajón, Ajustes, carga y bloqueo.
- **Wi-Fi** sin icono propio: Ajustes → Red e Internet → Internet.

Pendiente: al arrancar, el registro de WhatsApp (8,5 s) y el de los servicios
(2,6 s) paran la interfaz; el banco de pruebas por USB sigue puesto.
