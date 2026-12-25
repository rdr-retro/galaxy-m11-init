# Galaxy M11 v59 — Wi-Fi con su pantalla

Fecha: 2026-12-24. Lleva todo lo de la [v58](galaxy-m11-v58-pasos.md). Se
instala encima de las anteriores; datos y apps se conservan.

## Qué añade

- **Wi-Fi** (`asteroid-apps/wifi`, `wifi17.rs`): encender, ver las redes,
  contraseña, aviso si no vale y olvidar. Se abre desde el cajón y desde
  Ajustes → Internet. Redes abiertas y WPA2; no las que solo admiten WPA3.
  Las claves se guardan en `/data/android2rust/wifi`, solo para el sistema.
- **Sonido, primera parte** (`audio.rs`): carga los controladores del teléfono
  y arranca el procesador de audio. Todavía no suena nada.
- **Contraseñas con puntos** y márgenes puestos desde código (`setMargins`),
  en cualquier app de Android 17.

## Sin comprobar en el móvil

Todo: lo visto es con una tarjeta simulada en el PC y el arranque emulado.

Zip: `asteroid-rust-galaxy-m11-v59.zip`, 221.616.553 bytes, sha256
`63cb37fe022b30ab0e53b67f1188cfe94a36360fb634d8bf85e3452b366e47cb`.
