/* 子プロセスが user mode で実行した命令数を標準エラーに出す（Linux）。
 *
 * 時間と違い、同じマシンで動くほかの仕事の影響をほとんど受けない。数 % の差を見たいときに使う。
 *   cc -O2 -o instruction-count benchmarks/tools/instruction-count.c
 *   ./instruction-count <命令> [引数...]
 * 起動の分を除くには、繰り返し回数を変えた 2 回の差を回数の差で割る。
 * cache miss・分岐予測・GC の待ちは表れないので、大きな変更は時間でも確かめる。
 */
#include <errno.h>
#include <linux/perf_event.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: %s command [arguments...]\n", argv[0]);
        return 2;
    }
    struct perf_event_attr event;
    memset(&event, 0, sizeof event);
    event.type = PERF_TYPE_HARDWARE;
    event.size = sizeof event;
    event.config = PERF_COUNT_HW_INSTRUCTIONS;
    event.disabled = 1;
    event.enable_on_exec = 1;
    event.inherit = 1;
    event.exclude_kernel = 1;
    event.exclude_hv = 1;
    int counter = (int)syscall(SYS_perf_event_open, &event, 0, -1, -1, PERF_FLAG_FD_CLOEXEC);
    if (counter < 0) {
        fprintf(stderr, "perf_event_open: %s (see /proc/sys/kernel/perf_event_paranoid)\n", strerror(errno));
        return 2;
    }
    pid_t child = fork();
    if (child < 0) {
        perror("fork");
        return 2;
    }
    if (child == 0) {
        execvp(argv[1], argv + 1);
        perror(argv[1]);
        _exit(127);
    }
    int status = 0;
    uint64_t instructions = 0;
    if (waitpid(child, &status, 0) < 0 || read(counter, &instructions, sizeof instructions) != (ssize_t)sizeof instructions) {
        perror("instruction-count");
        return 2;
    }
    fprintf(stderr, "instructions=%llu\n", (unsigned long long)instructions);
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
}
