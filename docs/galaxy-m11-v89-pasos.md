# Galaxy M11 v89 — botones de la llamada

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

- `CallButton` (app de bloqueo) es el botón de Material 3 Expressive: redondo, y con muelle a cuadrado al pulsarlo o
  activarlo. Lo usan los cuatro mandos, el de colgar y las teclas.
- La app usa `AudioManager`: `setMicrophoneMute`, `setSpeakerphoneOn` y `setParameters("call_hold=1" | "call_tone=5")`.
  Solo la pantalla de llamada puede cambiarlos (`Vm::call_audio`).
- `modem.rs`: tonos con `0x28`, retener y recuperar con `0x31` valor 3. Las teclas no van al registro.
- `sound.rs`: la línea de la llamada y sus extremos son caminos aparte, para pasar de auricular a altavoz sin cortar.
- Fondo mate al azar, sin repetir el anterior. `setStatusBarColor` opaco se respeta también en el bloqueo.
- **Seguridad:** al rehacerse la pantalla de bloqueo por un cambio de tema, el sistema la daba por cerrada.
- `LinearLayout` horizontal: los márgenes de todos los hijos con peso se restan antes de repartir.

## Comprobado

En el móvil, sin llamada: altavoz, auricular y silencio cambian sin error con la voz abierta. En el PC: la prueba
`a_call_opens_over_anything_and_goes_away` pulsa cada botón.

## Falta

Probar en una llamada real el altavoz, los tonos y retener. Con altavoz el otro puede oír su eco: no hay cancelador.
No se encontró sensor de proximidad entre los dispositivos de entrada: la pantalla sigue encendida junto a la cara.
