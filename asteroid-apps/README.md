# Apps de ASTEROID

Las apps propias del sistema: escritas por nosotros para Android 17, en Java salvo el cubo.
Cada una tiene su carpeta con el código (`src`), los recursos (`res`), el
manifiesto y su `build.sh`.

| Carpeta | App | Paquete | APK que genera |
|---|---|---|---|
| `bloqueo` | Pantalla de bloqueo | `es.raul.asteroid.bloqueo` | `crates/apk/assets/bloqueo.apk` |
| `inicio` | Launcher: escritorio y cajón de apps | `es.raul.asteroid.inicio` | `crates/apk/assets/inicio.apk` |
| `telefono` | Teléfono: teclado para marcar y llamadas recientes | `es.raul.asteroid.telefono` | `crates/apk/assets/telefono.apk` |
| `wifi` | Pantalla de Wi-Fi | `es.raul.asteroid.wifi` | `crates/apk/assets/wifi.apk` |
| `instalar` | Instalar apps: se busca un APK por las carpetas y se instala | `es.raul.asteroid.instalar` | `crates/apk/assets/instalar.apk` |
| `camara` | Cámara: píldora de captura y círculo rojo para grabar | `es.raul.asteroid.camara` | `crates/apk/assets/camara.apk` |
| `cubo` | Cubo 3D de prueba, en C (NDK, solo arm64-v8a) | `es.raul.asteroid.cubo` | `crates/apk/assets/cubo.apk` |

Para recompilar una hacen falta el SDK de Android (plataforma 37) y un JDK:

    asteroid-apps/bloqueo/build.sh

Sin argumentos sustituye el APK de la tabla; con una ruta, lo deja allí.
El del bloqueo va dentro del ejecutable, así que después hay que recompilar
`apk-run`. El del launcher se lee como fichero.

`iconos` no es una app: son los iconos de las apps del sistema. `iconos/genera.py` les quita el fondo y los deja en
`crates/apk/assets/iconos`.
