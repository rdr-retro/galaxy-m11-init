# Galaxy M11 v84 — la batería no se despista del cargador

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

El icono dejaba de estar verde con el cable puesto. En `battery/online` Samsung escribe el tipo de cable
(1 ninguno, 4 USB…), y solo se aceptaba un 1: al llenarse la batería o hacer el chip una pausa parecía
desenchufado. `charger_connected` interpreta ese número y mira también los demás cargadores. Con cable,
el icono es siempre el de carga. Prueba: `bateria_real_desde_power_supply`.

## Radio: primeras pruebas (aún no está en el sistema)

En `tools/galaxy-m11/radio` están los dos programas de prueba, que no imprimen datos personales:

- `bluetooth.c`: el chip contesta por `smd3` (órdenes) y `smd2` (datos) y encuentra aparatos.
- `modem.c`: enciende el módem y lee el estado de la SIM. Las particiones con el IMEI se abren en solo
  lectura; lo que el módem escribe se queda en memoria.
