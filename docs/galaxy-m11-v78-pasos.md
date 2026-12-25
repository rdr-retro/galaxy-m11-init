# Galaxy M11 v78 — volver a la pantalla que se dejó

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

Abrir la tienda, salir y volver a tocarla fallaba siempre con `You need to use a
Theme.AppCompat theme` (también en versiones anteriores). Su primera pantalla abre otra y se
cierra; al volver se creaba de nuevo la primera, pero los recursos de la app los tenía la
pantalla guardada.

- `parked_to_reopen`: desde el launcher vuelve la última pantalla que se veía, como en
  Android, en vez de crear otra.
- `lent_resources`: los recursos se piden a quien los tenga (app, pila o guardadas).
- Prueba: `reopening_from_home_brings_the_screen_left_open`.
