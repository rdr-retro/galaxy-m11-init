# Galaxy M11 v68 — la imagen en directo en su sitio

Fecha: 2026-12-24. Llega por **Ajustes > About device > Updates**.

- Primera vez que se ve la cámara real dentro de la app (v67), pero corrida y con
  franjas en los bordes. Faltaba `Matrix.setRectToRect`, con la que la app coloca
  la imagen; se ignoraba sin avisar. También `setPolyToPoly` (sin perspectiva).
- `Matrix.mapPoints` con cuenta trataba números sueltos como si fueran puntos.

Pendiente: `View.setScaleX/Y`, `setRotation` y el pivote se guardan pero no se
dibujan; por eso la foto del visor sale a tamaño completo y no al 70 %.
