#define _GNU_SOURCE
#define _FILE_OFFSET_BITS 64
#include <jni.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

/* fd の所有権は成功時だけ Java FileInputStream に渡す。 */
static void io_error(JNIEnv *env) {
    int saved = errno;
    int kind = saved == ENOENT ? 1 : saved == EACCES ? 2 : saved == ELOOP ? 3 : saved == EEXIST ? 4 : 0;
    jclass type = (*env)->FindClass(env, "org/unlaxer/dsl/bootstrap/NativeDiskReader$OpenFailure");
    jmethodID constructor = type ? (*env)->GetMethodID(env, type, "<init>", "(ILjava/lang/String;)V") : NULL;
    jstring message = constructor ? (*env)->NewStringUTF(env, strerror(saved)) : NULL;
    jobject failure = message ? (*env)->NewObject(env, type, constructor, kind, message) : NULL;
    if (failure) (*env)->Throw(env, failure);
}

JNIEXPORT jobject JNICALL
Java_org_unlaxer_dsl_bootstrap_NativeDiskReader_open(JNIEnv *env, jclass type, jbyteArray path) {
    (void) type;
    jsize length = (*env)->GetArrayLength(env, path);
    char *name = malloc((size_t) length + 1);
    if (!name) { errno = ENOMEM; io_error(env); return NULL; }
    (*env)->GetByteArrayRegion(env, path, 0, length, (jbyte *) name);
    if ((*env)->ExceptionCheck(env)) { free(name); return NULL; }
    name[length] = 0;
    if (memchr(name, 0, (size_t) length)) {
        free(name); errno = EINVAL; io_error(env); return NULL;
    }
    int fd;
    do { fd = open(name, O_RDONLY | O_NONBLOCK | O_CLOEXEC); } while (fd < 0 && errno == EINTR);
    free(name);
    if (fd < 0) { io_error(env); return NULL; }
    jclass descriptor = (*env)->FindClass(env, "java/io/FileDescriptor");
    jmethodID constructor = descriptor ? (*env)->GetMethodID(env, descriptor, "<init>", "()V") : NULL;
    jfieldID field = constructor ? (*env)->GetFieldID(env, descriptor, "fd", "I") : NULL;
    jobject result = field ? (*env)->NewObject(env, descriptor, constructor) : NULL;
    if (!result) { close(fd); return NULL; }
    (*env)->SetIntField(env, result, field, fd);
    return result;
}

JNIEXPORT jlong JNICALL
Java_org_unlaxer_dsl_bootstrap_NativeDiskReader_regularSize(JNIEnv *env, jclass type, jobject descriptor) {
    (void) type;
    jclass cls = (*env)->GetObjectClass(env, descriptor);
    jfieldID field = cls ? (*env)->GetFieldID(env, cls, "fd", "I") : NULL;
    if (!field) return -1;
    int fd = (*env)->GetIntField(env, descriptor, field);
    struct stat attributes;
    int status;
    do { status = fstat(fd, &attributes); } while (status < 0 && errno == EINTR);
    if (status < 0) { io_error(env); return -1; }
    return S_ISREG(attributes.st_mode) ? (jlong) attributes.st_size : -1;
}

JNIEXPORT void JNICALL
Java_org_unlaxer_dsl_bootstrap_NativeDiskReader_closeUnowned(JNIEnv *env, jclass type, jobject descriptor) {
    (void) type;
    jclass cls = (*env)->GetObjectClass(env, descriptor);
    jfieldID field = cls ? (*env)->GetFieldID(env, cls, "fd", "I") : NULL;
    if (!field) return;
    int fd = (*env)->GetIntField(env, descriptor, field);
    (*env)->SetIntField(env, descriptor, field, -1);
    /* close の EINTR 再試行は、他 thread が再利用した番号を閉じ得るため行わない。 */
    if (fd >= 0) close(fd);
}
