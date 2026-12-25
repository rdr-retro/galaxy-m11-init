// Cubo 3D: prueba de OpenGL ES 3 y de NativeActivity. Gira solo; con el
// dedo se gira a mano.
#include <EGL/egl.h>
#include <GLES3/gl3.h>
#include <android/log.h>
#include <android_native_app_glue.h>
#include <math.h>
#include <string.h>
#include <time.h>

#define LOG(...) __android_log_print(ANDROID_LOG_INFO, "cubo", __VA_ARGS__)

typedef struct {
  EGLDisplay dpy;
  EGLSurface surf;
  EGLContext ctx;
  EGLint w, h;
  GLuint prog, vao, tex;
  GLint mvp, model;
  float ax, ay, tx, ty;
  int touching, frames;
} State;

static const char* VS =
    "#version 300 es\n"
    "layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in vec2 t;\n"
    "uniform mat4 mvp; uniform mat4 model; out vec3 nn; out vec2 tt; flat out vec3 col;\n"
    "void main(){ gl_Position=mvp*vec4(p,1.); nn=mat3(model)*n; tt=t; col=abs(n)*.6+max(n,0.)*.4; }\n";
static const char* FS =
    "#version 300 es\n"
    "precision mediump float; in vec3 nn; in vec2 tt; flat in vec3 col; uniform sampler2D s; out vec4 o;\n"
    "void main(){ float l=.25+.75*max(dot(normalize(nn),normalize(vec3(.4,.6,1.))),0.);\n"
    " o=vec4(mix(col,vec3(1.),texture(s,tt).r*.45)*l,1.); }\n";

static GLuint shader(GLenum kind, const char* src) {
  GLuint s = glCreateShader(kind);
  glShaderSource(s, 1, &src, NULL);
  glCompileShader(s);
  GLint ok = 0;
  glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
  if (!ok) {
    char b[512];
    glGetShaderInfoLog(s, sizeof b, NULL, b);
    LOG("shader: %s", b);
  }
  return s;
}

static void build(State* st) {
  float v[36 * 8];
  int n = 0;
  for (int f = 0; f < 6; f++) {
    int a = f / 2, b = (a + 1) % 3, c = (a + 2) % 3;
    float sgn = f & 1 ? -1 : 1;
    static const float q[6][2] = {{-1, -1}, {1, -1}, {1, 1}, {-1, -1}, {1, 1}, {-1, 1}};
    for (int k = 0; k < 6; k++) {
      float p[3], nn[3] = {0, 0, 0};
      p[a] = sgn;
      p[b] = q[k][0] * sgn;
      p[c] = q[k][1];
      nn[a] = sgn;
      memcpy(v + n, p, 12);
      memcpy(v + n + 3, nn, 12);
      v[n + 6] = (q[k][0] + 1) / 2;
      v[n + 7] = (q[k][1] + 1) / 2;
      n += 8;
    }
  }
  GLuint vbo;
  glGenVertexArrays(1, &st->vao);
  glBindVertexArray(st->vao);
  glGenBuffers(1, &vbo);
  glBindBuffer(GL_ARRAY_BUFFER, vbo);
  glBufferData(GL_ARRAY_BUFFER, sizeof v, v, GL_STATIC_DRAW);
  for (int k = 0; k < 3; k++) {
    glEnableVertexAttribArray(k);
    glVertexAttribPointer(k, k == 2 ? 2 : 3, GL_FLOAT, GL_FALSE, 32, (void*)(size_t)(k * 12));
  }
  unsigned char tx[64];
  for (int k = 0; k < 64; k++) tx[k] = ((k ^ (k >> 3)) & 1) * 255;
  glGenTextures(1, &st->tex);
  glBindTexture(GL_TEXTURE_2D, st->tex);
  glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
  glTexImage2D(GL_TEXTURE_2D, 0, GL_R8, 8, 8, 0, GL_RED, GL_UNSIGNED_BYTE, tx);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
  glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
  st->prog = glCreateProgram();
  glAttachShader(st->prog, shader(GL_VERTEX_SHADER, VS));
  glAttachShader(st->prog, shader(GL_FRAGMENT_SHADER, FS));
  glLinkProgram(st->prog);
  st->mvp = glGetUniformLocation(st->prog, "mvp");
  st->model = glGetUniformLocation(st->prog, "model");
}

