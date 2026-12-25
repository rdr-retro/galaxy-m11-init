// Motor de cámara del M11: 32 bits, con el controlador que trae el teléfono,
// cargado directamente (sin binder). Órdenes por la entrada, una por línea:
//   abre CAMARA ANCHO ALTO FOTO_ANCHO FOTO_ALTO
//   repite FICHA;TAG TIPO v,v,...;...   una FICHA FOTO;TAG TIPO v,...
//   para | cierra
// Respuestas por la salida: tipo y bytes (32 bits) y datos (ver R_*).
#include <dlfcn.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <time.h>
#include <unistd.h>
#include "apex.h"
#include "camara.h"

enum { R_LISTA = 1, R_ABIERTA = 2, R_CUADRO = 3, R_FOTO = 4, R_FALLO = 5, R_CERRADA = 6 };
#define BUFERES 8
#define CON_GPU 3
#define RUTAS "/system/lib/bootstrap:/apex/com.android.vndk.v30/lib:/vendor/lib/egl:/vendor/lib/hw:/vendor/lib:/system/lib:/apex/com.android.i18n/lib"

// Interfaces de Android (hardware/camera3.h, gralloc1.h), solo lo que se usa.
typedef struct { uint32_t tag; uint16_t mv, hv; const char *id, *name, *author; void **methods; void *dso; uint32_t res[25]; } modulo;
typedef struct { int facing, orientation; uint32_t version; const void *chars; int cost; char **conf; size_t nconf; } info;
typedef struct { size_t index; uint32_t tag; uint8_t type; size_t count; union { uint8_t *u8; int32_t *i32; float *f; int64_t *i64; double *d; void *p; } d; } entrada;
typedef struct { int type; uint32_t w, h; int format; uint32_t usage, max; void *priv; int space, rot; const char *phys; void *res[6]; } flujo;
typedef struct { uint32_t n; flujo **s; uint32_t mode; const void *params; } config;
typedef struct { flujo *s; const void **buf; int status, acq, rel; } bufer;
typedef struct { uint32_t frame; const void *set; bufer *in; uint32_t n; const bufer *out; uint32_t np; const char **pid; const void **ps; } peticion;
typedef struct { uint32_t frame; const void *res; uint32_t n; const bufer *out, *in; uint32_t partial, np; const char **pid; const void **pm; } resultado;
typedef struct avisos { void (*res)(const struct avisos *, const resultado *); void (*not)(const struct avisos *, const void *); void *r[4]; } avisos;
typedef struct { int (*init)(void *, const avisos *); int (*conf)(void *, config *); void *reg; const void *(*def)(void *, int); int (*req)(void *, peticion *); void *vt; void (*dump)(void *, int); int (*flush)(void *); void *r[8]; } ops;
typedef struct { uint32_t tag, version; void *module; uint32_t res[12]; int (*close)(void *); ops *o; void *priv; } camara;

extern volatile int despierta;  // rastro.c
static int salida, gpu = -1;
static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER, escribe = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cv = PTHREAD_COND_INITIALIZER;

static void manda(uint32_t tipo, const void *a, uint32_t n) {
#ifdef PRUEBA
    // Para probarlo por USB sin nadie al otro lado: cuenta lo que contestaría.
    static int cuadros; struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); int m = t.tv_sec % 1000 * 1000 + t.tv_nsec / 1000000;
    if (tipo == R_CUADRO) { if (cuadros++ % 30 == 0) dprintf(2, "[%d] cuadro %d: %.*s\n", m, cuadros, (int)n, (const char *)a); }
    else if (tipo == R_FOTO) { char z[40]; snprintf(z, 40, "/tmp/pruebas/foto%d", *(int *)a); int f = open(z, O_CREAT | O_TRUNC | O_WRONLY, 0600); write(f, (char *)a + 4, n - 4); close(f); dprintf(2, "[%d] foto %u bytes\n", m, n - 4); }
    else dprintf(2, "[%d] respuesta %u, %u bytes: %.*s\n", m, tipo, n, tipo == R_FOTO ? 0 : n > 300 ? 300 : (int)n, (const char *)a);
    return;
