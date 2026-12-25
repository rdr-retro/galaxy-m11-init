// Prueba (-DCAIDA): abre y cierra la "cámara" muchas veces con memoria de
// verdad y sigue dibujando después, sin tocar la pantalla. Con la memoria
// soltada antes de tiempo el controlador se cae aquí como en el teléfono.
#include <sys/wait.h>
#include <signal.h>
#include <ucontext.h>
struct modulo_g { uint32_t a; uint16_t b, c; const char *id, *nombre, *autor; void **metodos; };
static void *(*g_fn)(void *, int); static void *g_dev;
#define GR(n, ...) ((int32_t(*)())g_fn(g_dev, n))(__VA_ARGS__)
static const int *g_da(int w, int h) {
    uint64_t d; const void *b = 0; if (GR(2, g_dev, &d)) return 0;
    GR(4, g_dev, d, (uint64_t)0x20103); GR(7, g_dev, d, (uint64_t)0x20103); GR(5, g_dev, d, w, h); GR(6, g_dev, d, 0x23);
    int mal = GR(14, g_dev, 1, &d, &b); GR(3, g_dev, d); return mal ? 0 : b;
}
static void g_manda(int s, int tipo, int n, int sesion, const int *b, int w, int h) {
    struct c_mensaje m = { .tipo = tipo, .n = n, .sesion = sesion, .serie = 1 + n + 8 * (sesion & 1), .ancho = w, .alto = h, .uso = 0x103 };
    struct iovec v = { &m, sizeof m }; struct msghdr q = { .msg_iov = &v, .msg_iovlen = 1 }; char c[CMSG_SPACE(16)] = { 0 };
    if (b) {
        m.ficheros = b[1]; m.enteros = b[2]; memcpy(m.dato, b + 3 + b[1], b[2] * 4); q.msg_control = c; q.msg_controllen = CMSG_SPACE(b[1] * 4);
        struct cmsghdr *x = CMSG_FIRSTHDR(&q); x->cmsg_level = SOL_SOCKET; x->cmsg_type = SCM_RIGHTS; x->cmsg_len = CMSG_LEN(b[1] * 4); memcpy(CMSG_DATA(x), b + 3, b[1] * 4);
    }
    sendmsg(s, &q, 0);
}

