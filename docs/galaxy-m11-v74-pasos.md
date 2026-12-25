# Galaxy M11 v74 — una caída ya no reinicia el teléfono

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

Con la v73 el teléfono se reinició dos veces al abrir la tienda. `/proc/last_kmsg` (el
diario del arranque anterior) dice `Attempted to kill init! exitcode=0x00000005`: una
señal SIGTRAP mató el proceso 1. No era memoria (573 MB de 2,8 GB). Lo que dijo el código
nativo antes de caer solo estaba en memoria y se perdió: **la causa sigue sin saberse**.

- **`rescue.rs`**: ante SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGABRT o SIGTRAP se escribe
  `/data/android2rust/caida.txt` (librería y desplazamiento, registros, pila, últimos
  mensajes nativos), también en el diario del núcleo, y el programa se relanza en el mismo
  proceso. A la cuarta caída sin cinco minutos buenos en medio se deja morir, para que la
  actualización se descarte. El informe pasa a `caida.txt.anterior` y al registro.
- **`bionic_abi.rs`**: SIGTRAP también pasa por nuestro manejador, y cuando una app quita
  el suyo vuelve el del sistema. `signal()` hace lo mismo que `sigaction()`.
- **Métodos heredados de `java.util.concurrent`**: si una app los llama por el nombre de su
  propia clase también se dan de alta. La tienda solo abría si otra app los había pedido.
- **Reloj**: al cambiar el texto de un `TextClock` se vuelve a medir.

Probarlo en el PC como proceso 1: `A2R_PRUEBA="esperar 2;caer;esperar 1"`.
