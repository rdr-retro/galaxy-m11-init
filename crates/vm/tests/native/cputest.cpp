// Programa de comprobación del traductor ARM64: el mismo código compilado
// para x86-64 y para arm64-v8a tiene que dar el mismo texto.
#include <jni.h>
#include <algorithm>
#include <atomic>
#include <cmath>
#include <csetjmp>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <map>
#include <memory>
#include <mutex>
#include <sstream>
#include <stdexcept>
#include <string>
#include <sys/stat.h>
#include <thread>
#include <unistd.h>
#include <unordered_map>
#include <vector>

static std::string fmt(const char* f, ...) {
  char b[512];
  va_list a;
  va_start(a, f);
  vsnprintf(b, sizeof b, f, a);
  va_end(a);
  return b;
}

struct Guard {
  int* n;
  ~Guard() { ++*n; }
};
static int thrower(int d, int* n) {
  Guard g{n};
  if (d == 0) throw std::out_of_range("fondo");
  return thrower(d - 1, n) + 1;
}

static uint32_t rnd(uint64_t& s) {
  s = s * 6364136223846793005ull + 1442695040888963407ull;
  return s >> 33;
}

static std::string integers() {
  uint64_t s = 1, h = 0;
  for (int i = 0; i < 20000; i++) {
    uint64_t a = (uint64_t)rnd(s) << 32 | rnd(s);
    int64_t b = (int64_t)(rnd(s) % 1000) - 500;
    int32_t c = rnd(s) % 31 + 1;
    h = h * 31 + (a / (b ? b : 7)) + ((int64_t)a % (b ? b : 7)) + (a >> c) + ((int32_t)a >> c) + __builtin_clzll(a | 1) +
        __builtin_ctzll(a | 1ull << 63) + __builtin_popcountll(a) + __builtin_bswap64(a) + (uint64_t)((__int128)a * b >> 64);
    h ^= (h << 13 | h >> 51) + (a > (uint64_t)b) + ((int64_t)a < b);
  }
  return fmt("enteros %016llx", (unsigned long long)h);
}

static std::string floats() {
  uint64_t s = 5;
  double d = 0;
  float f = 0;
  std::vector<float> v(1021), w(1021);
  for (auto& x : v) x = (rnd(s) % 2000) / 16.0f - 60;
  for (auto& x : w) x = (rnd(s) % 512) / 32.0f;
  for (size_t i = 0; i < v.size(); i++) {
    d += std::sqrt((double)w[i]) * std::sin(v[i]) + std::floor(v[i]) - std::ceil(w[i]) + std::round(v[i]) + std::trunc(v[i]);
    f = f * 0.5f + v[i] * w[i];
    d += std::fmin(v[i], w[i]) + std::fmax(v[i], w[i]) + (int)v[i] + (unsigned)w[i];
  }
  float dot = 0;
  for (size_t i = 0; i < v.size(); i++) dot += v[i] * w[i];
  uint8_t px[256];
  for (int i = 0; i < 256; i++) px[i] = std::min(255, (int)(i * 1.5f + 3));
  int sum = 0;
  for (int i = 0; i < 256; i++) sum += px[i];
  int nan = (int)std::isnan(std::sqrt(-1.0)) + (std::pow(2.0, 10) == 1024) + (std::fmod(7.5, 2) == 1.5);
  return fmt("reales %.6f %.4f %.3f %d %d", d, f, dot, sum, nan);
}

static std::string library() {
  int n = 0;
  std::string r;
  try {
    thrower(20, &n);
  } catch (const std::exception& e) {
    r = fmt("excepción %s tras %d", e.what(), n);
  }
  std::map<std::string, int> m;
  std::unordered_map<int, std::string> um;
  uint64_t s = 9;
  for (int i = 0; i < 500; i++) {
    m["k" + std::to_string(rnd(s) % 97)] += i;
    um[i * 7] = std::to_string(i);
  }
  std::vector<int> v;
  for (auto& [k, x] : m) v.push_back(x);
  std::sort(v.begin(), v.end(), [](int a, int b) { return a > b; });
  qsort(v.data(), v.size(), sizeof(int), [](const void* a, const void* b) { return *(const int*)a - *(const int*)b; });
  std::ostringstream o;
  o << r << " | " << m.size() << ' ' << v.front() << ' ' << v.back() << ' ' << um[70] << ' ' << 3.25 << ' ' << std::hex << 255;
  o << " | " << std::stod("2.5e3") << ' ' << strtol("-77", nullptr, 10);
  return o.str();
}

static std::string threads() {
  std::atomic<int> a{0};
  std::atomic<uint8_t> b{0};
  int c = 0;
  std::mutex mu;
  std::vector<std::thread> t;
  for (int k = 0; k < 4; k++)
    t.emplace_back([&] {
      for (int i = 0; i < 5000; i++) {
        a.fetch_add(3);
        b.fetch_xor(1);
        std::lock_guard<std::mutex> l(mu);
        c++;
      }
    });
  for (auto& x : t) x.join();
  return fmt("hilos %d %d %d", a.load(), b.load(), c);
}

static std::string system_calls() {
  jmp_buf j;
  volatile int step = 0;
  int v = setjmp(j);
  if (v < 3) {
    step = step + 1;
    longjmp(j, v + 1);
  }
  struct stat st {};
  int e = stat("/proc/self", &st);
  int fd = open("/dev/null", O_WRONLY | O_CLOEXEC);
  int d = open("/dev/null", O_RDONLY | O_DIRECTORY);
  std::string r = fmt("sistema %d %d %d %d %d", (int)step, e, S_ISDIR(st.st_mode), fd >= 0, d);
  close(fd);
  // Más de ocho argumentos variables, mezclados.
  return r + fmt(" %d %s %.1f %ld %c %.2f %d %d %d %.3f %x %d", 1, "dos", 3.0, 4l, '5', 6.25, 7, 8, 9, 10.125, 11, 12);
}

extern "C" JNIEXPORT jstring JNICALL Java_asteroid_CpuTest_run(JNIEnv* env, jclass) {
  std::string r = integers() + "\n" + floats() + "\n" + library() + "\n" + threads() + "\n" + system_calls();
  return env->NewStringUTF(r.c_str());
}

// Carga de trabajo para medir: criba, matrices y ordenación.
extern "C" JNIEXPORT jint JNICALL Java_asteroid_CpuTest_bench(JNIEnv*, jclass, jint kind) {
  uint64_t s = 3;
  if (kind == 0) {
    std::vector<uint8_t> p(8000000, 1);
    int n = 0;
    for (size_t i = 2; i < p.size(); i++) {
      if (!p[i]) continue;
      n++;
      for (size_t j = i * 2; j < p.size(); j += i) p[j] = 0;
    }
    return n;
  }
  if (kind == 1) {
    const int N = 256;
    std::vector<float> a(N * N), b(N * N), c(N * N);
    for (auto& x : a) x = rnd(s) % 8;
    for (auto& x : b) x = rnd(s) % 8;
    for (int i = 0; i < N; i++)
      for (int k = 0; k < N; k++)
        for (int j = 0; j < N; j++) c[i * N + j] += a[i * N + k] * b[k * N + j];
    float t = 0;
    for (auto x : c) t += x;
    return (int)t;
  }
  std::map<int, int> m;
  for (int i = 0; i < 300000; i++) m[rnd(s) % 50000]++;
  std::vector<std::string> v;
  for (auto& [k, x] : m) v.push_back(std::to_string(k * 7919 % 50021));
  std::sort(v.begin(), v.end());
  return (int)(v.size() + atoi(v[v.size() / 2].c_str()));
}
