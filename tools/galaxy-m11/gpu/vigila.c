// vigila MOTOR FOTOGRAMA... : arranca el motor tal cual va en el sistema, con
// sus tubos, y comprueba lo que contesta a fotogramas grabados.
#include <errno.h>
#include <poll.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#include "orden.h"
static int va, viene;
static void mal(const char *q) { printf("MAL: %s\n", q); fflush(stdout); _exit(1); }
static double ms(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }
static void lee(void *a, size_t n) {
    for (char *p = a; n;) {
        struct pollfd f = { viene, POLLIN, 0 }; if (poll(&f, 1, 20000) <= 0) mal("no responde");
        ssize_t r = read(viene, p, n); if (r <= 0) mal("se ha cerrado"); p += r; n -= r;
    }
}
static char *contesta(uint32_t tipo, uint32_t *n) {
    uint32_t c[2]; lee(c, 8);
    if (c[0] != tipo || c[1] > 64u << 20) { printf("esperaba %u y llega %u, %u\n", tipo, c[0], c[1]); mal("respuesta inesperada"); }
    char *b = malloc(c[1] + 1); lee(b, c[1]); *n = c[1]; return b;
}
static void manda(const char *p, size_t n) { while (n) { ssize_t r = write(va, p, n); if (r <= 0) mal("no admite más"); p += r; n -= r; } }
int main(int argc, char **argv) {
    int a[2], b[2]; if (argc < 3 || pipe(a) || pipe(b)) mal("uso");
    chmod(argv[1], 0700);
    if (!fork()) { dup2(a[0], 0); dup2(b[1], 1); close(a[1]); close(b[0]); execl(argv[1], argv[1], "720", "1560", NULL); _exit(127); }
    close(a[0]); close(b[1]); va = a[1]; viene = b[0];
    uint32_t n; double t = ms(); contesta(R_LISTO, &n); printf("listo en %.0f ms\n", ms() - t);
    for (int i = 2; i < argc; i++) {
        FILE *f = fopen(argv[i], "rb"); if (!f) mal(argv[i]);
        fseek(f, 0, SEEK_END); size_t tam = ftell(f); rewind(f); char *todo = malloc(tam); if (fread(todo, 1, tam, f) != tam) mal("lectura"); fclose(f);
        size_t cuadro = 0, largo = 0;
        for (size_t k = 0; k + 8 <= tam;) { uint32_t *m = (void *)(todo + k); if (m[0] == M_CUADRO) { cuadro = k; largo = 8 + m[1]; } k += 8 + m[1]; }
        if (!largo) mal("sin fotograma");
        manda(todo, tam); uint32_t *r = (void *)contesta(R_CUADRO, &n); if (r[3]) mal(strerror(r[3]));
        double ini = ms(), gpu = 0; enum { VECES = 180 };
        for (int v = 0; v < VECES; v++) { manda(todo + cuadro, largo); r = (void *)contesta(R_CUADRO, &n); if (r[3]) mal(strerror(r[3])); gpu += r[1]; free(r); }
        ini = ms() - ini;
        uint32_t lee_[2] = { M_LEE, 0 }; manda((void *)lee_, 8); uint32_t *p = (void *)contesta(R_PIXELES, &n);
        int cambia = 0; for (uint32_t k = 1; k < n / 4; k++) cambia += p[k] != p[k - 1];
        printf("%s: %.1f fps, GPU %.2f ms, %u px, %d cambios\n", strrchr(argv[i], '/') ? strrchr(argv[i], '/') + 1 : argv[i], VECES * 1e3 / ini, gpu / VECES / 1e3, n / 4, cambia);
        if (n != 720 * 1560 * 4 || cambia < 1000) mal("imagen vacía");
        free(p); free(todo);
    }
    puts("TODO BIEN"); return 0;
}
