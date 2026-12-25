// La pantalla del M11: memoria de gralloc1 que pinta la GPU y lee el panel
// (MDSS). Las estructuras son las públicas de AOSP y del núcleo de Qualcomm.
#pragma once
#include <signal.h>
typedef struct { int version, fds, ints, data[]; } mango;
struct hw_module { uint32_t tag; uint16_t ver, hal; const char *id, *name, *author; struct { int (*open)(const struct hw_module *, const char *, void **); } *methods; void *dso; uint32_t reserved[25]; };
struct hw_device { uint32_t tag, version; struct hw_module *module; uint32_t reserved[12]; int (*close)(void *); };
struct gralloc1 { struct hw_device common; void (*caps)(struct gralloc1 *, uint32_t *, int32_t *); void *(*fn)(struct gralloc1 *, int32_t); };
enum { CREA = 2, CONSUME = 4, TAMANO = 5, FORMATO = 6, PRODUCE = 7, PASO = 13, RESERVA = 14 };
struct ref { int magic, version; void *res[4]; void (*inc)(void *), (*dec)(void *); };
struct anwb { struct ref common; int w, h, stride, format, usage_old; uintptr_t layers; void *res[1]; const mango *handle; uint64_t usage; void *proc[8 - sizeof(uint64_t) / sizeof(void *)]; };
struct plano { int fd; uint32_t offset, stride; };
struct lbuf { uint32_t w, h, format; struct plano planes[4]; uint32_t count, numer, denom; int fence; uint32_t reserved; };
struct rect { uint32_t x, y, w, h; };
struct capa { uint32_t flags, pipe; uint8_t hd, vd, alpha; uint16_t z; uint32_t transp, bg; int blend, space; struct rect src, dst; void *scale; struct lbuf buf; void *pp; int error; uint32_t reserved[6]; };
struct salida { uint32_t flags, wb; struct lbuf buf; uint32_t reserved[6]; };
struct entrega { uint32_t version, flags; int release; struct rect left, right; struct capa *layers; uint32_t count; void *out; int retire; uint32_t reserved[6]; };
_Static_assert(sizeof(struct salida) == 112 && sizeof(void *) == 4, "estructuras del núcleo, 32 bits");
#define ATOMIC_COMMIT _IOWR('S', 128, void *)
#define TUBERIA 8 /* RGB0 */
#define RGBA_8888 13

static int fb0 = -1, fd_buf[BUFFERS]; static uint32_t paso;
static void nada(void *p) { (void)p; }

static void abre_panel(EGLDisplay d, void *egl) {
    void *hw = dlopen("libhardware.so", RTLD_NOW); if (!hw) fin(dlerror());
    int (*get)(const char *, struct hw_module **) = dlsym(hw, "hw_get_module"); struct hw_module *m = 0; struct gralloc1 *g = 0;
    if (!get || get("gralloc", &m) || m->ver != 0x100 || m->methods->open(m, "gralloc", (void **)&g) || !g) fin("sin gralloc1");
    int32_t (*crea)(void *, uint64_t *) = g->fn(g, CREA), (*tam)(void *, uint64_t, uint32_t, uint32_t) = g->fn(g, TAMANO), (*fmt)(void *, uint64_t, int32_t) = g->fn(g, FORMATO),
        (*prod)(void *, uint64_t, uint64_t) = g->fn(g, PRODUCE), (*cons)(void *, uint64_t, uint64_t) = g->fn(g, CONSUME),
        (*reserva)(void *, uint32_t, const uint64_t *, const mango **) = g->fn(g, RESERVA), (*ancho)(void *, const mango *, uint32_t *) = g->fn(g, PASO);
    if (!crea || !tam || !fmt || !prod || !cons || !reserva || !ancho) fin("gralloc1 incompleto");
    void *(*de)(const char *) = dlsym(egl, "eglGetProcAddress");
    PFNEGLCREATEIMAGEKHRPROC mk = de("eglCreateImageKHR"); PFNGLEGLIMAGETARGETTEXTURE2DOESPROC pon = de("glEGLImageTargetTexture2DOES");
    if (!mk || !pon) fin("sin EGLImage");
    for (int i = 0; i < BUFFERS; i++) {
        uint64_t ds = 0; const mango *h = 0; const uint64_t uso = 0x200 | 0x100 | 0x800; // dibujar, textura, pantalla
        crea(g, &ds); tam(g, ds, W, H); fmt(g, ds, 1); prod(g, ds, uso); cons(g, ds, uso); reserva(g, 1, &ds, &h);
        if (!h || h->fds < 1 || ancho(g, h, &paso)) fin("sin memoria de pantalla");
        fd_buf[i] = h->data[0];
        struct anwb *b = calloc(1, sizeof *b);
        *b = (struct anwb){ .common = { '_' << 24 | 'b' << 16 | 'f' << 8 | 'r', sizeof *b, { 0 }, nada, nada }, .w = W, .h = H, .stride = paso, .format = 1, .usage_old = uso, .usage = uso, .layers = 1, .handle = h };
        EGLImageKHR im = mk(d, 0, EGL_NATIVE_BUFFER_ANDROID, (EGLClientBuffer)b, 0); if (!im) fin("EGLImage");
        crea_textura(tex_lienzo[i], GL_LINEAR); pon(GL_TEXTURE_2D, im);
    }
    if ((fb0 = open("/dev/fb0", O_RDWR | O_CLOEXEC)) < 0 && (fb0 = open("/dev/graphics/fb0", O_RDWR | O_CLOEXEC)) < 0) fin("sin fb0");
}

/// Vuelve cuando el panel ha tomado el fotograma.
static int ensena(int i) {
    struct capa l = { .pipe = TUBERIA, .alpha = 255, .transp = 0xffffffff, .blend = 1, .src = { 0, 0, W, H }, .dst = { 0, 0, W, H },
        .buf = { .w = paso, .h = H, .format = RGBA_8888, .planes = { { fd_buf[i], 0, paso * 4 } }, .count = 1, .fence = -1 } };
    // Sin capa de salida el núcleo de Samsung falla en su ruta de 32 bits.
    struct salida s = { .buf = { .planes = { { .fd = -1 } }, .fence = -1 } };
    struct entrega q = { .version = 0x10000, .flags = 2, .release = -1, .retire = -1, .layers = &l, .count = 1, .out = &s };
    int r = ioctl(fb0, ATOMIC_COMMIT, &q) ? errno : 0;
    if (q.release >= 0) close(q.release);
    if (q.retire >= 0) close(q.retire);
    return r;
}
