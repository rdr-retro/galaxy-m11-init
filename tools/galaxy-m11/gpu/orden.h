// Lo que el sistema le manda al motor de dibujo, en palabras de 32 bits
// little-endian. Cada mensaje: tipo, número de bytes que siguen y los datos.
// La pareja en Rust es `crates/vm/src/record.rs`: cambian a la vez.
#pragma once
#include <stdint.h>
enum { M_TEXTURA = 1, M_BORRA = 2, M_CUADRO = 3, M_LEE = 4 };
// M_TEXTURA: id, ancho, alto, formato (0 color ARGB, 1 máscara de un byte) y píxeles.
// M_BORRA: id. M_LEE: nada. M_CUADRO: número, cuántas capas; por capa: clave
// (64 bits), cuántas órdenes y órdenes; y lo mismo, sin clave, para la pantalla.
// Una capa es una imagen del tamaño de la pantalla. Solo usa capas anteriores.
// Con la misma clave que en un fotograma reciente no se vuelve a dibujar.
enum { COLOR = 0, IMAGEN = 1, MASCARA = 2, REDONDO = 3, SOMBRA = 4, ARO = 5, LINEA = 6, CAPA = 7, CAMARA = 8 };
// CAPA: `textura` es su número; `origen` es la matriz (por columnas) que lleva
// un punto de la pantalla a uno de la capa y `dato`: traslación y opacidad.
// CAMARA: lo que ve la cámara; `textura` es el número de imagen, `origen` la
// matriz que lleva de la esquina de `destino` a la imagen (0 a 1) y `dato`
// como en CAPA. Los búferes no van por aquí: ver `../camera/camara.h`.
struct orden {
    uint32_t tipo, textura, color, opaca;  // opaca: la imagen no tiene transparencias
    float destino[4];  // x0, y0, x1, y1
    float recorte[4];  // x0, y0, x1, y1
    float origen[4];   // en píxeles de la textura; formas: su rectángulo
    float dato[4];     // radio, suavidad o grosor, opacidad, 0
    float redondo[4];  // recorte con esquinas: rectángulo
    float radio[4];    // recorte con esquinas: radio (0: sin él)
};
_Static_assert(sizeof(struct orden) == 112, "orden");
// Respuestas, por la salida estándar: tipo, bytes, datos.
enum { R_LISTO = 1, R_CUADRO = 2, R_PIXELES = 3 };
// R_CUADRO: número, microsegundos de GPU, microsegundos hasta la pantalla.