#endif
    uint32_t c[2] = { tipo, n };
    pthread_mutex_lock(&escribe);
    for (int v = 0; v < 2; v++) {
        const char *b = v ? a : (void *)c; size_t t = v ? n : sizeof c;
        while (t) { ssize_t r = write(salida, b, t); if (r > 0) { b += r; t -= r; } else if (errno != EINTR) _exit(0); }
    }
    pthread_mutex_unlock(&escribe);
}
static void falla(const char *que) { fprintf(stderr, "camara: %s\n", que); manda(R_FALLO, que, strlen(que)); }

struct texto { char *b; size_t n, cabe; };
static void pon(struct texto *t, const char *f, ...) {
    if (t->n + 256 > t->cabe) { t->cabe = t->cabe * 2 + 4096; if (!(t->b = realloc(t->b, t->cabe))) _exit(1); }
    va_list a; va_start(a, f); t->n += vsnprintf(t->b + t->n, 256, f, a); va_end(a);
}

// libcamera_metadata, la misma copia que usa el controlador.
static int (*md_busca)(const void *, uint32_t, entrada *), (*md_lee)(const void *, size_t, entrada *);
static int (*md_cambia)(void *, size_t, const void *, size_t, entrada *), (*md_anade)(void *, uint32_t, const void *, size_t), (*md_junta)(void *, const void *);
static size_t (*md_cuantas)(const void *); static void *(*md_crea)(size_t, size_t); static void (*md_libra)(void *);

static void dato(struct texto *t, const entrada *e) {
    pon(t, "%x %d ", e->tag, e->type);
    for (size_t i = 0; i < e->count; i++) {
        if (i) pon(t, ",");
        switch (e->type) {
            case 0: pon(t, "%u", e->d.u8[i]); break;
            case 1: pon(t, "%d", e->d.i32[i]); break;
            case 2: pon(t, "%.9g", e->d.f[i]); break;
            case 3: pon(t, "%lld", (long long)e->d.i64[i]); break;
            case 4: pon(t, "%.17g", e->d.d[i]); break;
            default: pon(t, "%d/%d", e->d.i32[2 * i], e->d.i32[2 * i + 1]);
        }
    }
    pon(t, "\n");
}

/// Ajustes: una plantilla del controlador con los cambios de la app encima.
static void *ajustes(const void *plantilla, char *cambios) {
    void *m = md_crea(400, 40000); if (!m || md_junta(m, plantilla)) return 0;
    char *guarda; for (char *c = strtok_r(cambios, ";", &guarda); c; c = strtok_r(0, ";", &guarda)) {
        uint32_t tag; int tipo, lee = 0; if (sscanf(c, "%x %d %n", &tag, &tipo, &lee) < 2 || !lee) continue;
        union { uint8_t u8[512]; int32_t i32[128]; float f[128]; int64_t i64[64]; double d[64]; } v; int n = 0;
        for (char *p = c + lee; *p && n < 60; n++) {
            char *q; double x = strtod(p, &q); if (q == p) break;
            if (tipo == 0) v.u8[n] = x; else if (tipo == 1) v.i32[n] = x; else if (tipo == 2) v.f[n] = x;
            else if (tipo == 3) v.i64[n] = strtoll(p, 0, 10); else if (tipo == 4) v.d[n] = x; else break;
            p = *q == ',' ? q + 1 : q;
        }
        entrada e; int mal = !md_busca(m, tag, &e) ? (e.type != tipo ? -1 : md_cambia(m, e.index, &v, n, 0)) : md_anade(m, tag, &v, n);
        if (mal) fprintf(stderr, "camara: ajuste %x no admitido\n", tag);
    }
    return m;
}

static void *(*gfn)(void *, int); static void *gdev;
#define G(n, ...) ((int32_t(*)())gfn(gdev, n))(__VA_ARGS__)
static const void *reserva(int w, int h, int f, uint64_t uso) {
    uint64_t d; const void *b = 0;
    if (G(2, gdev, &d)) return 0;
    G(4, gdev, d, uso); G(7, gdev, d, uso); G(5, gdev, d, w, h); G(6, gdev, d, f);
    int mal = G(14, gdev, 1, &d, &b); G(3, gdev, d);
    return mal ? 0 : b;
}

