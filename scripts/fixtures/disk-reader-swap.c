#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* テスト専用: 指定した path の open 直前に差し替える。arm file で各requestを同期する。 */
static atomic_int swapped;
static void replace(const char *path) {
    const char *target = getenv("UNLAXER_TEST_SWAP_PATH");
    const char *replacement = getenv("UNLAXER_TEST_SWAP_WITH");
    if (!target || !replacement || strcmp(path, target) != 0) return;
    const char *arm = getenv("UNLAXER_TEST_SWAP_ARM");
    if (arm) {
        if (unlink(arm) != 0) return;
    } else if (atomic_exchange(&swapped, 1)) return;
    if (unlink(target) != 0 || symlink(replacement, target) != 0) _exit(91);
}

static int fail_open(const char *path) {
    const char *target = getenv("UNLAXER_TEST_SWAP_PATH");
    const char *code = getenv("UNLAXER_TEST_OPEN_ERRNO");
    if (target && code && strcmp(path, target) == 0) {
        errno = atoi(code);
        return 1;
    }
    return 0;
}

int open(const char *path, int flags, ...) {
    mode_t mode = 0;
    if (flags & O_CREAT) { va_list args; va_start(args, flags); mode = va_arg(args, mode_t); va_end(args); }
    int (*original)(const char *, int, ...) = dlsym(RTLD_NEXT, "open");
    if (fail_open(path)) return -1;
    replace(path);
    return original(path, flags, mode);
}

int open64(const char *path, int flags, ...) {
    mode_t mode = 0;
    if (flags & O_CREAT) { va_list args; va_start(args, flags); mode = va_arg(args, mode_t); va_end(args); }
    int (*original)(const char *, int, ...) = dlsym(RTLD_NEXT, "open64");
    if (fail_open(path)) return -1;
    replace(path);
    return original(path, flags, mode);
}
