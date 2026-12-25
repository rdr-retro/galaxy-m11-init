# Galaxy M11 v51 — apps de Android 17 junto a las de Android 2.0

Fecha: 2026-12-22. Se instala igual que la v49 y la v50, y encima de ellas
(ver `galaxy-m11-v49-pasos.md`).

## Qué trae

- **Apps de sistema de Android 17** (versiones AOSP): Ajustes, Contactos,
  Teléfono, Reloj, Calendario, Galería, Teclado, Mensajes, Archivos, Cámara,
  Espacio privado, SIM Toolkit y otras. Se instalan junto a las de
  Android 2.0, que siguen ahí y no cambian.
- **Un solo sistema, cada versión aislada.** Si las dos generaciones usan el
  mismo nombre de paquete, la segunda recibe un identificador propio y se ve
  en el cajón como «Contacts 17» o «Settings 17». Cada app usa sus clases y
  cada versión de Android su carpeta de datos (`data/espacios/`). Los datos
  que ya había se copian la primera vez; los originales no se tocan.
- **Más fluidez.** El dibujo de textos, capas e iconos hace menos trabajo y
  la pantalla se actualiza en su propio hilo.
- **Las apps modernas abren antes.** Se leía entera la tabla de textos del APK
  en cada consulta de recursos.

## Medido en el PC

| | v50 | v51 |
|---|---|---|
| Fotograma del cajón (720x1280) | 10,4 ms | 2,7 ms |
| Abrir Ajustes de Android 17 | 16 s (antes del arreglo) | 0,8 s |

En el móvil no se ha medido todavía.

## Estado de las apps de Android 17

- Con contenido: Ajustes, Contactos, Teléfono, Reloj, Calendario, Galería y la
  bienvenida del Teclado.
- Abren, pero vacías o a medias: Mensajes, Archivos, Espacio privado, SIM
  Toolkit y el navegador de prueba (no hay motor web).
- Cámara no funciona: no hay ninguna cámara conectada al sistema.
- Sin icono, como en Android: AvatarPicker, EasterEgg, HTMLViewer, Music y
  Traceur.

## Comprobado

- 405 tests y la comprobación de apps de Android 2.0, sin fallos. Las apps
  antiguas se ven igual que en la v50, píxel a píxel (salvo la hora).
- Init ARM emulado con todas las apps: abren Ajustes 17, Contactos,
  Calendario, Teléfono, la Calculadora de Android 2.0 y WhatsApp.
- Instalación simulada encima de la v50.
- Arranque hasta el escritorio en el emulador: 4,5 s la primera vez y 3,8 s
  las siguientes (3 s sin las apps de Android 17).
- La v51 **no se ha probado en un móvil real**.

## Sigue sin haber WiFi

Igual que en la v50: sin red, WhatsApp abre pero no puede pedir el QR.

Zip: `asteroid-rust-galaxy-m11-v51.zip`, 229.711.993 bytes, sha256
`ffe98ab5d9f4a92ed2eaeed23c914c8a8c28a92fa9dd77602a8bf5c06fc40fe2`.
