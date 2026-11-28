// Under AddressSanitizer the runtime's own allocator (runtime/core/mem.seto) would hide every heap
// block from the sanitizer. tests/asan.sh weakens the four entry points in the Seto runtime object
// and links this file, whose strong definitions forward them to malloc, so ASan sees (and checks)
// every block as before. Without libc there is no ASan: this is test infrastructure only.
//
// The same goes for threads: a thread made by a raw clone(2) shares its parent's libc thread block,
// which ASan's per-thread state cannot cope with, so rt_clone (a weak symbol in runtime/thread.s) is
// replaced by a pthread-based one that behaves the same: it runs fn(arg) and, like CLONE_CHILD_CLEARTID,
// stores 0 in the tid word and wakes a futex on it when the thread is done. The stack the runtime
// allocated for the task is simply not used.
#include <cstdlib>
#include <linux/futex.h>
#include <pthread.h>
#include <sys/syscall.h>
#include <unistd.h>

namespace {
struct CloneArg {
    void (*fn)(long);
    long arg;
    int *ctid;
};

void *clone_main(void *p) {
    CloneArg a = *(CloneArg *)p;
    delete (CloneArg *)p;
    a.fn(a.arg);
    if (a.ctid) {
        __atomic_store_n(a.ctid, 0, __ATOMIC_SEQ_CST);
        syscall(SYS_futex, a.ctid, FUTEX_WAKE, 1, nullptr, nullptr, 0);
    }
    return nullptr;
}
}  // namespace

extern "C" {
void *rt_alloc(long n) { return std::malloc(n > 0 ? (size_t)n : 1); }
void *rt_calloc(long count, long size) { return std::calloc((size_t)count, (size_t)size); }
void *rt_realloc(void *p, long n) { return std::realloc(p, n > 0 ? (size_t)n : 1); }
void rt_free(void *p) { std::free(p); }

long rt_clone(void (*fn)(long), long arg, void *, long flags, int *ctid) {
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
    pthread_t th;
    CloneArg *a = new CloneArg{fn, arg, (flags & 0x200000) ? ctid : nullptr};
    int r = pthread_create(&th, &at, clone_main, a);
    pthread_attr_destroy(&at);
    if (r != 0) {
        delete a;
        return -r;
    }
    return 1;
}
}
