# Galaxy M11 v73 — menos trabajo para lo mismo

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

Medido con `asteroid-ctl profile` en el teléfono mientras se abría el Reloj recién
encendido (`scr/simbolos.py` pone nombre a las muestras):

- **18,5 % en `memcmp`**: el de `musl` compara de byte en byte. El nuestro
  (`crates/galaxy-m11-init/src/compare.rs`) va de ocho en ocho.
- **`frame_fingerprint`** (≈9 %): los textos se mezclan de ocho en ocho bytes y los
  iconos de dos en dos píxeles.
- **`class_is`** creaba dos textos por clase mirada; ya no crea ninguno.
- **Variables de prueba** (`A2_…`): se buscan en el entorno una vez (`env_set!`), no en
  cada llamada.
- Buscar una vista recorre el árbol una vez, no dos.

**Arrays compactos** (`crates/vm/src/elems.rs`): cada elemento ocupaba 8 bytes; ahora, lo de
su tipo. `System.arraycopy`, `ByteBuffer` y las lecturas de `byte[]` copian de golpe.

**Fotos**: leer y grabar PNG y JPEG desde un hilo de la app suelta el turno (`blocking`):
la pantalla sigue viva mientras.
