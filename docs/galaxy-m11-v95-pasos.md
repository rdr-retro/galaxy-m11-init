# Galaxy M11 v95

La OTA instala la cámara propia en `apps/camera.apk` y excluye
`z17-camera2.apk` del registro del sistema. El archivo de la ROM base
queda intacto para la reversión. Para una ROM nueva, compila antes
`bash asteroid-apps/camara/build.sh` con los recursos locales de Cámara.

Comprueba que solo aparezca Cámara de ASTEROID, enfoca un objeto cercano,
dispara y comprueba la foto. En Modo revisa el formato y graba un AVI.
La opción MP4 exige MediaCodec con aceleración de hardware. El M11 con
v94 devolvió EIO al iniciar Venus con datos sintéticos. Esta OTA no incluye
ese programa de prueba ni habilita H.264 por software.
