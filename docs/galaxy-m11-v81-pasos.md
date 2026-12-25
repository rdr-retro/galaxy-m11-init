# Galaxy M11 v81 — modo oscuro del sistema y tareas enteras

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

## Modo oscuro

Solo lo seguían el bloqueo y el launcher. Ahora es del equipo entero (`gui::lock_dark`):

- `apk/layout.rs`: recursos `-night` en todas las apps modernas. `framework17_noche.txt` trae los
  152 colores de android.R que cambian de noche (AOSP, Apache-2.0; sacados del SDK con aapt2).
- `Configuration.uiMode` y `UiModeManager` (`setNightModeActivated`, `setNightMode`, `getNightMode`).
  La luna de la cortina y el interruptor de Ajustes son lo mismo.
- `theme_tick` / `recreate_top`: la pantalla que se ve se rehace con su intent; las guardadas, cuando
  vuelven a verse (`ActivityStackRecord::night`). No se guarda el estado: se pierde el desplazamiento.
- Los controles dibujados por el sistema (`material.rs`) se aclaran solo si el fondo de la app es
  oscuro. Una app sin versión oscura se queda clara, como en Android.

## Wi-Fi abría la página de actualizaciones

Todas las páginas de Ajustes son de la clase `SubSettings`. Tras salir con Inicio desde «About
device», tocar «Network & internet» recuperaba la página guardada en vez de abrir una nueva.

- `ActivityStackRecord::task`: al salir se guarda la tarea entera y al volver desde el launcher o
  recientes vuelve entera (`bring_task`), con su camino hacia atrás. Dentro de una app, una
  pantalla nueva es siempre nueva.
- Si falta memoria se cierra la tarea más antigua completa.
- Prueba: `the_whole_task_comes_back_and_its_pages_are_never_mixed_up`.
