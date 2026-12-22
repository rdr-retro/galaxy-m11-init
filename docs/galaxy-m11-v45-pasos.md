# Galaxy M11 v45 — Ajustes, WhatsApp y bootanimation final

Fecha: 2026-12-22. Raúl: en la última versión del M11 faltaba
Ajustes, que no se pase nada, última WhatsApp instalada y
bootanimation FINAL `ASTEROID_bootanimation_wakeup_aura_texto.svg`.

## Causa de que «faltara» Ajustes

`settings.apk` SÍ estaba en el zip v44. El escritorio no pintaba
iconos: `Workspace.dispatchDraw` del Launcher Éclair moría con
`NoSuchMethodException` en `View.getDrawingTime()` y después en
`ViewGroup.drawChild(Canvas,View,long)` — ambos existían solo en
el perfil moderno. Registrados en Android 2 con handler real
(tiempo desde arranque; drawChild ya tenía implementación).
Test de regresión añadido en `android_framework.rs` y verde.
Base: último `apk-open` 87d95b2 (Peek catálogo) + v45.

## Checklist de apps (17 APK en el zip)

Cajón verificado en host 720×1560, 15 actividades LAUNCHER:
Browser, Calculator, Camera, Contacts, Clock, Email,
ES File Explorer, Gallery (etiqueta «Camera» en el cajón),
Market 2, Messaging, Music, notPipe, Settings, Torch, WhatsApp.
Más Launcher Éclair 2.0 y Phone (sin actividad LAUNCHER, como en
el original). Ajustes abre desde el cajón (primer plano, sin
excepciones). Icono de ES en el cajón sale como Messaging
(preexistente, en escritorio sale bien).

## WhatsApp

Última oficial descargada de whatsapp.com el 2026-12-22:
**2.27.1.71** (270107149), minSdk 23, targetSdk 37, sha256 del
APK oficial íntegro
`66967b0d9bf6a065c1f095d29fac5da1010feda81740db9578f0ea7e3c260892`
(169 MB). En la ROM va recortado a arm64-v8a (fuera libs
x86/x86_64/armeabi-v7a que el M11 no usa): 124.111.312 bytes,
sha256 `9a2b0249c0dcf41ebe6954f7dcb6329c2bd446baf0975e9b92411b81d904186f`.
Ojo: al recortar, la firma ya no es la oficial intacta.
En host, el APK oficial dibuja su bienvenida real
(«Welcome to WhatsApp», captura v45). En el M11 sin probar:
parsear 16 dex y el código nativo arm64 tardará y puede
tardar en aparecer en el cajón / al abrir.

El instalador TWRP ahora EXIGE `apps/settings.apk` y
`apps/whatsapp.apk` en el zip y tras instalar: si faltan,
aborta sin tocar el boot.

## Bootanimation final

SVG SMIL de Raúl renderizado evaluando sus animaciones:
139 fotogramas PNG 540×540 a 20 fps (intro 86: logo, antenas,
ojos, boca, logo sube y entra texto «asteroid»; luego ciclo
del aura 53 en bucle), 1,2 MB embebidos en el init,
decodificación bajo demanda. Los PNG son binarios locales,
no suben a GitHub.

## Verificado aquí

- Host 720×1560 densidad 2: escritorio con iconos, cajón con
  Settings y WhatsApp, Ajustes abre, WhatsApp bienvenida real,
  ciclo sin excepciones, 0 dispatchDraw bloqueados.
- Init aarch64 musl estático 14.914.920 bytes, sha256
  `bf1168843ecda15163680a63e9b42fcf96947a144a4deb8293039387390f077e`.
- Zip 134.579.388 bytes (grande por WhatsApp), 31 archivos,
  `unzip -t` OK, instalador BUILD=v45, manifest 0.1.0-v45,
  sha256 `9efa680f2de0e73789cc270fe09373ea3fa04ca1ea8c88c3d0f30a24a201e844`.
- Hardware M11 sin probar. La copia en stage del instalador
  necesita espacio libre en cache/SD para ~173 MB extra;
  si no cabe, aborta sin tocar el boot.

## Instalar

TWRP → Install → v45 → reiniciar, sin wipe cache, cargando.
