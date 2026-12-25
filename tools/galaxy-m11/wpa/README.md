# wpa_supplicant para el M11

`crates/galaxy-m11-init/assets/wpa_supplicant` es wpa_supplicant 2.11
(https://w1.fi, licencia BSD) enlazado de forma estática con libnl 3.11
(https://github.com/thom311/libnl, LGPL-2.1), sin cambios en el código de
ninguno de los dos. `build.sh` lo vuelve a generar: espera los dos paquetes
descomprimidos en su carpeta de trabajo y `zig cc` como compilador, así que se
puede enlazar con otra versión de libnl.

Usa TLS interno: sirve para redes abiertas y WPA2 con contraseña. No para las
que solo admiten WPA3, ni para las de empresa.