static modulo *mod; static void **api;
// La memoria de la vista previa se guarda por tamaños y se usa otra vez en cada
// apertura: el controlador de la GPU no sabe soltarla sin caerse (`gpu/camara_gpu.h`).
static struct guardada { int w, h, serie; uint64_t uso; const void *m[BUFERES]; struct guardada *sig; } *guardadas, *puesta;
static struct guardada *guarda(int w, int h, uint64_t uso) {
    static int cuantas; struct guardada *g;
    for (g = guardadas; g; g = g->sig) if (g->w == w && g->h == h && g->uso == uso) return g;
    if (!(g = calloc(1, sizeof *g))) return 0;
    for (int i = 0; i < BUFERES; i++) if (!(g->m[i] = reserva(w, h, 0x23, uso))) { while (i--) G(16, gdev, g->m[i]); free(g); return 0; }
    g->w = w; g->h = h; g->uso = uso; g->serie = getpid() * 1024 + BUFERES * cuantas++; g->sig = guardadas; return guardadas = g;
}
static camara *cam; static flujo vista, foto; static const void *memoria[BUFERES + 1]; static int foto_bytes;
// Estado de cada búfer: 0 libre, 1 en el sensor, 2 en la GPU.
static int estado[BUFERES], libre_foto, volando, con_gpu, roto, repite, abierta, vista_n;
static void *plantilla_repite; static int ficha_repite;
struct extra { void *set; int ficha, foto; struct extra *sig; }; static struct extra *cola;
static struct { int ficha, foto; struct texto t; } vuelo[64]; static int partes = 1;
static const uint32_t CUENTA[] = { 0x1001f, 0x10020, 0x10022, 0x10007, 0x1000a, 0x10003, 0x40002, 0x40005, 0x80000, 0x80002, 0x80003, 0x80007, 0x80008, 0xd0000, 0xe0000, 0xe0001, 0xe0002, 0xe0010, 0 };

static void a_gpu(int tipo, int n) {
    struct c_mensaje m = { .tipo = tipo, .n = n, .sesion = vista_n };
    struct iovec v = { &m, sizeof m }; struct msghdr h = { .msg_iov = &v, .msg_iovlen = 1 }; char c[CMSG_SPACE(4 * sizeof(int))];
    if (tipo == C_BUFER) {
        const int *b = memoria[n]; m.serie = puesta->serie + n; m.ancho = vista.w; m.alto = vista.h; m.uso = vista.usage; m.ficheros = b[1]; m.enteros = b[2];
        if (b[1] > 4 || b[2] > C_ENTEROS) return;
        memcpy(m.dato, b + 3 + b[1], b[2] * sizeof(int)); memset(c, 0, sizeof c);
        h.msg_control = c; h.msg_controllen = CMSG_SPACE(b[1] * sizeof(int)); struct cmsghdr *x = CMSG_FIRSTHDR(&h);
        x->cmsg_level = SOL_SOCKET; x->cmsg_type = SCM_RIGHTS; x->cmsg_len = CMSG_LEN(b[1] * sizeof(int)); memcpy(CMSG_DATA(x), b + 3, b[1] * sizeof(int));
    }
    sendmsg(gpu, &h, MSG_DONTWAIT | MSG_NOSIGNAL);
}
/// Con `mu`: lo que la GPU ya no usa.
static void recoge(void) {
    struct c_mensaje m;
    while (gpu >= 0 && recv(gpu, &m, sizeof m, MSG_DONTWAIT) == sizeof m)
        if (m.tipo == C_HOLA) {
            for (int i = 0; i < BUFERES; i++) { if (estado[i] == 2) estado[i] = 0; if (abierta && memoria[i]) a_gpu(C_BUFER, i); }
            con_gpu = 0; pthread_cond_broadcast(&cv);
        } else if (m.tipo == C_SUELTA && m.sesion == vista_n && m.n >= 0 && m.n < BUFERES && estado[m.n] == 2) { estado[m.n] = 0; con_gpu--; pthread_cond_broadcast(&cv); }
}