// Dónde se cae: registros y lo que haya en la pila que sea código.
static void c_donde(const char *q, uintptr_t a) { Dl_info i; if (dladdr((void *)a, &i) && i.dli_fname) fprintf(stderr, "  %s %s+0x%x (%s)\n", q, strrchr(i.dli_fname, '/') ? strrchr(i.dli_fname, '/') + 1 : i.dli_fname, (unsigned)(a - (uintptr_t)i.dli_fbase), i.dli_sname ? i.dli_sname : "?"); }
static int cuadros, vistos;
static void c_cae(int n, siginfo_t *i, void *u) {
    mcontext_t *m = &((ucontext_t *)u)->uc_mcontext; fprintf(stderr, "CAE señal %d en %p, hilo %d de %d; fotograma %d, %d con cámara, se ve %d\n", n, i->si_addr, gettid(), getpid(), cuadros, vistos, c_ve);
    c_donde("pc", m->arm_pc); c_donde("lr", m->arm_lr); uintptr_t *p = (uintptr_t *)m->arm_sp; for (int k = 0, v = 0; k < 400 && v < 22; k++) { Dl_info d; if ((p[k] & 1) && dladdr((void *)p[k], &d) && d.dli_sname) { c_donde("pila", p[k]); v++; } }
    _exit(99);
}
static int libre(void) { char b[400] = ""; int f = open("/proc/meminfo", O_RDONLY); read(f, b, 399); close(f); char *p = strstr(b, "MemAvailable:"); return p ? atoi(p + 13) / 1024 : -1; }
static int abiertos(void) { int n = 0; for (int f = 0; f < 1024; f++) n += fcntl(f, F_GETFD) >= 0; return n; }
#ifdef SENSOR
// Con -DSENSOR='"programa"' (el motor de cámara compilado con -DPRUEBA): el sensor de verdad.
__asm__(".section .rodata\nsensor_a: .incbin " "\"" SENSOR "\"" "\nsensor_b: .byte 0\n.previous\n"); extern const char sensor_a[], sensor_b[];
static void c_camara(int s, int vueltas) {
    const char *f = "/tmp/camara-prueba"; unlink(f); int o = open(f, O_WRONLY | O_CREAT, 0700); write(o, sensor_a, sensor_b - sensor_a); close(o);
    char t[12]; snprintf(t, sizeof t, "%d", s); setenv("A2R_GPU", t, 1);
    static char *v[256]; int n = 0; v[n++] = (char *)f; v[n++] = "500";
    for (int i = 0; i < vueltas && n < 245; i++) { v[n++] = i % 3 == 2 ? "abre_0_1280_720_1280_720" : "abre_0_1440_1080_4208_3120"; v[n++] = "repite_1;"; v[n++] = "1500"; v[n++] = "cierra"; v[n++] = i % 2 ? "100" : "700"; }
    execv(f, v); fin("no arranca el motor de cámara");
}
#else
/// El lado de la cámara, en su propio proceso como en el teléfono.
static void c_camara(int s, int vueltas) {
    void (*sdk)(int) = dlsym(RTLD_DEFAULT, "android_set_application_target_sdk_version"); if (sdk) sdk(27);
    void *g = dlopen("/vendor/lib/hw/gralloc.msm8953.so", RTLD_NOW); if (!g) fin(dlerror());
    struct modulo_g *m = dlsym(g, "HMI"); if (((int (*)(void *, const char *, void **))m->metodos[0])(m, "gralloc", &g_dev) || !g_dev) fin("gralloc");
    g_fn = ((void **)g_dev)[17];
    for (int v = 0; v < vueltas; v++) {
        int w = v & 1 ? 1440 : 1052, h = v & 1 ? 1080 : 780; static const int *todos[2][8]; const int **b = todos[v & 1];
        for (int i = 0; i < 8; i++) { if (!b[i] && !(b[i] = g_da(w, h))) fin("sin memoria gráfica"); g_manda(s, C_BUFER, i, v, b[i], w, h); }
        for (int k = 0; k < 30; k++) { g_manda(s, C_ENSENA, k % 8, v, 0, w, h); usleep(8000); }
        g_manda(s, C_FIN, 0, v, 0, w, h);
        struct c_mensaje z; while (recv(s, &z, sizeof z, MSG_DONTWAIT) > 0) {}
        usleep(v % 3 ? 60000 : 400000);
        if (v % 10 == 9) fprintf(stderr, "cámara: %d aperturas, %d ficheros\n", v + 1, abiertos());
    }
    _exit(0);
}
#endif
static int caida(void *egl, EGLDisplay d, int s, pid_t hija) {
    struct sigaction a = { .sa_sigaction = c_cae, .sa_flags = SA_SIGINFO }; sigaction(SIGSEGV, &a, 0); sigaction(SIGBUS, &a, 0); sigaction(SIGABRT, &a, 0);
    char t[12]; snprintf(t, sizeof t, "%d", s); setenv("A2R_CAMARA", t, 1); camara_abre(egl, d);
    GLuint tx, fb; p_glGenTextures(1, &tx); p_glGenFramebuffers(1, &fb); crea_textura(tx, GL_LINEAR);
    p_glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, W, H, 0, GL_RGBA, GL_UNSIGNED_BYTE, 0); p_glBindFramebuffer(GL_FRAMEBUFFER, fb);
    p_glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tx, 0);
    struct orden o[2] = { { .tipo = COLOR, .color = 0xff203040, .destino = { 0, 0, W, 200 }, .recorte = { 0, 0, W, H } },
        { .tipo = CAMARA, .destino = { 0, 250, W, 1200 }, .recorte = { 0, 250, W, 1200 }, .origen = { 0, -1.f / W, 1.f / 950, 0 }, .dato = { 0, 1, 1, 0 } } };
    int st, antes = abiertos();
    while (!waitpid(hija, &st, WNOHANG)) {
        camara_mira(); vistos += camara_textura() != 0; dibuja(fb, o, 2, 1); p_glFinish(); camara_devuelve(); usleep(4000);
        if (++cuadros % 500 == 0) fprintf(stderr, "libre %d MB; %d fotogramas, %d con cámara, %d ficheros (al empezar %d)\n", libre(), cuadros, vistos, abiertos(), antes);
    }
    for (int k = 0; k < 200; k++) { camara_mira(); dibuja(fb, o, 1, 1); p_glFinish(); camara_devuelve(); }
    fprintf(stderr, "%s (%x): %d fotogramas, %d con cámara, %d ficheros (al empezar %d)\n", st ? "PRUEBA MAL" : "PRUEBA BIEN", st, cuadros, vistos, abiertos(), antes); return st != 0;
}
