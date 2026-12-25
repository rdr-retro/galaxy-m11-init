# Galaxy M11 v85 — la SIM tiene cobertura

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

- `galaxy-m11-init/src/modem.rs` enciende el módem 6 s después de montar `/vendor`, atiende su disco
  (servicio QMI 14), enciende la radio y pregunta cada 5 s por la tarjeta (11), la red (3) y la señal.
- `vm/src/phone.rs` guarda el estado común: lo usan las barras, el nombre del operador en el bloqueo
  y `TelephonyManager` (`getSimState`, `getNetworkOperatorName`, `getNetworkType`, `isNetworkRoaming`).
- El modo avión pasa el módem a bajo consumo.

## Seguridad

- Las particiones del módem (ahí está el IMEI) se abren en **solo lectura**. Lo que el módem escribe se
  guarda en memoria y se pierde al apagar. Prueba: `what_the_modem_writes_never_reaches_the_partition`.
- En el registro no se escriben operador, número, IMEI ni identificadores de la tarjeta.
- Si dos arranques seguidos no terminan de encender el módem, el siguiente va sin él (`trial`).

## Falta

PIN de la SIM, SMS, datos móviles, llamadas y la pantalla de llamada entrante.
