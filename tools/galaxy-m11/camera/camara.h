// Entre el motor de cámara y el de dibujo: un socket por el que va la memoria
// del sensor (dma-buf), para enseñarla sin copiarla.
#pragma once
#include <stdint.h>
enum { C_BUFER = 1, C_ENSENA = 2, C_FIN = 3, C_SUELTA = 4, C_HOLA = 5 };
// C_BUFER: el `n` con su descripción (`native_handle` de gralloc) y sus ficheros.
// `sesion` cambia en cada apertura; `serie` es siempre la misma para la misma memoria. C_ENSENA: ya se puede ver. C_FIN: se acabó. C_SUELTA (vuelta): ya no se usa.
// C_HOLA (vuelta): motor de dibujo nuevo, sin nada: hay que mandárselo todo otra vez.
#define C_ENTEROS 64
struct c_mensaje { int32_t tipo, n, ancho, alto, sesion, serie, uso, ficheros, enteros, dato[C_ENTEROS]; };
