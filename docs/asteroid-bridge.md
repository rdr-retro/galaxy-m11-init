# Puente ASTEROID (`asteroid-ctl`)

Programa interno de ASTEROID para probar el sistema desde Ubuntu:
detectar el Galaxy M11 al conectarlo por USB, verlo (capturas),
manejarlo (toques, deslizar, teclas, texto, abrir apps) y medir
(tiempos de carga de cada app, tiempos de fotograma, memoria, CPU,
errores y log). Lo mismo funciona contra una sesión de escritorio
(`apk-run --bridge`), así que las pruebas se escriben una vez y
valen para el PC y para el móvil.

## Cómo va por dentro

- **En el móvil** (`galaxy-m11-init`, v34): android2-rust es PID 1,
  no hay init de Android ni adbd. El init crea por configfs un
  gadget USB con una función **CDC-ACM** (puerto serie): fabricante
  `ASTEROID`, producto `ASTEROID Galaxy M11 bridge`, ids
  `1d6b:0104`, número de serie el del móvil (`androidboot.serialno`).
  Un hilo aparte sirve `/dev/ttyGS0`; las órdenes pasan al bucle de
  la interfaz por un canal y se atienden entre frames.
  - Los toques del puente entran en la **misma cola que el dedo**
    (barra de navegación, cajón, scroll, pantalla de bloqueo), y la
    respuesta llega cuando ya se ha dibujado el frame posterior.
  - Si el bucle principal se cuelga, el hilo del puente contesta
    igualmente: `ping` responde, y cualquier otra orden devuelve
    «hilo principal sin responder» con memoria y CPU.
  - Si el arranque falla, el puente sigue vivo: `hello`, `log`,
    `errors` y la captura de la página de error.
  - Se desactiva creando `/cache/android2rust/puente-off`.
- **En Ubuntu** el móvil aparece como `/dev/ttyACM*` con el driver
  `cdc_acm` de serie, sin instalar nada. `asteroid-ctl` lo encuentra
  por el fabricante `ASTEROID` en sysfs.
- **En el escritorio** `apk-run --bridge [socket]` escucha en
  `$XDG_RUNTIME_DIR/asteroid-bridge.sock`. Con `--window` sirve la
  ventana. Sin `--window` es una sesión sin ventana que sigue viva
  hasta matarla. `./run.sh` ya lo activa.

Protocolo: una línea de texto por orden (`@id orden args`). La
respuesta es `#A2 id OK|ERR longitud` y luego los bytes exactos.
Así el texto y los PNG van por el mismo canal y el cliente se
resincroniza si hay ruido en el puerto. Las capturas salen en PNG
comprimido, codificado en el hilo del puente para no frenar la
interfaz. Una pantalla de 720×1560 ocupa unos 200–400 KB.

## Primera vez en Ubuntu

```sh
cargo build --release -p asteroid-bridge --bin asteroid-ctl
./target/release/asteroid-ctl udev      # muestra la regla
sudo cp tools/galaxy-m11/99-asteroid-bridge.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger
```

La regla da acceso al puerto sin root, crea `/dev/asteroid` y
aparta a ModemManager, que si no mandaría órdenes AT al conectar.

## Órdenes