static void llega(const avisos *a, const resultado *r) {
    int k = r->frame & 63;
#ifdef PRUEBA
    static int v; if (v++ < 12) dprintf(2, "llega %u datos %p parte %u de %d, salidas %u, volando %d\n", r->frame, r->res, r->partial, partes, r->n, volando);
#endif
    // Los datos de una imagen llegan en varias partes: se mandan juntos.
    if (r->res && r->partial) {
        struct texto *t = &vuelo[k].t; entrada e;
        if (!t->n) pon(t, "%d %u %d\n", vuelo[k].ficha, r->frame, vuelo[k].foto);
        for (int i = 0; CUENTA[i]; i++) if (!md_busca(r->res, CUENTA[i], &e) && e.count && e.count < 32) dato(t, &e);
        if (r->partial >= partes) { manda(R_CUADRO, t->b, t->n); t->n = 0; }
    }
    for (uint32_t i = 0; i < r->n; i++) {
        const bufer *b = &r->out[i]; int q = b->buf - memoria;
        if (b->rel >= 0) { struct pollfd p = { b->rel, POLLIN }; poll(&p, 1, 1000); close(b->rel); }
        if (q == BUFERES) {
            void *x = 0; int zona[4] = { 0, 0, foto_bytes, 1 }; uint32_t n = 0;
            if (!b->status && !G(18, gdev, memoria[q], (uint64_t)0, (uint64_t)3, zona, &x, -1) && x) {
                for (int u = foto_bytes - 8; u > foto_bytes - 72 && !n; u--) { uint8_t *z = (uint8_t *)x + u; if (z[0] == 0xff && !z[1]) memcpy(&n, z + 4, 4); }
                uint32_t *caja = n && n < (uint32_t)foto_bytes ? malloc(n + 4) : 0;
                if (caja) { caja[0] = vuelo[k].ficha; memcpy(caja + 1, x, n); }
                int suelta = -1; G(20, gdev, memoria[q], &suelta); if (suelta >= 0) close(suelta);
                if (caja) { manda(R_FOTO, caja, n + 4); free(caja); } else falla("foto vacía");
            } else falla("la foto no ha salido");
            pthread_mutex_lock(&mu); libre_foto = 1; volando--; pthread_cond_broadcast(&cv); pthread_mutex_unlock(&mu);
        } else if (q >= 0 && q < BUFERES) {
            pthread_mutex_lock(&mu); recoge(); estado[q] = 0; volando--;
            if (!b->status && gpu >= 0 && con_gpu < CON_GPU) { estado[q] = 2; con_gpu++; a_gpu(C_ENSENA, q); }
            pthread_cond_broadcast(&cv); pthread_mutex_unlock(&mu);
        }
    }
}
static void avisa(const avisos *a, const void *m) {
    const uint32_t *u = m; if (u[0] != 1) return;
    if (u[4] == 1) { pthread_mutex_lock(&mu); roto = 1; pthread_cond_broadcast(&cv); pthread_mutex_unlock(&mu); falla("la cámara ha fallado"); }
}

/// Manda peticiones al sensor mientras esté abierta.
static void *pide(void *nada) {
    static uint32_t n;
    pthread_mutex_lock(&mu);
    while (abierta) {
        int q = -1; recoge();
        for (int i = 0; i < BUFERES; i++) if (!estado[i]) { q = i; break; }
        int tope = vista.max && vista.max < BUFERES ? vista.max : BUFERES - 2;
        struct extra *x = cola && (!cola->foto || libre_foto) ? cola : 0;
        if (roto || q < 0 || volando >= tope || (!x && !repite)) {
            struct timespec t; clock_gettime(CLOCK_REALTIME, &t); t.tv_nsec += 8000000; if (t.tv_nsec >= 1000000000) { t.tv_sec++; t.tv_nsec -= 1000000000; }
            pthread_cond_timedwait(&cv, &mu, &t); continue;
        }
        if (x) cola = x->sig;
        const void *set = x ? x->set : plantilla_repite; int es = x && x->foto;
        vuelo[n & 63].ficha = x ? x->ficha : ficha_repite; vuelo[n & 63].foto = es; vuelo[n & 63].t.n = 0;
        bufer b[2] = { { &vista, &memoria[q], 0, -1, -1 }, { &foto, &memoria[BUFERES], 0, -1, -1 } };
        peticion p = { .frame = n++, .set = set, .n = es ? 2 : 1, .out = b };
        estado[q] = 1; volando += es ? 2 : 1; if (es) libre_foto = 0;
        pthread_mutex_unlock(&mu);
        int mal = cam->o->req(cam, &p);
        pthread_mutex_lock(&mu);
        if (x) { md_libra(x->set); free(x); }
        if (mal) { estado[q] = 0; volando -= es ? 2 : 1; if (es) libre_foto = 1; roto = 1; pthread_mutex_unlock(&mu); falla("el sensor no acepta la petición"); pthread_mutex_lock(&mu); }
    }
    pthread_mutex_unlock(&mu);
    return 0;
}

