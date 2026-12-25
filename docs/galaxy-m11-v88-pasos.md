# Galaxy M11 v88 — voz y colgar

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

- **Voz.** Los mandos de la llamada (`Voice Topology Disable`, `Voice Tx Mute`…) son de solo escritura. `set()` se
  rendía al no poder leerlos, así que en la v87 el filtro no se quitaba y el DSP rechazaba la sesión.
- **Colgar.** En la v87 el módem rechazó `0x21` con el error 41 (llamada desconocida), sin causa aclarada; en una
  prueba aparte la misma orden funcionó. Si la rechaza, se manda `0x31` con 8 (terminar todas).
  El registro dice ahora qué llamada y qué orden.

## Comprobado

En el móvil, el mismo `sound.rs` abre la sesión sin errores del DSP (sin llamada).

## Falta

Oír la voz en los dos sentidos y colgar en una llamada real. La figura de la llamada va a 51 fps.
