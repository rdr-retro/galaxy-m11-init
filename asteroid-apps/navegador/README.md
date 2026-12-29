# Toby nav

Aplicación Android con barra de direcciones, búsqueda, historial y recarga.
El paquete sigue siendo `es.raul.asteroid.navegador`. Requiere Android 11
(API 30) o posterior y declara la API 37 como destino.

El mismo APK sirve para ARM de 32 bits (`armeabi-v7a`) y ARM de 64 bits
(`arm64-v8a`). El motor ASTEROID está incluido en ambas arquitecturas.
No se utiliza el WebView del sistema ni se delega la navegación en otra app.

## Compilar

Instala un JDK 17 o posterior, Rust estable, el SDK de Android con Build
Tools, una plataforma reciente y el NDK (probado con r27d). Añade los
dos destinos de Rust y configura `ANDROID_NDK_HOME` si el NDK está fuera
del SDK.

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi
```

En Windows, ejecuta desde la raíz del repositorio

```powershell
.\asteroid-apps\navegador\build.ps1
```

Puedes indicar la ruta del SDK con `-Sdk` y la del NDK con `-Ndk`. En Linux con Bash, zip y el SDK
configurado en `ANDROID_SDK_ROOT`, ejecuta

```bash
bash asteroid-apps/navegador/build.sh
```

El resultado es `target/toby-nav/Toby nav.apk`. Los scripts usan la clave
de depuración local en `~/.android/debug.keystore` y la crean si falta.
Para actualizar una instalación Android existente se necesita la misma
firma. No publiques tu almacén de claves.

## Componentes

- `src/` contiene la actividad Java. `AndroidManifest.xml` registra el
  lanzador y los enlaces HTTP y HTTPS.
- `res/` incluye textos, tema, el PNG original y el icono adaptativo.
- `native/lib.rs` integra el motor de `vm/web.rs` en `libtoby.so` y
  convierte los índices del texto a UTF-16 para la interfaz de Android.
  `inicio.html` se incluye en la biblioteca con `include_str!`.
- `Engine.java` proporciona transporte de red con HttpURLConnection
  (UA Chrome móvil, idioma es-ES, cookies de sesión).
  `PageView.java` pinta el árbol visual del motor (layout de flujo/flex,
  imágenes, SVG y controles) y `WebActivity.java` mantiene el historial.
  La búsqueda de la barra utiliza la versión HTML de DuckDuckGo.
- `toby.ico` es el icono para Windows. La VM de Asteroid para Windows
  usa su propio APK de interfaz porque no ejecuta bibliotecas ARM nativas.

## Prueba local de la integración

Desde esta carpeta con PowerShell y un JDK, ejecuta

```powershell
cargo build --manifest-path native/Cargo.toml --release --locked --target-dir ../../target/toby-native
javac -encoding UTF-8 -d ../../target/toby-test src/es/raul/asteroid/navegador/Engine.java test/EngineTest.java
java -Xss32m "-Djava.library.path=../../target/toby-native/release" -cp ../../target/toby-test es.raul.asteroid.navegador.EngineTest
```

Esta prueba cubre la portada, una redirección, una hoja CSS, un cambio del
DOM mediante JavaScript y un enlace. No sustituye a la prueba en móvil.

## Límites

El motor es experimental. La vista Android pinta el árbol visual completo
(cajas CSS, imágenes, SVG, formularios y enlaces) igual que el modo
escritorio/Asteroid, con UA de Chrome móvil y cookies de sesión. Falta
reproducir vídeo y compatibilidad completa con JavaScript. No hay
aislamiento por sitio. Utiliza páginas de prueba públicas y evita
introducir datos privados.

Código de ASTEROID, copyright 2026 Raúl Díaz Gutiérrez y colaboradores.
Licencia [GPL-3.0-only](LICENSE).

## En Asteroid

Toby nav es el navegador por defecto de Asteroid: los intent VIEW
http/https se resuelven a él antes que a cualquier otra app
(`BROWSER_PACKAGE` en la VM). Dentro de Asteroid el motor lo sirve la
propia VM en Rust por HLE (`Engine.render` en `crates/vm/src/jni.rs`,
mismo motor que este repositorio), sin libtoby.so en el APK del
sistema y sin WebView de Android 17: el navegador anterior quedó
sustituido por esta app.