static pthread_t hilo;
#ifdef PRUEBA
#define PASO(q) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); dprintf(2, "  %d %s volando %d\n", (int)(t.tv_sec % 1000 * 1000 + t.tv_nsec / 1000000), q, volando); }
#else
#define PASO(q)
#endif
static void cierra(void) {
    if (!cam) return;
    pthread_mutex_lock(&mu); int estaba = abierta; abierta = repite = 0; pthread_cond_broadcast(&cv); pthread_mutex_unlock(&mu);
    PASO("cierra") if (estaba) { pthread_join(hilo, 0); PASO("hilo") cam->o->flush(cam); PASO("vaciado") }
    for (int i = 0; i < 200; i++) { pthread_mutex_lock(&mu); int v = volando; pthread_mutex_unlock(&mu); if (!v) break; usleep(10000); }
    if (gpu >= 0) a_gpu(C_FIN, 0);
    PASO("esperado") despierta = 1; cam->close(cam); cam = 0; despierta = 0; PASO("cerrado")
    while (cola) { struct extra *x = cola; cola = x->sig; md_libra(x->set); free(x); }
    if (plantilla_repite) { md_libra(plantilla_repite); plantilla_repite = 0; }
    if (memoria[BUFERES]) G(16, gdev, memoria[BUFERES]);
    memset(memoria, 0, sizeof memoria); puesta = 0;
}

static const avisos AVISOS = { llega, avisa };
static void abre(int id, int w, int h, int fw, int fh) {
    cierra();
    info f = { 0 }; entrada e; char nombre[12]; snprintf(nombre, sizeof nombre, "%d", id);
    if (((int (*)(int, info *))api[2])(id, &f) || !f.chars) { falla("no existe esa cámara"); return; }
    partes = md_busca(f.chars, 0xc000b, &e) ? 1 : e.d.i32[0];
    foto_bytes = md_busca(f.chars, 0x70008, &e) ? fw * fh * 3 / 2 : e.d.i32[0];
    int mal = ((int (*)(void *, const char *, void **))mod->methods[0])(mod, nombre, (void **)&cam);
    if (mal || !cam) { cam = 0; falla("el sensor no abre"); return; }
    vista = (flujo){ .type = 0, .w = w, .h = h, .format = 0x23, .usage = 0x103, .space = 0x08c20000 };
    foto = (flujo){ .type = 0, .w = fw, .h = fh, .format = 0x21, .usage = 0x3, .space = 0x08c20000 };
    flujo *s[] = { &vista, &foto }; config c = { 2, s, 0, 0 };
    if (cam->o->init(cam, &AVISOS) || cam->o->conf(cam, &c)) { falla("el sensor no admite esos tamaños"); cam->close(cam); cam = 0; return; }
    puesta = guarda(w, h, vista.usage | 0x103); memoria[BUFERES] = reserva(foto_bytes, 1, 0x21, foto.usage | 3);
    if (!puesta || !memoria[BUFERES]) { falla("sin memoria para la cámara"); cierra(); return; }
    memcpy(memoria, puesta->m, sizeof puesta->m);
    pthread_mutex_lock(&mu);
    vista_n++; memset(estado, 0, sizeof estado); con_gpu = volando = roto = repite = 0; libre_foto = abierta = 1;
    if (gpu >= 0) for (int i = 0; i < BUFERES; i++) a_gpu(C_BUFER, i);
    pthread_mutex_unlock(&mu);
    pthread_create(&hilo, 0, pide, 0);
    manda(R_ABIERTA, nombre, strlen(nombre));
}

static void orden(char *l) {
    int a, b, c, d, e; char *resto = strchr(l, ';'); char vacio[1] = ""; if (resto) *resto++ = 0; else resto = vacio;
    if (sscanf(l, "abre %d %d %d %d %d", &a, &b, &c, &d, &e) == 5) abre(a, b, c, d, e);
    else if (!strncmp(l, "cierra", 6)) { cierra(); manda(R_CERRADA, 0, 0); }
    else if (!cam) return;
    else if (sscanf(l, "repite %d", &a) == 1) {
        void *m = ajustes(cam->o->def(cam, 1), resto);
        pthread_mutex_lock(&mu); void *v = plantilla_repite; plantilla_repite = m; ficha_repite = a; repite = m != 0; pthread_cond_broadcast(&cv); pthread_mutex_unlock(&mu);
        // El controlador copia los ajustes al recibir la petición, pero puede estar en ello.
        if (v) { usleep(40000); md_libra(v); }
    } else if (sscanf(l, "una %d %d", &a, &b) == 2) {
        struct extra *x = calloc(1, sizeof *x), **p; x->ficha = a; x->foto = b; x->set = ajustes(cam->o->def(cam, b ? 2 : 1), resto);
        if (!x->set) { free(x); return; }
        pthread_mutex_lock(&mu); for (p = &cola; *p; p = &(*p)->sig); *p = x; pthread_cond_broadcast(&cv); pthread_mutex_unlock(&mu);
    } else if (!strncmp(l, "para", 4)) { pthread_mutex_lock(&mu); repite = 0; pthread_mutex_unlock(&mu); }
}

