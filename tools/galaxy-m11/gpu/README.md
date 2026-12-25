# GPU del M11 (Adreno 506)

Programas de 32 bits que usan los controladores que ya trae el teléfono; aquí
no se copia ninguno. Comprobado en el móvil el 2026-12-24 con la v61:

- `prueba.c` (arranca sola): OpenGL ES 3.2; mezclar una pantalla entera, 1,7 ms.
- `pantalla.c`: la GPU pinta en memoria que lee la pantalla. 240 fotogramas a
  60,0 fps, peor intervalo 16,7 ms, sin copias de la CPU.
- `rastro.c`: apunta lo que pide el controlador y le dice qué chip es.
- `corre.sh PRUEBA.c [seg] [args]`: compila y ejecuta en el M11 por USB.

Lo que hizo falta saber:

- Cargador: `/system/bin/bootstrap/linker`, con `/system/lib/bootstrap` delante.
- Nodo `/dev/kgsl-3d0` (clase `kgsl`) y `/dev/ion`.
- `ro.board.platform` = `msm8953`, o elige un gralloc que no sirve.
- Memoria de `gralloc1` + `EGL_NATIVE_BUFFER_ANDROID`; `dma_buf` no lo admite.
- `MSMFB_ATOMIC_COMMIT` con la tubería 8 y **siempre** con capa de salida: sin
  ella el núcleo de Samsung falla en su ruta de 32 bits.
