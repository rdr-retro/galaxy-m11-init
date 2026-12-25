# Galaxy M11 v90 — app de Teléfono y avisos

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

- `asteroid-apps/telefono` (`es.raul.asteroid.telefono`): teclado y recientes. Ocupa en el inicio el sitio del Teléfono
  de Android, que sigue instalado pero no se ve.
- **Llamar:** `TelecomManager.placeCall` → `Order::Dial` → `0x20`. Solo puede hacerlo esta app: `ACTION_DIAL` y
  `ACTION_CALL` de las demás la abren con el número puesto, y llama la persona.
- `CallState::Dialing` (estados 1, 4, 5 y 10 con dirección «sale»). La voz se abre ya entonces: los tonos los pone la red.
- **Tonos:** `0x28` lo rechazaba el módem (error 24). Ahora `0x29` empieza el tono y `0x2A` lo corta a los 200 ms.
- **Registro de llamadas:** `data/system/llamadas`, permisos 600, 200 como mucho. `content://call_log/calls` solo lo
  enseña a Teléfono y a la pantalla de llamada. Ningún número va al registro del sistema.
- **Avisos (Toast):** se quedaban para siempre. Se van a los 2 s (corto) o 3,5 s (largo), y son una píldora con los
  colores del tema. Cerrar un diálogo ya no quita el aviso.

## Falta

Probar una llamada real hecha desde aquí. Los códigos con `*` y `#` (van por otra orden del módem). Nombres de contactos.
