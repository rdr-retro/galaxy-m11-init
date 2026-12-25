# Galaxy M11 v65 — actualizaciones desde Ajustes

Fecha: 2026-12-24. Se instala con TWRP encima de la [v64](galaxy-m11-v64-pasos.md).
Es la última que lo necesita, salvo que cambie el propio arranque o el núcleo.

- **Ajustes > About device > Updates**: busca en GitHub, descarga por Wi-Fi
  (continúa si se corta) y reinicia con la versión nueva. Solo acepta releases
  con el nombre exacto y firmadas. Si la nueva no arranca dos veces seguidas,
  vuelve sola la anterior. Detalles en
  [05-ota-updates](../project-documentation/05-ota-updates.md).
- **Arranque**: preparar WhatsApp costaba 8,7 s con la pantalla parada. El hash
  de las clases repartía mal los nombres cortos; en el PC baja de 700 a 145 ms.
  Las apps enormes esperan además a que nadie toque el teléfono.
- **Hora por red** al conectarse al Wi-Fi.
- «About emulated device» pasa a llamarse «About device».
- Las entradas de Ajustes que abren otra app ya funcionan (`Intent.parseIntent`).
- Los textos de varias líneas con márgenes ya no se quedan cortos de alto.

Pendiente de comprobar en el teléfono: la hora por red, el tiempo de WhatsApp y
una actualización real, que será la v66.
