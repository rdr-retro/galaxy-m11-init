// La GPU pinta en memoria que lee la pantalla: sin copias de la CPU.
// 180 fotogramas con una barra que se mueve; al final se devuelve la pantalla.
#include <dlfcn.h>
#include <signal.h>
#include <ucontext.h>
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <time.h>
#include <unistd.h>
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES3/gl3.h>
#include <GLES2/gl2ext.h>
#define W 720
#define H 1560
#define N 3
static double ms(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }

// --- libhardware / gralloc1 (AOSP) ---
struct hw_module { uint32_t tag; uint16_t ver, hal; const char *id, *name, *author; struct { int (*open)(const struct hw_module *, const char *, void **); } *methods; void *dso; uint32_t reserved[25]; };
struct hw_device { uint32_t tag, version; struct hw_module *module; uint32_t reserved[12]; int (*close)(void *); };
struct gralloc1 { struct hw_device common; void (*caps)(struct gralloc1 *, uint32_t *, int32_t *); void *(*fn)(struct gralloc1 *, int32_t); };
typedef struct { int version, fds, ints, data[]; } handle_t;
enum { ALLOC = 14, CREATE_DESC = 2, SET_CONSUMER = 4, SET_DIM = 5, SET_FORMAT = 6, SET_PRODUCER = 7, GET_STRIDE = 13 };

// --- system/window.h ---
struct ref { int magic, version; void *res[4]; void (*inc)(void *), (*dec)(void *); };
struct anwb { struct ref common; int w, h, stride, format, usage_old; uintptr_t layers; void *res[1]; const handle_t *handle; uint64_t usage; void *proc[8 - sizeof(uint64_t) / sizeof(void *)]; };
static void nada(void *p) {}

// --- msm_mdp_ext.h ---
struct plane { int fd; uint32_t offset, stride; };
struct lbuf { uint32_t w, h, format; struct plane planes[4]; uint32_t count, numer, denom; int fence; uint32_t reserved; };
struct rect { uint32_t x, y, w, h; };
struct layer { uint32_t flags, pipe; uint8_t hd, vd, alpha; uint16_t z; uint32_t transp, bg; int blend, space; struct rect src, dst; void *scale; struct lbuf buf; void *pp; int error; uint32_t reserved[6]; };
struct salida { uint32_t flags, wb; struct lbuf buf; uint32_t reserved[6]; };
struct commit { uint32_t version, flags; int release; struct rect left, right; struct layer *layers; uint32_t count; void *out; int retire; uint32_t reserved[6]; };
#define ATOMIC_COMMIT _IOWR('S', 128, void *)

