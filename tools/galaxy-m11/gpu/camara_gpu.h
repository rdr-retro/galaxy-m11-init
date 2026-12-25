// La imagen de la cámara, sin copiarla: sus búferes llegan por un socket desde
// el motor de cámara (`../camera/camara.h`) y se usan como textura.
#include <GLES2/gl2ext.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include "../camera/camara.h"
#define C_BUFERES 8
// ANativeWindowBuffer, tal como lo espera el controlador.
struct ventana { int magia, version; void *res[4]; void (*suma)(void *), (*resta)(void *); int ancho, alto, paso, formato, uso, capas; void *r1; const void *asa; uint64_t uso64; void *r2[8 - 8 / sizeof(void *)]; };
_Static_assert(sizeof(void *) != 4 || sizeof(struct ventana) == 96, "ANativeWindowBuffer");
struct c_bufer { struct ventana v; int *asa; EGLImageKHR img; GLuint tex; int sesion, serie; struct c_bufer *sig; };
// El controlador se cae un rato después de `eglDestroyImage` con estos búferes,
// se llame cuando se llame (`caida.h` lo repite). Por eso no se destruyen: el
// motor de cámara guarda los suyos y aquí se reconocen por su número de serie.
static struct c_bufer *c_buf[C_BUFERES], *c_todos;
static int c_fd = -1, c_ve = -1, c_viejos[C_BUFERES], c_viejos_n; static EGLDisplay c_d;
static PFNEGLCREATEIMAGEKHRPROC c_crea; static PFNEGLDESTROYIMAGEKHRPROC c_rompe; static PFNGLEGLIMAGETARGETTEXTURE2DOESPROC c_pega;
static void c_nada(void *b) { (void)b; }