static void st(const void *c, int a, int b) {}
static void st2(const void *c, const char *a, int b) {}
int main(int c, char **v) {
    if (!getenv("A2R_RUTAS")) {
        apex("/system/apex/com.android.i18n.apex", "com.android.i18n"); apex("/system/apex/com.android.vndk.current.apex", "com.android.vndk.v30");
        setenv("A2R_RUTAS", "1", 1); setenv("LD_LIBRARY_PATH", RUTAS, 1); execv("/proc/self/exe", v); return 1;
    }
    signal(SIGPIPE, SIG_IGN); setvbuf(stderr, 0, _IONBF, 0);
    salida = fcntl(1, F_DUPFD_CLOEXEC, 10); dup2(2, 1);
    if (getenv("A2R_GPU")) gpu = atoi(getenv("A2R_GPU"));
    void (*sdk)(int) = dlsym(RTLD_DEFAULT, "android_set_application_target_sdk_version"); if (sdk) sdk(27);
    void *md = dlopen("libcamera_metadata.so", RTLD_NOW | RTLD_GLOBAL), *g = dlopen("/vendor/lib/hw/gralloc.msm8953.so", RTLD_NOW);
    void *h = md && g ? dlopen("/vendor/lib/hw/camera.msm8953.so", RTLD_NOW) : 0;
    if (!h) { falla(dlerror()); return 1; }
#define M(x, n) *(void **)&x = dlsym(md, n);
    M(md_busca, "find_camera_metadata_entry") M(md_lee, "get_camera_metadata_entry") M(md_cambia, "update_camera_metadata_entry") M(md_anade, "add_camera_metadata_entry")
    M(md_junta, "append_camera_metadata") M(md_cuantas, "get_camera_metadata_entry_count") M(md_crea, "allocate_camera_metadata") M(md_libra, "free_camera_metadata")
    modulo *gm = dlsym(g, "HMI"); if (((int (*)(void *, const char *, void **))gm->methods[0])(gm, "gralloc", &gdev) || !gdev) { falla("sin memoria gráfica"); return 1; }
    gfn = ((void **)gdev)[17];
    // Samsung mete una función propia (`get_cam_pos`) detrás de la primera.
    mod = dlsym(h, "HMI"); api = (void **)((char *)mod + 128);
    int n = ((int (*)(void))api[0])(); void *cb[4] = { st, st2 }; ((int (*)(void *))api[3])(cb);
    static void *vt[16]; ((void (*)(void *))api[4])(vt); int (*sv)(void *) = dlsym(md, "set_camera_metadata_vendor_ops"); if (sv) sv(vt);
    struct texto t = { 0 };
    for (int i = 0; i < n; i++) {
        info f = { 0 }; if (((int (*)(int, info *))api[2])(i, &f) || !f.chars) continue;
        pon(&t, "camara %d %d %d\n", i, f.facing, f.orientation);
        size_t k = md_cuantas(f.chars); entrada e;
        for (size_t j = 0; j < k; j++) if (!md_lee(f.chars, j, &e) && e.tag < 0x80000000u && e.count < 4000 && (e.type || e.count < 200)) dato(&t, &e);
    }
    if (!t.n) { falla("no hay cámaras"); return 1; }
    manda(R_LISTA, t.b, t.n); free(t.b);
#ifdef PRUEBA
    for (int i = 1; i < c; i++) if (atoi(v[i])) usleep(atoi(v[i]) * 1000); else { dprintf(2, "> %s\n", v[i]); char *o = strdup(v[i]); for (char *q = o; *q; q++) if (*q == '_') *q = ' '; orden(o); free(o); }
    _exit(0);
#endif
    char *l = 0; size_t cabe = 0;
    while (getline(&l, &cabe, stdin) > 0) { l[strcspn(l, "\n")] = 0; orden(l); }
    cierra(); _exit(0);
}