```text
asteroid-ctl detect                  qué hay conectado (usb / local)
asteroid-ctl wait [seg]              espera a que el móvil conteste
asteroid-ctl hello                   sistema, pantalla, app en primer plano, batería
asteroid-ctl shot captura.png        captura de pantalla
asteroid-ctl tap X Y                 toque (píxeles de pantalla)
asteroid-ctl longpress X Y [ms]      mantener (inicio mantenido = recientes)
asteroid-ctl swipe X1 Y1 X2 Y2 [ms]  deslizar (cajón, scroll, cortina)
asteroid-ctl key back|home|menu|power
asteroid-ctl text "hola"             teclear en el campo con foco
asteroid-ctl apps                    apps instaladas
asteroid-ctl launch PAQUETE          abrir app: ciclo onCreate..onResume y primer fotograma
asteroid-ctl bench PAQUETE [N]       N aperturas (frío y caliente), media/mín/máx
asteroid-ctl launches                todas las aperturas medidas
asteroid-ctl perf                    fotogramas (media, p50, p95, máx, >16 ms), memoria, CPU, objetos Java
asteroid-ctl log [N] | errors [N]    log del init y del framework / solo errores
asteroid-ctl watch [seg]             muestra los errores nuevos según aparecen
asteroid-ctl tree                    árbol de vistas de la ventana
asteroid-ctl threads                 hilos Java de la VM
asteroid-ctl ping                    latencia del puente
asteroid-ctl sample [ms]             qué ejecuta el hilo de la interfaz (funciona aunque esté colgado)
asteroid-ctl --target usb mountsuper  inventario de cámara del M11 con init v40
asteroid-ctl reboot [normal|recovery|off]   reiniciar el móvil (recovery = TWRP)
```

`--target usb|local|/dev/ttyACMx|/ruta.sock` elige destino; por
defecto, primero el móvil y si no hay, la sesión de escritorio.

### Inspección de cámara del Galaxy M11

En v40, `mountsuper` solo se ejecuta por petición expresa. No acepta
rutas ni opciones. Se atiende en el hilo del puente. El escritorio lo
rechaza. En Ubuntu se puede guardar la respuesta con
`target/release/asteroid-ctl --target usb mountsuper > camara-m11.txt 2>&1`.
Si el comando falla, el informe puede contener resultados parciales.

El init busca `PARTNAME=super` en sysfs, abre el dispositivo en lectura
y valida la geometría, las sumas SHA-256, las tablas y los tramos del
[formato LP de Android](https://android.googlesource.com/platform/system/core/+/refs/heads/main/fs_mgr/liblp/include/liblp/metadata_format.h).
Admite la ranura 0 y su copia de reserva, un solo dispositivo y tramos
lineales sin sufijos A/B. No admite snapshots. Crea un
[mapa lineal](https://docs.kernel.org/admin-guide/device-mapper/linear.html)
de solo lectura por partición y comprueba `BLKROGET`. Recorre vendor,
odm, system y product de una en una con ext4 `ro,noload,nodev,nosuid,noexec`.
El montaje se hace en el ramdisk y se retira tras leer los nombres y la
clase ELF de los candidatos. No se ejecutan ni se copian esos binarios.
El informe está limitado a 512 entradas por partición. Una lista vacía
solo indica que no hubo coincidencias en las rutas revisadas.

## Ejemplo de sesión de pruebas

```sh
asteroid-ctl wait                 # conectar el cable y esperar
asteroid-ctl bench de.steinpfeffer.rdt 5
asteroid-ctl launch com.android.calculator2
asteroid-ctl tap 600 1496         # botón menú de la barra
asteroid-ctl shot menu.png
asteroid-ctl errors
asteroid-ctl perf
```

## Estado

- Escritorio: probado de punta a punta con el Launcher Éclair:
  capturas, toques, inicio mantenido → recientes, cajón, cortina,
  texto, menú, aperturas con tiempos y `bench`.
- Puerto serie: probado con un pseudo-terminal, que usa la misma capa
  tty que `ttyGS0`: modo raw, PNG binario íntegro y ruido `AT` previo.
- **Probado en el M11 (v34)**: el gadget ACM se vincula a
  `7000000.dwc3` y Ubuntu lo ve como `/dev/ttyACM0`. El kernel de
  Samsung reescribe fabricante y producto («SAMSUNG_Android»), así
  que se reconoce por los ids `1d6b:0104`.
- (Nota original) **Sin probar en el M11 todavía.** El kernel 4.19 de Samsung debe
  traer configfs y la función ACM (Samsung la usa para su
  «SAMSUNG Mobile USB Modem»). Si falta algo, el init lo deja en
  `init.log` («puente usb no disponible: …», con la lista de UDC y
  gadgets) y el sistema arranca igual sin puente.