static void cae(int n, siginfo_t *i, void *u) {
    ucontext_t *c = u; Dl_info a = { 0 }, b = { 0 }; dladdr((void *)c->uc_mcontext.arm_pc, &a); dladdr((void *)c->uc_mcontext.arm_lr, &b);
    printf("cae: dir %p pc %s+0x%lx %s lr %s+0x%lx %s\n", i->si_addr, a.dli_fname, c->uc_mcontext.arm_pc - (unsigned long)a.dli_fbase, a.dli_sname, b.dli_fname, c->uc_mcontext.arm_lr - (unsigned long)b.dli_fbase, b.dli_sname);
    _exit(3);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    struct sigaction sa = { .sa_sigaction = cae, .sa_flags = SA_SIGINFO }; sigaction(SIGSEGV, &sa, 0); sigaction(SIGBUS, &sa, 0);
    uint32_t pipe = argc > 1 ? strtoul(argv[1], 0, 0) : 8; int cuadros = argc > 2 ? atoi(argv[2]) : 180;
    void *egl = dlopen("libEGL_adreno.so", RTLD_NOW | RTLD_GLOBAL), *gl = dlopen("libGLESv2_adreno.so", RTLD_NOW | RTLD_GLOBAL), *hw = dlopen("libhardware.so", RTLD_NOW);
    if (!egl || !gl || !hw) { printf("no carga: %s\n", dlerror()); return 1; }
#define E(n) __typeof__(&n) p_##n = (__typeof__(&n))dlsym(egl, #n);
#define G(n) __typeof__(&n) p_##n = (__typeof__(&n))dlsym(gl, #n); if (!p_##n) printf("falta %s\n", #n);
    E(eglGetDisplay) E(eglInitialize) E(eglChooseConfig) E(eglCreateContext) E(eglMakeCurrent) E(eglGetError) E(eglGetProcAddress)
    G(glGenTextures) G(glBindTexture) G(glGenFramebuffers) G(glBindFramebuffer) G(glFramebufferTexture2D) G(glCheckFramebufferStatus) G(glViewport) G(glClearColor) G(glClear) G(glScissor) G(glEnable) G(glDisable) G(glFinish) G(glFlush)
    EGLDisplay d = p_eglGetDisplay(EGL_DEFAULT_DISPLAY); if (!p_eglInitialize(d, 0, 0)) { printf("init 0x%x\n", p_eglGetError()); return 1; }
    EGLint ca[] = { EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT_KHR, EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_ALPHA_SIZE, 8, EGL_NONE }, n = 0, xa[] = { EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE };
    EGLConfig c; p_eglChooseConfig(d, ca, &c, 1, &n);
    EGLContext x = p_eglCreateContext(d, c, 0, xa); if (!p_eglMakeCurrent(d, 0, 0, x)) { printf("current 0x%x\n", p_eglGetError()); return 1; }
    PFNEGLCREATEIMAGEKHRPROC mk = (void *)p_eglGetProcAddress("eglCreateImageKHR"); PFNGLEGLIMAGETARGETTEXTURE2DOESPROC to = (void *)p_eglGetProcAddress("glEGLImageTargetTexture2DOES");

    int (*get)(const char *, struct hw_module **) = dlsym(hw, "hw_get_module"); struct hw_module *m = 0; struct gralloc1 *g = 0;
    int r = get("gralloc", &m); if (r) { printf("gralloc %d\n", r); return 1; }
    printf("gralloc %s version 0x%x\n", m->name, m->ver);
    r = m->methods->open(m, "gralloc", (void **)&g); if (r || !g) { printf("gralloc open %d\n", r); return 1; }
    int32_t (*crear)(void *, uint64_t *) = g->fn(g, CREATE_DESC), (*dim)(void *, uint64_t, uint32_t, uint32_t) = g->fn(g, SET_DIM), (*fmt)(void *, uint64_t, int32_t) = g->fn(g, SET_FORMAT),
        (*prod)(void *, uint64_t, uint64_t) = g->fn(g, SET_PRODUCER), (*cons)(void *, uint64_t, uint64_t) = g->fn(g, SET_CONSUMER), (*alloc)(void *, uint32_t, const uint64_t *, const handle_t **) = g->fn(g, ALLOC),
        (*stride)(void *, const handle_t *, uint32_t *) = g->fn(g, GET_STRIDE);
    if (!crear || !dim || !fmt || !prod || !cons || !alloc || !stride) { printf("faltan funciones de gralloc1\n"); return 1; }
    GLuint tex[N], fb[N]; int fd[N]; uint32_t st = 0; p_glGenTextures(N, tex); p_glGenFramebuffers(N, fb);
    for (int i = 0; i < N; i++) {
        uint64_t ds = 0; const handle_t *h = 0; const uint64_t uso = 0x200 | 0x100 | 0x800; // dibujar, textura, pantalla
        int a = crear(g, &ds), b = dim(g, ds, W, H), e = fmt(g, ds, 1), f = prod(g, ds, uso), k = cons(g, ds, uso), l = alloc(g, 1, &ds, &h);
        if (!h) { printf("reserva: %d %d %d %d %d %d\n", a, b, e, f, k, l); return 1; }
        stride(g, h, &st); fd[i] = h->data[0];
        if (!i) printf("buffer: fd %d, %d fds, %d enteros, stride %u, reserva %d\n", fd[i], h->fds, h->ints, st, l);
        struct anwb *b_ = calloc(1, sizeof *b_);
        b_->common.magic = '_' << 24 | 'b' << 16 | 'f' << 8 | 'r'; b_->common.version = sizeof *b_; b_->common.inc = b_->common.dec = nada;
        b_->w = W; b_->h = H; b_->stride = st; b_->format = 1; b_->usage_old = uso; b_->usage = uso; b_->layers = 1; b_->handle = h;
        EGLImageKHR im = mk(d, 0, EGL_NATIVE_BUFFER_ANDROID, (EGLClientBuffer)b_, 0);
        if (!im) { printf("EGLImage 0x%x\n", p_eglGetError()); return 1; }
        p_glBindTexture(GL_TEXTURE_2D, tex[i]); to(GL_TEXTURE_2D, im);
        p_glBindFramebuffer(GL_FRAMEBUFFER, fb[i]); p_glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex[i], 0);
        if (!i) printf("lienzo de pantalla 0x%x\n", p_glCheckFramebufferStatus(GL_FRAMEBUFFER));
    }
    int s = open("/dev/fb0", O_RDWR); if (s < 0) { s = open("/dev/graphics/fb0", O_RDWR); } if (s < 0) { printf("fb0: %s\n", strerror(errno)); return 1; }
    // El núcleo de Samsung falla en 32 bits si no se le da una capa de salida.
    struct salida sal = { .buf = { .planes = { { .fd = -1 } }, .fence = -1 } };
    double t0 = ms(), gpu = 0, peor = 0, antes = t0; int malas = 0;
    for (int k = 0; k < cuadros; k++) {
        int i = k % N; double a = ms();
        p_glBindFramebuffer(GL_FRAMEBUFFER, fb[i]); p_glViewport(0, 0, W, H);
        p_glDisable(GL_SCISSOR_TEST); p_glClearColor(0.05, 0.2, 0.5, 1); p_glClear(GL_COLOR_BUFFER_BIT);
        p_glEnable(GL_SCISSOR_TEST); p_glScissor(0, (k * 12) % (H - 200), W, 200); p_glClearColor(1, 0.6, 0, 1); p_glClear(GL_COLOR_BUFFER_BIT);
        if (!k) printf("pintado\n"); p_glFinish(); if (!k) printf("acabado\n"); gpu += ms() - a;
        struct layer l = { .pipe = pipe, .alpha = 255, .transp = 0xffffffff, .blend = 1, .src = { 0, 0, W, H }, .dst = { 0, 0, W, H },
            .buf = { .w = st, .h = H, .format = 13, .planes = { { fd[i], 0, st * 4 } }, .count = 1, .fence = -1 } };
        struct commit q = { .version = 0x10000, .flags = 2, .release = -1, .retire = -1, .layers = &l, .count = 1, .out = &sal };
        if (ioctl(s, ATOMIC_COMMIT, &q)) { if (!malas++) printf("commit: %s, capa %d\n", strerror(errno), l.error); if (malas > 3) break; }
        if (q.release >= 0) close(q.release); if (q.retire >= 0) close(q.retire);
        double b = ms(); if (k > 5 && b - antes > peor) peor = b - antes; antes = b;
    }
    printf("%d fotogramas en %.0f ms = %.1f fps; GPU %.2f ms de media; el peor intervalo %.1f ms; fallos %d\n", cuadros, ms() - t0, cuadros * 1e3 / (ms() - t0), gpu / cuadros, peor, malas);
    struct commit fin = { .version = 0x10000, .flags = 2, .release = -1, .retire = -1, .out = &sal }; ioctl(s, ATOMIC_COMMIT, &fin); close(s);
    printf("FIN\n"); _exit(0);
}