static void start(State* st, ANativeWindow* win) {
  const EGLint cfg[] = {EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_RED_SIZE, 8,
                        EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_DEPTH_SIZE, 16, EGL_NONE};
  const EGLint ctx[] = {EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE};
  EGLConfig c;
  EGLint n = 0, fmt = 0;
  st->dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
  eglInitialize(st->dpy, NULL, NULL);
  if (!eglChooseConfig(st->dpy, cfg, &c, 1, &n) || n < 1) {
    LOG("sin configuración EGL (%x)", eglGetError());
    return;
  }
  eglGetConfigAttrib(st->dpy, c, EGL_NATIVE_VISUAL_ID, &fmt);
  ANativeWindow_setBuffersGeometry(win, 0, 0, fmt);
  st->surf = eglCreateWindowSurface(st->dpy, c, win, NULL);
  st->ctx = eglCreateContext(st->dpy, c, EGL_NO_CONTEXT, ctx);
  eglMakeCurrent(st->dpy, st->surf, st->surf, st->ctx);
  eglQuerySurface(st->dpy, st->surf, EGL_WIDTH, &st->w);
  eglQuerySurface(st->dpy, st->surf, EGL_HEIGHT, &st->h);
  LOG("%s, %s, %dx%d", glGetString(GL_RENDERER), glGetString(GL_VERSION), st->w, st->h);
  build(st);
}

static void stop(State* st) {
  if (!st->dpy) return;
  eglMakeCurrent(st->dpy, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
  if (st->ctx) eglDestroyContext(st->dpy, st->ctx);
  if (st->surf) eglDestroySurface(st->dpy, st->surf);
  st->ctx = st->surf = NULL;
}

static void mul(float* o, const float* a, const float* b) {
  for (int c = 0; c < 4; c++)
    for (int r = 0; r < 4; r++) {
      float s = 0;
      for (int k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k];
      o[c * 4 + r] = s;
    }
}

static void draw(State* st) {
  float cx = cosf(st->ax), sx = sinf(st->ax), cy = cosf(st->ay), sy = sinf(st->ay);
  float m[16] = {cy, sx * sy, -cx * sy, 0, 0, cx, sx, 0, sy, -sx * cy, cx * cy, 0, 0, 0, 0, 1};
  float asp = (float)st->w / st->h, f = 1.8f, zoom = asp < 1 ? asp : 1;
  float p[16] = {f * zoom / asp, 0, 0, 0, 0, f * zoom, 0, 0, 0, 0, -1.02f, -1, 0, 0, 5 * 1.02f - 0.2f, 5};
  float pm[16];
  mul(pm, p, m);
  glViewport(0, 0, st->w, st->h);
  glClearColor(0.05f, 0.07f, 0.12f, 1);
  glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
  glEnable(GL_DEPTH_TEST);
  glUseProgram(st->prog);
  glUniformMatrix4fv(st->mvp, 1, GL_FALSE, pm);
  glUniformMatrix4fv(st->model, 1, GL_FALSE, m);
  glDrawArrays(GL_TRIANGLES, 0, 36);
  if (st->frames++ == 0) LOG("primer fotograma, glGetError %x", glGetError());
  eglSwapBuffers(st->dpy, st->surf);
}

static void on_cmd(struct android_app* app, int32_t cmd) {
  State* st = app->userData;
  if (cmd == APP_CMD_INIT_WINDOW && app->window) start(st, app->window);
  if (cmd == APP_CMD_TERM_WINDOW) stop(st);
  if (cmd == APP_CMD_WINDOW_RESIZED && app->window) {
    stop(st);
    start(st, app->window);
  }
}

static int32_t on_input(struct android_app* app, AInputEvent* e) {
  State* st = app->userData;
  if (AInputEvent_getType(e) != AINPUT_EVENT_TYPE_MOTION) return 0;
  float x = AMotionEvent_getX(e, 0), y = AMotionEvent_getY(e, 0);
  int a = AMotionEvent_getAction(e) & AMOTION_EVENT_ACTION_MASK;
  if (a == AMOTION_EVENT_ACTION_MOVE) {
    st->ay += (x - st->tx) * 0.01f;
    st->ax += (y - st->ty) * 0.01f;
  }
  if (a == AMOTION_EVENT_ACTION_DOWN) LOG("dedo en %.0f,%.0f", x, y);
  st->touching = a == AMOTION_EVENT_ACTION_DOWN || a == AMOTION_EVENT_ACTION_MOVE;
  st->tx = x;
  st->ty = y;
  return 1;
}

void android_main(struct android_app* app) {
  State st;
  memset(&st, 0, sizeof st);
  st.ax = 0.5f;
  app->userData = &st;
  app->onAppCmd = on_cmd;
  app->onInputEvent = on_input;
  for (;;) {
    int ev;
    struct android_poll_source* src;
    while (ALooper_pollOnce(st.surf ? 0 : -1, NULL, &ev, (void**)&src) >= 0) {
      if (src) src->process(app, src);
      if (app->destroyRequested) {
        stop(&st);
        return;
      }
    }
    if (st.surf) {
      if (!st.touching) st.ay += 0.02f;
      draw(&st);
    }
  }
}
