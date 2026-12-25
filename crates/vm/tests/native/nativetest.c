// Fixture for ASTEROID's native layer (Rust ELF linker + JNI): a JNI
// library built with the Android NDK exactly like an app's, never
// modified for the port. Rebuild with ./build.sh.
#include <jni.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <pthread.h>
#include <android/log.h>

static int counter = 41; /* .data: checks R_*_RELATIVE and globals */
static const char *greeting = "hola"; /* pointer in .data.rel */

static jint add(JNIEnv *env, jclass c, jint a, jint b) { return a + b; }

static jstring hello(JNIEnv *env, jclass c, jstring who) {
    const char *u = (*env)->GetStringUTFChars(env, who, NULL);
    char buf[128];
    snprintf(buf, sizeof buf, "%s %s desde C (%d)", greeting, u, ++counter);
    (*env)->ReleaseStringUTFChars(env, who, u);
    return (*env)->NewStringUTF(env, buf);
}

static jint sum(JNIEnv *env, jclass c, jintArray a) {
    jsize n = (*env)->GetArrayLength(env, a);
    jint *p = (*env)->GetIntArrayElements(env, a, NULL);
    jint t = 0;
    for (jsize i = 0; i < n; i++) { t += p[i]; p[i] *= 2; }
    (*env)->ReleaseIntArrayElements(env, a, p, 0);
    return t;
}

/* Variadic JNI call back into the VM. */
static jint jlength(JNIEnv *env, jclass c, jstring s) {
    jclass sc = (*env)->FindClass(env, "java/lang/String");
    jmethodID m = (*env)->GetMethodID(env, sc, "length", "()I");
    return (*env)->CallIntMethod(env, s, m);
}

/* Mixed int/float/long/double args, more than fit in registers. */
static jdouble mix(JNIEnv *env, jclass c, jint a, jdouble d, jlong l, jfloat f,
                   jint b, jint c2, jint d2, jint e, jdouble g, jfloat h) {
    return a + d + (jdouble)l + f + b + c2 + d2 + e + g + h;
}

static jint max3(JNIEnv *env, jclass c, jint a, jint b, jint x) {
    jclass mc = (*env)->FindClass(env, "java/lang/Math");
    jmethodID m = (*env)->GetStaticMethodID(env, mc, "max", "(II)I");
    jint r = (*env)->CallStaticIntMethod(env, mc, m, a, b);
    return (*env)->CallStaticIntMethod(env, mc, m, r, x);
}

static void *worker(void *arg) { *(int *)arg *= 3; return arg; }

static jint thread(JNIEnv *env, jclass c, jint v) {
    pthread_t t;
    int box = v;
    pthread_create(&t, NULL, worker, &box);
    pthread_join(t, NULL);
    char *heap = malloc(32);
    strcpy(heap, "malloc");
    int ok = strlen(heap) == 6;
    free(heap);
    return ok ? box : -1;
}

static void fail(JNIEnv *env, jclass c, jstring msg) {
    const char *u = (*env)->GetStringUTFChars(env, msg, NULL);
    jclass ex = (*env)->FindClass(env, "java/lang/IllegalStateException");
    (*env)->ThrowNew(env, ex, u);
    (*env)->ReleaseStringUTFChars(env, msg, u);
}

JNIEXPORT jint JNICALL Java_asteroid_NativeTest_mul(JNIEnv *env, jclass c, jint a, jint b) {
    return a * b;
}

JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *reserved) {
    JNIEnv *env;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) return -1;
    jclass c = (*env)->FindClass(env, "asteroid/NativeTest");
    if (!c) return -1;
    static const JNINativeMethod m[] = {
        {"add", "(II)I", (void *)add},
        {"hello", "(Ljava/lang/String;)Ljava/lang/String;", (void *)hello},
        {"sum", "([I)I", (void *)sum},
        {"jlength", "(Ljava/lang/String;)I", (void *)jlength},
        {"mix", "(IDJFIIIIDF)D", (void *)mix},
        {"max3", "(III)I", (void *)max3},
        {"thread", "(I)I", (void *)thread},
        {"fail", "(Ljava/lang/String;)V", (void *)fail},
    };
    if ((*env)->RegisterNatives(env, c, m, sizeof m / sizeof m[0]) != 0) return -1;
    __android_log_print(ANDROID_LOG_INFO, "NativeTest", "JNI_OnLoad ok, %d metodos, contador %d", (int)(sizeof m / sizeof m[0]), counter);
    return JNI_VERSION_1_6;
}
