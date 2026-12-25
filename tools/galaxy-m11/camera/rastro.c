// Rastro: apunta lo que los controladores piden al sistema y lo que registran.
// Se enlaza con las pruebas; al estar en el programa principal, va delante.
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

// Callado salvo con RASTRO puesto, y nunca por la salida: por ahí contesta el motor.
static int rastro = -1;
static void di(const char *f, ...) {
    rastro = getenv("RASTRO") != NULL;
    if (!rastro) return;
    char b[600]; va_list a; va_start(a, f); int n = vsnprintf(b, sizeof b, f, a); va_end(a);
    if (n > (int)sizeof b - 1) n = sizeof b - 1;
    int e = errno; write(2, b, n); errno = e;
}
#define RET(r) if ((r) < 0 && (r) > -4096) { errno = -(r); r = -1; }
#include <sys/stat.h>
#include <dirent.h>
#include <sys/sysmacros.h>
// Sin ueventd: el nodo que falte se crea al pedirlo, con lo que diga el núcleo.
static int nodo(const char *p) {
    if (strncmp(p, "/dev/", 5) || strchr(p + 5, '/')) return 0;
    DIR *d = opendir("/sys/class"); struct dirent *e; int a, c, si = 0;
    while (!si) {
        char s[300], b[32] = ""; e = d ? readdir(d) : 0;
        snprintf(s, sizeof s, e ? "/sys/class/%s/%s/dev" : "/sys/bus/media/devices/%2$s/dev", e ? e->d_name : "", p + 5);
        int f = syscall(__NR_openat, AT_FDCWD, s, O_RDONLY, 0);
        if (f >= 0) { read(f, b, 31); close(f); if (sscanf(b, "%d:%d", &a, &c) == 2) si = !mknod(p, S_IFCHR | 0666, makedev(a, c)); }
        if (!e) break;
    }
    if (d) closedir(d);
    return si;
}
int open(const char *p, int fl, ...) {
    va_list a; va_start(a, fl); int m = va_arg(a, int); va_end(a);
    int r = syscall(__NR_openat, AT_FDCWD, p, fl | O_LARGEFILE, m);
    if (r < 0 && errno == ENOENT && nodo(p)) r = syscall(__NR_openat, AT_FDCWD, p, fl | O_LARGEFILE, m);
    di("  open %s = %d%s%s\n", p, r, r < 0 ? " " : "", r < 0 ? strerror(errno) : ""); return r;
}
int __open_2(const char *p, int fl) { return open(p, fl, 0); }
int access(const char *p, int m) { int r = syscall(__NR_faccessat, AT_FDCWD, p, m); di("  access %s = %d\n", p, r); return r; }
int ioctl(int fd, int req, ...) {
    va_list a; va_start(a, req); void *p = va_arg(a, void *); va_end(a);
#ifdef LENTO
    struct timespec x, y; clock_gettime(CLOCK_MONOTONIC, &x);
#endif
    int r = syscall(__NR_ioctl, fd, req, p);
#ifdef LENTO
    clock_gettime(CLOCK_MONOTONIC, &y); int ms = (y.tv_sec - x.tv_sec) * 1000 + (y.tv_nsec - x.tv_nsec) / 1000000;
    if (ms >= 40) dprintf(2, "  LENTO ioctl %c 0x%02x %d ms, acaba en %d, hilo %d\n", (req >> 8) & 255, req & 255, ms, (int)(y.tv_sec % 1000 * 1000 + y.tv_nsec / 1000000), gettid());
#endif
    if (r < 0) di("  ioctl fd %d %c 0x%02x tam %d = %s\n", fd, (req >> 8) & 255, req & 255, (req >> 16) & 0x3fff, strerror(errno));
    return r;
}
int __android_log_vprint(int p, const char *t, const char *f, va_list a) { char b[500]; vsnprintf(b, sizeof b, f, a); di("  log %s: %s\n", t, b); return 1; }
int __android_log_print(int p, const char *t, const char *f, ...) { va_list a; va_start(a, f); __android_log_vprint(p, t, f, a); va_end(a); return 1; }
int __android_log_write(int p, const char *t, const char *m) { di("  log %s: %s\n", t, m); return 1; }
int __android_log_buf_print(int b, int p, const char *t, const char *f, ...) { va_list a; va_start(a, f); __android_log_vprint(p, t, f, a); va_end(a); return 1; }
int property_get(const char *k, char *v, const char *d) {
    // Sin el servicio de propiedades de Android, el chip hay que decirlo aquí.
    if (!strcmp(k, "ro.board.platform") || !strcmp(k, "ro.hardware.gralloc")) d = "msm8953";
    strcpy(v, d ? d : ""); di("  prop %s -> %s\n", k, v); return strlen(v); }
// El giroscopio (solo estabiliza vídeo) necesita un servicio que aquí no hay.
int gyro_thread_start(void *t) { di("  gyro: sin servicio\n"); return 1; }
int gyro_thread_stop(void *t) { return 0; }
int gyro_thread_en_q_msg(void *t, void *m) { return 0; }
// El cliente de temperatura busca su servicio cada 5 s y cerrar la cámara
// espera a que despierte: mientras se cierra, no se duerme.
#include <time.h>
volatile int despierta;
unsigned sleep(unsigned s) {
    for (unsigned i = 0; i < s * 50; i++) { struct timespec t = { 0, 20000000 }; nanosleep(&t, 0); if (despierta) break; }
    return 0;
}
