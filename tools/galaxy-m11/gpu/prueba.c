// Prueba de la GPU: 32 bits, usa los controladores que ya trae el teléfono.
// Dibuja fuera de la pantalla y cuenta por la salida lo que tarda y lo que falla.
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES3/gl3.h>
#include <GLES2/gl2ext.h>

#define W 720
#define H 1560
static void *egl, *gl;
#define E(n) __typeof__(&n) p_##n = (__typeof__(&n))dlsym(egl, #n); if (!p_##n) { printf("falta %s\n", #n); return 1; }
#define G(n) __typeof__(&n) p_##n = (__typeof__(&n))dlsym(gl, #n); if (!p_##n) { printf("falta %s\n", #n); return 1; }

static double ms(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }

// ION de Linux 4.9 (con identificadores).
struct ion_alloc { size_t len, align; unsigned heaps, flags; int handle; };
struct ion_fd { int handle, fd; };
#define ION_ALLOC _IOWR('I', 0, struct ion_alloc)
#define ION_SHARE _IOWR('I', 4, struct ion_fd)

static void largo(const char *que, const char *s) {
    if (!s) { printf("%s: nada\n", que); return; }
    for (size_t n = strlen(s), i = 0; i < n; i += 180) printf("%s: %.180s\n", que, s + i);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    double t0 = ms();
    egl = dlopen("libEGL_adreno.so", RTLD_NOW | RTLD_GLOBAL);
    if (!egl) { printf("EGL no carga: %s\n", dlerror()); return 1; }
    gl = dlopen("libGLESv2_adreno.so", RTLD_NOW | RTLD_GLOBAL);
    if (!gl) { printf("GLES no carga: %s\n", dlerror()); return 1; }
    printf("controladores cargados en %.0f ms\n", ms() - t0);
    E(eglGetDisplay) E(eglInitialize) E(eglQueryString) E(eglChooseConfig) E(eglCreateContext) E(eglCreatePbufferSurface)
    E(eglMakeCurrent) E(eglGetError) E(eglGetProcAddress)
    EGLDisplay d = p_eglGetDisplay(EGL_DEFAULT_DISPLAY);
    EGLint a = 0, b = 0;
    t0 = ms();
    if (!p_eglInitialize(d, &a, &b)) { printf("eglInitialize 0x%x\n", p_eglGetError()); return 1; }
    printf("EGL %d.%d en %.0f ms, %s\n", a, b, ms() - t0, p_eglQueryString(d, EGL_VENDOR));
    largo("ext EGL", p_eglQueryString(d, EGL_EXTENSIONS));
    EGLint ca[] = { EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT_KHR, EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_NONE };
    EGLConfig c; EGLint n = 0;
    if (!p_eglChooseConfig(d, ca, &c, 1, &n) || !n) { printf("sin configuracion 0x%x\n", p_eglGetError()); return 1; }
    EGLint xa[] = { EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE }, sa[] = { EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE };
    EGLContext x = p_eglCreateContext(d, c, EGL_NO_CONTEXT, xa);
    if (!x) { printf("sin contexto 0x%x\n", p_eglGetError()); return 1; }
    EGLSurface s = p_eglCreatePbufferSurface(d, c, sa);
    if (!s) printf("sin pbuffer 0x%x: se prueba sin superficie\n", p_eglGetError());
    if (!p_eglMakeCurrent(d, s, s, x)) { printf("eglMakeCurrent 0x%x\n", p_eglGetError()); return 1; }
    G(glGetString) G(glGenTextures) G(glBindTexture) G(glTexStorage2D) G(glTexSubImage2D) G(glTexParameteri) G(glGenFramebuffers) G(glBindFramebuffer)
    G(glFramebufferTexture2D) G(glCheckFramebufferStatus) G(glViewport) G(glClearColor) G(glClear) G(glCreateShader) G(glShaderSource)
    G(glCompileShader) G(glGetShaderInfoLog) G(glCreateProgram) G(glAttachShader) G(glLinkProgram) G(glUseProgram) G(glEnable) G(glBlendFunc)
    G(glDrawArrays) G(glFinish) G(glReadPixels) G(glGetError) G(glGetProgramiv)
    printf("GPU: %s | %s\n", p_glGetString(GL_RENDERER), p_glGetString(GL_VERSION));
    largo("ext GL", (const char *)p_glGetString(GL_EXTENSIONS));

    GLuint t[2], f[2];
    p_glGenTextures(2, t); p_glGenFramebuffers(2, f);
    uint32_t *px = malloc(W * H * 4);
    for (int i = 0; i < W * H; i++) px[i] = 0x80ff8040;
    for (int i = 0; i < 2; i++) {
        p_glBindTexture(GL_TEXTURE_2D, t[i]);
        p_glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, W, H);
        p_glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    }
    t0 = ms();
    p_glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, px); p_glFinish();
    printf("subir una pantalla: %.1f ms\n", ms() - t0);
    const char *vs = "#version 300 es\nout vec2 u;void main(){vec2 p=vec2(gl_VertexID&1,gl_VertexID>>1);u=p;gl_Position=vec4(p*2.-1.,0,1);}";
    const char *fs = "#version 300 es\nprecision mediump float;in vec2 u;uniform sampler2D t;out vec4 c;void main(){c=texture(t,u);}";
    GLuint pr = p_glCreateProgram(); char log[512] = "";
    for (int i = 0; i < 2; i++) {
        GLuint sh = p_glCreateShader(i ? GL_FRAGMENT_SHADER : GL_VERTEX_SHADER);
        p_glShaderSource(sh, 1, i ? &fs : &vs, NULL); p_glCompileShader(sh); p_glGetShaderInfoLog(sh, sizeof log, NULL, log);
        if (*log) printf("sombreador: %s\n", log);
        p_glAttachShader(pr, sh);
    }
    p_glLinkProgram(pr); GLint ok = 0; p_glGetProgramiv(pr, GL_LINK_STATUS, &ok); printf("programa enlazado: %d\n", ok);
    p_glUseProgram(pr); p_glViewport(0, 0, W, H); p_glEnable(GL_BLEND); p_glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
    p_glBindFramebuffer(GL_FRAMEBUFFER, f[0]);
    p_glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t[0], 0);
    printf("lienzo 0x%x (bien = 0x8cd5)\n", p_glCheckFramebufferStatus(GL_FRAMEBUFFER));
    for (int capas = 1; capas <= 16; capas *= 4) {
        t0 = ms();
        for (int k = 0; k < 30; k++) {
            p_glClearColor(0, 0, 0, 1); p_glClear(GL_COLOR_BUFFER_BIT);
            for (int i = 0; i < capas; i++) p_glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            p_glFinish();
        }
        printf("%d pantallas enteras mezcladas: %.2f ms por fotograma\n", capas, (ms() - t0) / 30);
    }
    p_glClear(GL_COLOR_BUFFER_BIT); p_glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    t0 = ms(); memset(px, 0, W * H * 4);
    p_glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, px);
    printf("leer una pantalla: %.1f ms, centro 0x%08x (se espera cerca de 0xbf804020), error 0x%x\n", ms() - t0, px[W * H / 2 + W / 2], p_glGetError());

    // Memoria compartida con la pantalla, sin copias.
    int ion = open("/dev/ion", O_RDONLY | O_CLOEXEC);
    if (ion < 0) { printf("/dev/ion: %s\n", strerror(errno)); return 0; }
    struct ion_alloc al = { .len = (736 * 4 * H + 4095) & ~4095u, .align = 4096, .heaps = 1u << 25 };
    if (ioctl(ion, ION_ALLOC, &al)) { printf("ION alloc: %s\n", strerror(errno)); return 0; }
    struct ion_fd sh = { .handle = al.handle };
    if (ioctl(ion, ION_SHARE, &sh)) { printf("ION share: %s\n", strerror(errno)); return 0; }
    uint32_t *mem = mmap(NULL, al.len, PROT_READ | PROT_WRITE, MAP_SHARED, sh.fd, 0);
    printf("ION fd %d, mapa %s\n", sh.fd, mem == MAP_FAILED ? strerror(errno) : "bien");
    PFNEGLCREATEIMAGEKHRPROC mk = (PFNEGLCREATEIMAGEKHRPROC)p_eglGetProcAddress("eglCreateImageKHR");
    PFNGLEGLIMAGETARGETTEXTURE2DOESPROC to = (PFNGLEGLIMAGETARGETTEXTURE2DOESPROC)p_eglGetProcAddress("glEGLImageTargetTexture2DOES");
    if (!mk || !to) { printf("sin EGLImage\n"); return 0; }
    EGLint ia[] = { EGL_WIDTH, W, EGL_HEIGHT, H, EGL_LINUX_DRM_FOURCC_EXT, 0x34324241, EGL_DMA_BUF_PLANE0_FD_EXT, sh.fd,
                    EGL_DMA_BUF_PLANE0_OFFSET_EXT, 0, EGL_DMA_BUF_PLANE0_PITCH_EXT, 736 * 4, EGL_NONE };
    EGLImageKHR im = mk(d, EGL_NO_CONTEXT, EGL_LINUX_DMA_BUF_EXT, NULL, ia);
    printf("EGLImage de dma-buf: %p error 0x%x\n", im, p_eglGetError());
    if (im) {
        GLuint q; p_glGenTextures(1, &q); p_glBindTexture(GL_TEXTURE_2D, q); to(GL_TEXTURE_2D, im);
        p_glBindFramebuffer(GL_FRAMEBUFFER, f[1]); p_glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, q, 0);
        printf("lienzo compartido 0x%x\n", p_glCheckFramebufferStatus(GL_FRAMEBUFFER));
        p_glClearColor(1, 0, 0, 1); p_glClear(GL_COLOR_BUFFER_BIT); p_glFinish();
        if (mem != MAP_FAILED) printf("memoria compartida: 0x%08x (se espera 0xff0000ff)\n", mem[736 * 100 + 100]);
    }
    printf("FIN\n");
    _exit(0);
}
