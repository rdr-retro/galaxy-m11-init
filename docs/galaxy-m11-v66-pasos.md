# Galaxy M11 v66 — la cámara

Fecha: 2026-12-24. Es la primera que llega por **Ajustes > About device >
Updates** (hace falta la [v65](galaxy-m11-v65-pasos.md)).

- **Cámara**: la app de Android 17 abre, usa las dos cámaras y guarda las fotos.
  Un programa de 32 bits (`camara-motor`) carga el controlador del teléfono y
  pasa cada imagen a la GPU sin copiarla.
- Leer y grabar JPEG, `MediaStore` con fotos nuevas y visor de la app.
- Animadores (`ValueAnimator`, `ObjectAnimator`, `AnimatorSet`) con su tiempo.
- Diálogos con `setContentView` y `addOnLayoutChangeListener`.
- Fallos generales: `HashMap(Map)` salía vacío y `FilterOutputStream.flush()`
  no vaciaba lo que envolvía; `FilterInputStream.read(byte[])` se saltaba la
  capa de fuera; en ARM, una función del sistema que falta tumbaba el proceso.

Probado en el PC con una cámara simulada; el motor, en el teléfono por USB.
Pendiente de ver en el teléfono: la vista previa por la GPU dentro de la app, el
enfoque y la actualización misma. Aún no hay vídeo ni linterna, y en el visor la
foto sale más estrecha de lo debido.
