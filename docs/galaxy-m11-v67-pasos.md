# Galaxy M11 v67 — ajustes por app

Fecha: 2026-12-24. Llega por **Ajustes > About device > Updates**.

- La **Cámara** se cerraba al abrirla si antes se había usado la Galería: las
  apps de Android 17 compartían los archivos de `SharedPreferences` con el mismo
  nombre, y las dos guardan `pref_camera_recordlocation_key` con valores
  distintos. Ahora van en `shared_prefs/<paquete>/`; la primera vez se parte de
  los antiguos, sin las claves `pref_camera_`.

La v66 fue la primera actualización real por Wi-Fi: se instaló y arrancó bien, y
el motor encontró las dos cámaras.
