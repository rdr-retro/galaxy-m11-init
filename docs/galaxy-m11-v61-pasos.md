# Galaxy M11 v61 — primera prueba de la GPU

Fecha: 2026-12-24. Lleva todo lo de la [v59](galaxy-m11-v59-pasos.md); la v60
no se publicó. Se instala encima de las anteriores; datos y apps se conservan.

## Qué añade

- **GPU, primera parte** (`gpu.rs`, `tools/galaxy-m11/gpu`): al arrancar, un
  programa de 32 bits usa los controladores Adreno del propio teléfono para
  dibujar fuera de la pantalla y apunta en el registro lo que tarda. La
  pantalla la sigue dibujando la CPU.
- **Banco de pruebas por USB** (`bench.rs`): `asteroid-ctl run PROGRAMA` envía
  un programa y lo ejecuta con todos los permisos. Cualquier PC conectado por
  USB puede usarlo: es temporal y hay que quitarlo al acabar con la GPU.
- **Dibujo repartido** entre los núcleos (`draw_tree` en `gui.rs`); si hay algo
  girado, escalado o desplazado por una animación se hace de una pieza.
- **Sonido:** los controladores se cargan según `modules.dep`.
- **Wi-Fi:** país puesto (ES), detalle en el registro si no ve ninguna red y
  textos en español salvo que el sistema esté en inglés.

## Sin comprobar en el móvil

Todo: la GPU, la velocidad, el sonido y las redes solo se pueden ver allí.

Zip: `asteroid-rust-galaxy-m11-v61.zip`, 222.417.248 bytes, sha256
`27f3ac8ff6cb428042172bcbd18677181a6771af7c79b169674c5e2f5290922e`.
