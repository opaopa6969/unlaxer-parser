#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* テスト専用: 指定した path の最初の open の直前にのみ差し替える。 */
static atomic_int swapped;
static void replace(const char *path) {
    const char *target = getenv("UNLAXER_TEST_SWAP_PATH");
    const char *replacement = getenv("UNLAXER_TEST_SWAP_WITH");
    if (target && replacement && strcmp(path, target) == 0 && !atomic_exchange(&swapped, 1)) {
        if (unlink(target) != 0 || symlink(replacement, target) != 0) _exit(91);
    }
}

int open(const char *path, int flags, ...) {
    mode_t mode = 0;
    if (flags & O_CREAT) { va_list args; va_start(args, flags); mode = va_arg(args, mode_t); va_end(args); }
    int (*original)(const char *, int, ...) = dlsym(RTLD_NEXT, "open");
    replace(path);
    return original(path, flags, mode);
}

int open64(const char *path, int flags, ...) {
    mode_t mode = 0;
    if (flags & O_CREAT) { va_list args; va_start(args, flags); mode = va_arg(args, mode_t); va_end(args); }
    int (*original)(const char *, int, ...) = dlsym(RTLD_NEXT, "open64");
    replace(path);
    return original(path, flags, mode);
}