static void camara_abre(void *egl, EGLDisplay d) {
    const char *s = getenv("A2R_CAMARA"); if (!s) return;
    __typeof__(&eglGetProcAddress) da = (__typeof__(&eglGetProcAddress))dlsym(egl, "eglGetProcAddress"); if (!da) return;
    c_crea = (void *)da("eglCreateImageKHR"); c_rompe = (void *)da("eglDestroyImageKHR"); c_pega = (void *)da("glEGLImageTargetTexture2DOES"); c_d = d;
    if (c_crea && c_rompe && c_pega) c_fd = atoi(s);
    // Si este motor sustituye a otro, la cámara puede estar ya en marcha.
    if (c_fd >= 0) { struct c_mensaje m = { .tipo = C_HOLA }; send(c_fd, &m, sizeof m, MSG_DONTWAIT | MSG_NOSIGNAL); }
}
static void c_dile(int tipo, int n, int sesion) { struct c_mensaje m = { .tipo = tipo, .n = n, .sesion = sesion }; send(c_fd, &m, sizeof m, MSG_DONTWAIT | MSG_NOSIGNAL); }
static void c_suelta(int n) { if (c_buf[n]) c_dile(C_SUELTA, n, c_buf[n]->sesion); }
static void c_mete(const struct c_mensaje *m, const int *fd) {
    int f = m->ficheros, e = m->enteros;
    for (struct c_bufer *b = c_todos; b; b = b->sig) if (b->serie == m->serie) {
        for (int i = 0; i < f; i++) close(fd[i]);
        b->sesion = m->sesion; c_buf[m->n] = b; return;
    }
    struct c_bufer *b = calloc(1, sizeof *b); if (!b || !(b->asa = calloc(3 + f + e, sizeof(int)))) { free(b); for (int i = 0; i < f; i++) close(fd[i]); return; }
    c_buf[m->n] = b; b->sesion = m->sesion; b->serie = m->serie; b->sig = c_todos; c_todos = b;
    b->asa[0] = 12; b->asa[1] = f; b->asa[2] = e; memcpy(b->asa + 3, fd, f * sizeof(int)); memcpy(b->asa + 3 + f, m->dato, e * sizeof(int));
    // El asa lleva direcciones del otro programa: aquí, las nuestras.
    int *z = b->asa + 3 + f;
    for (int i = 0; i < 2 && i < f; i++) {
        off_t t = lseek(fd[i], 0, SEEK_END); size_t cabe = t > 0 ? t : i ? 4096 : e > 13 ? z[13] : 0;
        void *a = mmap(0, cabe, PROT_READ | PROT_WRITE, MAP_SHARED, fd[i], 0);
        if (a == MAP_FAILED) { fprintf(stderr, "motor: cámara: memoria %d: %s\n", i, strerror(errno)); a = 0; }
        if (e > 17 + 2 * i) { z[16 + 2 * i] = (int)(intptr_t)a; z[17 + 2 * i] = 0; }
    }
    b->v = (struct ventana){ .magia = 0x5f626672, .version = sizeof(struct ventana), .suma = c_nada, .resta = c_nada, .ancho = m->ancho, .alto = m->alto,
        .paso = e > 2 && z[2] >= m->ancho ? z[2] : m->ancho, .formato = e > 6 ? z[6] : 0x113, .uso = e > 11 ? z[11] : m->uso, .capas = 1, .asa = b->asa };
    b->v.uso64 = b->v.uso;
    const EGLint q[] = { EGL_IMAGE_PRESERVED_KHR, EGL_TRUE, EGL_NONE };
    b->img = c_crea(c_d, EGL_NO_CONTEXT, 0x3140 /* EGL_NATIVE_BUFFER_ANDROID */, (EGLClientBuffer)&b->v, q);
    if (!b->img) { fprintf(stderr, "motor: cámara: la GPU no admite el búfer %d\n", m->n); return; }
    p_glGenTextures(1, &b->tex); p_glBindTexture(GL_TEXTURE_EXTERNAL_OES, b->tex);
    for (int i = 0; i < 4; i++) p_glTexParameteri(GL_TEXTURE_EXTERNAL_OES, (GLenum[]){ GL_TEXTURE_MIN_FILTER, GL_TEXTURE_MAG_FILTER, GL_TEXTURE_WRAP_S, GL_TEXTURE_WRAP_T }[i], i < 2 ? GL_LINEAR : GL_CLAMP_TO_EDGE);
    c_pega(GL_TEXTURE_EXTERNAL_OES, b->img);
}
/// Antes de dibujar: se queda con la última imagen que haya llegado.
static void camara_mira(void) {
    struct c_mensaje m;
    while (c_fd >= 0) {
        struct iovec v = { &m, sizeof m }; union { struct cmsghdr h; char b[CMSG_SPACE(4 * sizeof(int))]; } c; int fd[4], n = 0;
        struct msghdr h = { .msg_iov = &v, .msg_iovlen = 1, .msg_control = &c, .msg_controllen = sizeof c };
        if (recvmsg(c_fd, &h, MSG_DONTWAIT | MSG_CMSG_CLOEXEC) != sizeof m) break;
        struct cmsghdr *x = CMSG_FIRSTHDR(&h);
        if (x && x->cmsg_type == SCM_RIGHTS) { n = (x->cmsg_len - CMSG_LEN(0)) / sizeof(int); memcpy(fd, CMSG_DATA(x), n * sizeof(int)); }
        int bien = m.n >= 0 && m.n < C_BUFERES;
        if (m.tipo == C_BUFER && bien && n && n == m.ficheros && m.enteros >= 0 && m.enteros <= C_ENTEROS) {
            c_mete(&m, fd);
        } else {
            for (int i = 0; i < n; i++) close(fd[i]);
            if (m.tipo == C_ENSENA && bien && c_buf[m.n] && c_buf[m.n]->sesion == m.sesion) {
                if (c_ve >= 0 && c_ve != m.n && c_viejos_n < C_BUFERES) c_viejos[c_viejos_n++] = c_ve;
                c_ve = m.n;
            } else if (m.tipo == C_FIN) { memset(c_buf, 0, sizeof c_buf); c_ve = -1; c_viejos_n = 0; }
        }
    }
}
/// Con el dibujo terminado: los anteriores vuelven a la cámara.
static void camara_devuelve(void) { while (c_viejos_n) c_suelta(c_viejos[--c_viejos_n]); }
static GLuint camara_textura(void) { return c_ve >= 0 && c_buf[c_ve] ? c_buf[c_ve]->tex : 0; }
