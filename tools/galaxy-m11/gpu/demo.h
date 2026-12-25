// Escena parecida a un escritorio, en movimiento: para medir en el móvil.
#include <math.h>
static void demo_manda(int f, uint32_t t, const void *a, uint32_t n, const void *b, uint32_t k) {
    uint32_t c[2] = { t, n + k }; const void *v[] = { c, a, b }; uint32_t l[] = { 8, n, k };
    for (int i = 0; i < 3; i++) for (uint32_t w = 0; w < l[i];) { ssize_t r = write(f, (char *)v[i] + w, l[i] - w); if (r <= 0) _exit(0); w += r; }
}
static struct orden pon(uint32_t tipo, uint32_t tex, uint32_t color, float x, float y, float w, float h) {
    return (struct orden){ .tipo = tipo, .textura = tex, .color = color, .destino = { x, y, x + w, y + h }, .recorte = { 0, 0, W, H }, .origen = { 0, 0, w, h }, .dato = { 0, 0, 1, 0 } };
}
static void demo(int f) {
    uint32_t *p = malloc(W * H * 4);
    for (int i = 0; i < W * H; i++) p[i] = 0xff000000 | (i / W * 160 / H + 40) << 8 | (200 - i / W * 60 / H);
    uint32_t t[4] = { 1, W, H, 0 }; demo_manda(f, M_TEXTURA, t, 16, p, W * H * 4);
    for (uint32_t k = 0; k < 24; k++) {
        for (int i = 0; i < 112 * 112; i++) p[i] = hypot(i % 112 - 55.5, i / 112 - 55.5) < 55 ? 0xff000000 | (k * 40503u * 257u & 0xffffff) : 0;
        uint32_t a[4] = { 10 + k, 112, 112, 0 }; demo_manda(f, M_TEXTURA, a, 16, p, 112 * 112 * 4);
        unsigned char *q = (void *)p; for (int i = 0; i < 140 * 34; i++) q[i] = (i % 140 / 6 + i / 140 / 9) % 2 ? 255 : 0;
        uint32_t b[4] = { 50 + k, 140, 34, 1 }; demo_manda(f, M_TEXTURA, b, 16, p, 140 * 34);
    }
    for (uint32_t n = 0; n < 240; n++) {
        struct orden o[128]; int k = 0; float s = roundf(sinf(n * .06f) * 180);
        o[k] = pon(IMAGEN, 1, 0, 0, 0, W, H); o[k++].opaca = 1;
        for (int c = 0; c < 6; c++) {
            float y = 60 + c * 240 + s;
            struct orden z = pon(SOMBRA, 0, 0x48000000, 10, y - 20, 700, 250); z.origen[0] = 32; z.origen[1] = y + 5; z.origen[2] = 688; z.origen[3] = y + 215; z.dato[0] = 40; z.dato[1] = 12; o[k++] = z;
            z = pon(REDONDO, 0, 0xe0ffffff, 31, y - 1, 658, 212); z.origen[0] = 32; z.origen[1] = y; z.origen[2] = 688; z.origen[3] = y + 210; z.dato[0] = 40; o[k++] = z;
            for (int i = 0; i < 4; i++) { o[k++] = pon(IMAGEN, 10 + c * 4 + i, 0, 60 + i * 160, y + 20, 112, 112); o[k++] = pon(MASCARA, 50 + c * 4 + i, 0xff202020, 46 + i * 160, y + 150, 140, 34); }
        }
        uint32_t c[3] = { n, 0, k }; demo_manda(f, M_CUADRO, c, 12, o, k * sizeof *o);
    }
    _exit(0);
}
/// Un fotograma grabado (`comparar` del init), 240 veces: imágenes una vez.
static void demo_repite(int f, const char *ruta) {
    FILE *g = fopen(ruta, "rb"); uint32_t c[2]; char *b = 0;
    if (!g) _exit(1);
    while (fread(c, 8, 1, g) == 1) {
        b = realloc(b, c[1]); if (!b || fread(b, 1, c[1], g) != c[1]) _exit(1);
        for (int i = 0; i < (c[0] == M_CUADRO ? 240 : 1); i++) demo_manda(f, c[0], b, c[1], 0, 0);
    }
    _exit(0);
}
