# Galaxy M11 v86 — llamadas entrantes

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

- `modem.rs` escucha el servicio de voz (QMI 9): avisa de la llamada, coge (`0x22`) y cuelga (`0x21`); en la v86 publicada estaban cambiados por error.
- `CallActivity`, en la app de bloqueo, es la pantalla: las mismas pestañas, verde y roja. Usa las órdenes
  normales de Android (`TelecomManager`, `ACTION_PHONE_STATE_CHANGED`); solo ella puede coger o colgar.
- `MorphView` dibuja la transformación de figuras de Material 3 Expressive. Las curvas se emparejan en el PC
  con la librería de Google (`gen/MorphGen.java`); el móvil solo mezcla puntos.
- `sound.rs` toca `assets/tono.ima` (asteroidTheme) por el altavoz y abre la voz hacia el auricular.
- El nombre del operador se pide con `0x44`: el de `0x24` llega comprimido en 7 bits.
- `TelephonyManager.EXTRA_STATE_*` tienen valor para todas las apps.

El número de quien llama solo está en memoria mientras dura la llamada: no va al registro ni a disco.

## Comprobado

En el móvil: una llamada real llega al módem y el altavoz toca el tono sin cortes. Pruebas nuevas:
`a_call_opens_over_anything_and_goes_away`, `reads_calls_numbers_and_operator`,
`the_tune_decodes_whole_and_is_not_noise`.

## Falta

Llamar desde el móvil, guardar contactos (la pantalla ya pregunta el nombre), SMS, datos móviles, PIN de la SIM.
